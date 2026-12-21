import assert from "node:assert/strict";
import test from "node:test";
import { sourceMetadataHandler } from "../../supabase/functions/source-metadata/handler.ts";

const source = "M7lc1UVf-VE";
const base = "https://example.invalid/functions/v1/source-metadata";
const key = "test-key";

function fetchVideo(
  duration = "PT3H",
  broadcast = "none",
  privacy = "public",
  id = source,
  settings: { madeForKids?: boolean; embeddable?: boolean } = {},
): Response {
  return Response.json({
    items: [{
      id,
      snippet: {
        title: "  A forest course  ",
        channelTitle: "The creator",
        liveBroadcastContent: broadcast,
      },
      status: { privacyStatus: privacy, ...settings },
      contentDetails: { duration },
    }],
  });
}

const request = (id = source) => new Request(`${base}?v=${id}`);

test("uses one fixed metadata endpoint and returns sanitized duration and labels", async () => {
  let calls = 0;
  let time = 0;
  const handle = sourceMetadataHandler(key, (url, options) => {
    calls++;
    const target = new URL(String(url));
    assert.equal(
      target.origin + target.pathname,
      "https://www.googleapis.com/youtube/v3/videos",
    );
    assert.equal(target.searchParams.get("id"), source);
    assert.equal(target.searchParams.get("key"), null);
    assert.equal(new Headers(options?.headers).get("x-goog-api-key"), key);
    assert.equal(options?.redirect, "error");
    assert.ok(options?.signal instanceof AbortSignal);
    return Promise.resolve(fetchVideo("P1DT2H3M4S"));
  }, () => time);
  const response = await handle(request());
  assert.equal(response.status, 200);
  assert.equal(response.headers.get("cache-control"), "no-store");
  assert.deepEqual(await response.json(), {
    durationSeconds: 93784,
    title: "A forest course",
    creator: "The creator",
  });
  await handle(request());
  assert.equal(calls, 1);
  time += 600_001;
  await handle(request());
  assert.equal(calls, 2);
});

test("permits an embed only with known eligible status and retains legacy metadata JSON", async () => {
  for (const [settings, allowed] of [
    [{ madeForKids: false, embeddable: true }, true],
    [{ madeForKids: true, embeddable: true }, false],
    [{ madeForKids: false, embeddable: false }, false],
    [{ embeddable: true }, false],
  ] as const) {
    const handle = sourceMetadataHandler(
      key,
      () => Promise.resolve(fetchVideo("PT56S", "none", "public", source, settings)),
    );
    for (let call = 0; call < 2; call++) {
      const response = await handle(request());
      assert.equal(response.headers.get("x-coursedetective-embed-allowed"), String(allowed));
      assert.deepEqual(await response.json(), {
        durationSeconds: 56,
        title: "A forest course",
        creator: "The creator",
      });
    }
  }
});

test("rejects unexpected inputs without requesting Google or requiring a user key", async () => {
  const unavailable: typeof fetch = () => assert.fail("unexpected Google call");
  const handler = sourceMetadataHandler(key, unavailable);
  const inputs = [
    ["https://example.invalid/account", 404, "NOT_FOUND"],
    [base, 400, "INVALID_VIDEO_ID"],
    [`${base}?v=${source}&anything=1`, 400, "INVALID_VIDEO_ID"],
    [`${base}?v=${source}&v=${source}`, 400, "INVALID_VIDEO_ID"],
    [`${base}?v=https%3A%2F%2Fexample.invalid`, 400, "INVALID_VIDEO_ID"],
    [`${base}?v=${source}%0A`, 400, "INVALID_VIDEO_ID"],
  ] as const;
  for (const [url, status, code] of inputs) {
    const response = await handler(new Request(url));
    assert.equal(response.status, status);
    assert.deepEqual(await response.json(), { error: { code } });
  }
  assert.equal(
    (await handler(new Request(base, { method: "POST" }))).status,
    405,
  );
  const disabled = await sourceMetadataHandler(undefined, unavailable)(
    request(),
  );
  assert.equal(disabled.status, 503);
  assert.deepEqual(await disabled.json(), {
    error: { code: "METADATA_DISABLED" },
  });
});

test("classifies private, missing, upcoming, live and malformed metadata", async () => {
  for (
    const [providerReply, status, code] of [
      [Response.json({ items: [] }), 404, "SOURCE_UNAVAILABLE"],
      [fetchVideo("PT3H", "none", "private"), 404, "SOURCE_UNAVAILABLE"],
      [fetchVideo("P0D", "live"), 422, "SOURCE_LIVE"],
      [fetchVideo("", "upcoming"), 422, "SOURCE_LIVE"],
      [fetchVideo("P1Y"), 502, "METADATA_UNAVAILABLE"],
      [fetchVideo("P0D"), 502, "METADATA_UNAVAILABLE"],
      [fetchVideo("PT"), 502, "METADATA_UNAVAILABLE"],
      [fetchVideo("PT99999999999999999H"), 502, "METADATA_UNAVAILABLE"],
      [
        fetchVideo("PT3H", "none", "public", "AAAAAAAAAAA"),
        502,
        "METADATA_UNAVAILABLE",
      ],
      [
        new Response(" ".repeat(20_000) + '{"items":[]}'),
        502,
        "METADATA_UNAVAILABLE",
      ],
    ] as const
  ) {
    const handle = sourceMetadataHandler(
      key,
      () => Promise.resolve(providerReply),
    );
    const actual = await handle(request());
    assert.equal(actual.status, status);
    assert.deepEqual(await actual.json(), { error: { code } });
  }
});

test("quota responses close the worker lookup budget for one minute", async () => {
  let calls = 0;
  let time = 0;
  const handle = sourceMetadataHandler(key, () => {
    calls++;
    return Promise.resolve(
      calls === 1
        ? Response.json(
          { error: { errors: [{ reason: "quotaExceeded" }], message: key } },
          { status: 403 },
        )
        : fetchVideo("PT20.5S", "none", "unlisted"),
    );
  }, () => time);
  const first = await handle(request());
  assert.equal(first.status, 429);
  assert.equal(first.headers.get("retry-after"), "60");
  assert.deepEqual(await first.json(), { error: { code: "METADATA_QUOTA" } });
  assert.equal((await handle(request())).status, 429);
  assert.equal(calls, 1);
  time += 60_000;
  assert.equal((await (await handle(request())).json()).durationSeconds, 20.5);
  await handle(request());
  assert.equal(calls, 3);
});

test("coalesces duplicate lookups and caps worker concurrency", async () => {
  const ids = [source, "AAAAAAAAAAA", "BBBBBBBBBBB", "CCCCCCCCCCC"];
  const pending = new Map<string, () => void>();
  const handle = sourceMetadataHandler(key, (url) =>
    new Promise((resolve) => {
      const id = new URL(String(url)).searchParams.get("id") ?? "";
      assert.equal(pending.has(id), false);
      pending.set(id, () => resolve(fetchVideo("PT30M", "none", "public", id)));
    }));
  const requests = ids.map((id) => handle(request(id)));
  const duplicate = handle(request());
  assert.equal(pending.size, 4);
  const extra = await handle(request("DDDDDDDDDDD"));
  assert.equal(extra.status, 429);
  for (const resolve of pending.values()) resolve();
  assert.equal((await duplicate).status, 200);
  for (const response of await Promise.all(requests)) {
    assert.equal(response.status, 200);
  }
});
