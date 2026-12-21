import assert from "node:assert/strict";
import test from "node:test";
import { generationGateway } from "../../supabase/functions/generation/gateway.ts";
import { generationHandler } from "../../supabase/functions/generation/handler.ts";

const user = "10000000-1000-1000-1000-100000000001";
const origin = "https://abcdefghijklmnopqrst.supabase.co";
const input = {
  videoId: "KKuYKc4x5xc",
  startMs: 5_000,
  endMs: 55_000,
  question: "What was the chance of a violation?",
};
const { question: _, ...window } = input;
const modelReply = {
  answer: "10 percent",
  citations: [{ seconds: 9, text: "10 percent chance" }],
};

function interaction(output: unknown) {
  return Response.json({
    steps: [{
      type: "model_output",
      content: [{ type: "text", text: JSON.stringify(output) }],
    }],
  });
}

function fixture(
  {
    allowed = true,
    free = true,
    preempted = false,
    clip = window,
    output = () => interaction(modelReply),
  } = {},
) {
  const env: Record<string, string> = {
    SUPABASE_URL: origin,
    SUPABASE_ANON_KEY: "fixture-publishable",
    SUPABASE_SERVICE_ROLE_KEY: "fixture-secret",
    COUSREDETECTIVE_GEMINI_API_KEY: "fixture-provider",
    COUSREDETECTIVE_GEMINI_BILLING_UNLINKED: String(free),
    COUSREDETECTIVE_GEMINI_RPM: "15",
    COUSREDETECTIVE_GEMINI_TPM: "250000",
    COUSREDETECTIVE_GEMINI_RPD: "500",
    COUSREDETECTIVE_VIDEO_TUTOR_USERS: allowed ? user : "invalid-id",
  };
  const calls: string[] = [];
  const gateway = generationGateway(
    (name) => env[name],
    async (url, request) => {
      const parsed = new URL(String(url));
      calls.push(parsed.pathname);
      if (parsed.pathname === "/auth/v1/user") {
        return Response.json({
          id: user,
        });
      }
      const body = JSON.parse(String(request?.body));
      if (
        parsed.pathname.endsWith("/reserve_video_tutor_request") ||
        parsed.pathname.endsWith("/reserve_video_evidence_request")
      ) {
        assert.equal(body.p_user_id, user);
        const seconds = Math.ceil((clip.endMs - clip.startMs) / 1_000);
        assert.equal(body.p_video_seconds, seconds);
        assert.ok(body.p_input_units > seconds * 1_000);
        assert.ok(!("p_input" in body));
        return Response.json(
          preempted
            ? { retryAt: new Date(Date.now() + 30_000).toISOString() }
            : { leaseId: "lease" },
        );
      }
      if (parsed.pathname === "/v1beta/interactions") {
        assert.equal(parsed.hostname, "generativelanguage.googleapis.com");
        assert.equal(request?.redirect, "error");
        assert.equal(
          new Headers(request?.headers).get("Api-Revision"),
          "2026-05-20",
        );
        assert.equal(body.model, "gemini-3.5-flash-lite");
        assert.equal(body.store, false);
        assert.deepEqual(body.input, [{
          type: "video",
          uri: `https://www.youtube.com/watch?v=${clip.videoId}`,
          processing: {
            type: "static",
            start_offset: `${(clip.startMs / 1_000).toFixed(3)}s`,
            end_offset: `${(clip.endMs / 1_000).toFixed(3)}s`,
          },
        }, {
          type: "text",
          text: body.system_instruction.startsWith("Identify up to")
            ? "Extract source-grounded study evidence."
            : input.question,
        }]);
        return output();
      }
      assert.equal(parsed.pathname, "/rest/v1/rpc/finish_video_tutor_request");
      assert.equal(body.p_lease_id, "lease");
      calls.push(`retry:${body.p_retry_after_seconds}`);
      return Response.json(null);
    },
  );
  assert.ok(gateway);
  const handle = generationHandler(gateway);
  return {
    calls,
    send: (body: unknown = input, auth = true) =>
      handle(
        new Request(`${origin}/functions/v1/generation/tutor/video`, {
          method: "POST",
          headers: auth ? { authorization: "Bearer a.b.c" } : {},
          body: JSON.stringify(body),
        }),
      ),
    sendEvidence: (body: unknown = { ...clip, consent: true }) =>
      handle(
        new Request(`${origin}/functions/v1/generation/video-evidence`, {
          method: "POST",
          headers: { authorization: "Bearer a.b.c" },
          body: JSON.stringify(body),
        }),
      ),
    capabilities: () =>
      handle(
        new Request(`${origin}/functions/v1/generation/capabilities`, {
          headers: { authorization: "Bearer a.b.c" },
        }),
      ),
  };
}

