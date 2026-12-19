import assert from "node:assert/strict";
import test from "node:test";
import { syncHandler } from "../../supabase/functions/sync/handler.ts";

const origin = "https://example.invalid/functions/v1/sync";
const user = "52ea4602-586e-4224-b3fe-b35561b1b58b";
const otherUser = "52ea4602-586e-4224-b3fe-b35561b1b58c";

function fixture() {
  const calls: unknown[][] = [];
  const handle = syncHandler({
    authenticate: (token) =>
      Promise.resolve(token === "fixture-token" ? user : null),
    enable: (...args) => {
      calls.push(["enable", ...args]);
      return Promise.resolve({ enabled: true, epoch: args[1] });
    },
    push: (...args) => {
      calls.push(["push", ...args]);
      return Promise.resolve({ epoch: args[1], acks: [] });
    },
    pull: (...args) => {
      calls.push(["pull", ...args]);
      return Promise.resolve({
        epoch: args[1],
        nextCursor: args[2],
        hasMore: false,
        records: [],
      });
    },
  });
  return { calls, handle };
}

function request(path: string, payload?: unknown, token = "fixture-token") {
  return new Request(`${origin}/${path}`, {
    method: payload === undefined ? "GET" : "POST",
    headers: { authorization: `Bearer ${token}` },
    body: payload === undefined ? undefined : JSON.stringify(payload),
  });
}

test("authenticated sync maps each route to the verified identity and keeps replies private", async () => {
  const { calls, handle } = fixture();
  const mutation = { mutationId: "fixture" };
  const enabled = await handle(request("enable", { epoch: 2 }));
  const pushed = await handle(
    request("push", { epoch: 2, mutations: [mutation] }),
  );
  const pulled = await handle(request("pull?epoch=2&cursor=19&limit=50"));
  for (const response of [enabled, pushed, pulled]) {
    assert.equal(response.status, 200);
    assert.equal(response.headers.get("cache-control"), "no-store");
  }
  assert.deepEqual(await enabled.json(), { enabled: true, epoch: 2 });
  assert.deepEqual(await pulled.json(), {
    epoch: 2,
    nextCursor: 19,
    hasMore: false,
    records: [],
  });
  assert.deepEqual(calls, [
    ["enable", user, 2],
    ["push", user, 2, [mutation]],
    ["pull", user, 2, 19, 50],
  ]);
});

test("sync rejects missing credentials, injected identities, wrong methods and noncanonical cursors", async () => {
  const { calls, handle } = fixture();
  const rejected: Array<[Request, number]> = [
    [new Request(`${origin}/pull?epoch=1`), 401],
    [request("pull?epoch=1", undefined, "wrong-token"), 401],
    [request("pull?epoch=1", undefined, "fixture-token,wrong"), 401],
    [request("enable", { epoch: 1, userId: otherUser }), 400],
    [request("push", { epoch: 1, mutations: [{}], userId: otherUser }), 400],
    [request(`pull?epoch=1&userId=${otherUser}`), 400],
    [request("pull?epoch=1&cursor=1&cursor=2"), 400],
    [request("pull?epoch=1&cursor=9007199254740992"), 400],
    [request("pull?epoch=1&limit=51"), 400],
    [request("pull?epoch=1&cursor=+10"), 400],
    [request("pull?epoch=1", { epoch: 1 }), 405],
    [request("enable"), 405],
    [request("missing"), 404],
  ];
  for (const [input, status] of rejected) {
    assert.equal((await handle(input)).status, status, input.url);
  }
  assert.deepEqual(calls, []);
});

test("sync bounds mutation lists and streamed payloads before calling the database", async () => {
  const { calls, handle } = fixture();
  for (
    const mutations of [
      [],
      Array.from({ length: 21 }, () => ({})),
      [{ markdown: "x".repeat(128 * 1024) }],
    ]
  ) {
    const result = await handle(request("push", { epoch: 1, mutations }));
    assert.equal(result.status, 400);
    assert.deepEqual(await result.json(), {
      error: { code: "VALIDATION_FAILED" },
    });
  }
  assert.deepEqual(calls, []);
});

test("sync exposes only stable error codes for expired auth, conflicts and backend failures", async () => {
  const fail = (code: string) => () =>
    Promise.reject(
      Object.assign(new Error("private backend details"), { code }),
    );
  const handle = syncHandler({
    authenticate: () => Promise.resolve(user),
    enable: fail("NOT_FOUND"),
    push: fail("CONFLICT"),
    pull: fail("UNRECOGNIZED"),
  });
  for (
    const [input, status, code] of [
      [request("enable", { epoch: 1 }), 403, "EXPIRED"],
      [request("push", { epoch: 1, mutations: [{}] }), 409, "CONFLICT"],
      [request("pull?epoch=1"), 500, "INTERNAL_ERROR"],
    ] as const
  ) {
    const response = await handle(input);
    assert.equal(response.status, status);
    assert.deepEqual(await response.json(), { error: { code } });
  }
});