test("study evidence uses the approved video budget and validates the returned excerpt", async () => {
  const unapproved = fixture({ allowed: false });
  assert.equal((await unapproved.sendEvidence()).status, 403);
  assert.ok(unapproved.calls.every((call) => call === "/auth/v1/user"));
  assert.equal(
    (await fixture().sendEvidence({ ...window, consent: false })).status,
    400,
  );
  const client = fixture({
    output: () =>
      interaction({
        evidence: [
          { seconds: 9, text: "Ten percent chance of violation." },
          { seconds: 47, text: "The NASA mission manager declared go." },
        ],
      }),
  });
  assert.equal(
    (await (await client.capabilities()).json()).videoEvidenceV1,
    true,
  );
  const response = await client.sendEvidence();
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {
    evidence: [
      {
        startMs: 5_000,
        endMs: 17_000,
        text: "Ten percent chance of violation.",
      },
      {
        startMs: 41_000,
        endMs: 55_000,
        text: "The NASA mission manager declared go.",
      },
    ],
  });
  assert.equal(
    client.calls.filter((call) => call === "/v1beta/interactions").length,
    1,
  );
  assert.ok(
    client.calls.includes("/rest/v1/rpc/reserve_video_evidence_request"),
  );
  assert.equal(client.calls.at(-1), "retry:0");
  const outside = fixture({
    output: () =>
      interaction({ evidence: [{ seconds: 57, text: "Outside." }] }),
  });
  assert.equal((await outside.sendEvidence()).status, 400);
  assert.equal(outside.calls.at(-1), "retry:0");
});

test("video evidence near the end of a ten-hour source reserves only the requested window", async () => {
  const clip = {
    videoId: window.videoId,
    startMs: 35_880_000,
    endMs: 36_000_000,
  };
  const client = fixture({
    clip,
    output: () =>
      interaction({
        evidence: [{ seconds: 35_995, text: "Final worked example." }],
      }),
  });
  const response = await client.sendEvidence();
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {
    evidence: [{
      startMs: 35_989_000,
      endMs: 36_000_000,
      text: "Final worked example.",
    }],
  });
  assert.equal(client.calls.at(-1), "retry:0");
});

test("video evidence reports provider overload separately from free quota", async () => {
  const client = fixture({
    output: () =>
      Response.json({
        error: { status: "UNAVAILABLE", message: "Private provider detail" },
      }, { status: 503 }),
  });
  const response = await client.sendEvidence();
  assert.equal(response.status, 502);
  assert.equal(response.headers.get("retry-after"), null);
  assert.deepEqual(await response.json(), {
    error: { code: "PROVIDER_UNAVAILABLE" },
  });
  assert.equal(client.calls.at(-1), "retry:0");
});

test("video tutor is scoped to authenticated Free preview accounts and canonical windows", async () => {
  for (const options of [{ allowed: false }, { free: false }]) {
    const client = fixture(options);
    assert.equal(
      (await (await client.capabilities()).json()).videoTutorV1,
      undefined,
    );
    assert.equal(
      (await client.send()).status,
      options.allowed === false ? 403 : 503,
    );
    assert.ok(client.calls.every((url) => url === "/auth/v1/user"));
  }
  const client = fixture();
  assert.equal((await client.send(input, false)).status, 401);
  assert.equal(
    (await client.send({ ...input, videoId: "https://example.com" })).status,
    400,
  );
  assert.equal((await client.send({ ...input, endMs: 125_001 })).status, 400);
  assert.equal(
    (await client.send({ ...input, privateNote: "local" })).status,
    400,
  );
  assert.ok(client.calls.every((url) => url === "/auth/v1/user"));
  const caps = await (await client.capabilities()).json();
  assert.equal(caps.videoTutorV1, true);
  assert.equal(caps.tutorV1, true);
});

test("video tutor sends one excerpt and returns in-window citations or an abstention", async () => {
  const client = fixture();
  const answer = await client.send();
  assert.equal(answer.status, 200);
  assert.ok(
    client.calls.includes("/rest/v1/rpc/reserve_video_tutor_request"),
  );
  assert.deepEqual(await answer.json(), {
    answer: modelReply.answer,
    citations: [{ startMs: 5_000, endMs: 17_000, text: "10 percent chance" }],
  });
  assert.equal(
    client.calls.filter((url) => url === "/v1beta/interactions").length,
    1,
  );
  assert.equal(client.calls.at(-1), "retry:0");
  const noEvidence = { answer: null, citations: [] };
  assert.deepEqual(
    await (await fixture({ output: () => interaction(noEvidence) }).send())
      .json(),
    noEvidence,
  );
  const error = await fixture({
    output: () =>
      interaction({
        ...modelReply,
        citations: [{ ...modelReply.citations[0], seconds: 4.999 }],
      }),
  }).send();
  assert.equal(error.status, 422);
});

test("video tutor pauses for quota and maps inaccessible video inputs safely", async () => {
  const limited = fixture({ preempted: true });
  const preempted = await limited.send();
  assert.equal(preempted.status, 429);
  assert.equal(limited.calls.length, 2);
  const provider = fixture({
    output: () =>
      new Response(null, { status: 429, headers: { "retry-after": "60" } }),
  });
  const quota = await provider.send();
  assert.equal(quota.status, 429);
  assert.equal(quota.headers.get("retry-after"), "60");
  assert.equal(provider.calls.at(-1), "retry:60");
  const unavailable = fixture({
    output: () =>
      Response.json({
        error: {
          status: "INVALID_ARGUMENT",
          message: "private provider detail",
        },
      }, { status: 400 }),
  });
  const videoError = await unavailable.send();
  assert.equal(videoError.status, 422);
  assert.deepEqual(await videoError.json(), {
    error: { code: "VIDEO_UNAVAILABLE" },
  });
});
