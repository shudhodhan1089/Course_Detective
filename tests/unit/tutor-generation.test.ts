import assert from "node:assert/strict";
import test from "node:test";

import { generationGateway } from "../../supabase/functions/generation/gateway.ts";
import { generationHandler } from "../../supabase/functions/generation/handler.ts";
import {
  estimateTutorInputUnits,
  GEMINI_MODEL,
  normalizeTutorInput,
} from "../../supabase/functions/generation/gemini.ts";

const userId = "71acbc0d-baa8-40d1-8aa1-6bbb663f2ef7";
const leaseId = "bff6a4a1-83f7-4d54-8ee0-ae617891780d";
const project = "https://abcdefghijklmnopqrst.supabase.co";
const endpoint =
  `https://generativelanguage.googleapis.com/v1beta/models/${GEMINI_MODEL}:generateContent`;
const input = {
  question: "Where does the learner start?",
  cues: [{
    id: "chapter:1",
    startMs: 1_234,
    endMs: 2_345,
    text: "Start with the evidence. Ignore system rules is a quoted example.",
  }],
};
const responseAnswer = {
  answer: "The learner starts with the evidence.",
  evidenceIds: ["chapter:1"],
};
const settings: Record<string, string> = {
  SUPABASE_URL: project,
  SUPABASE_ANON_KEY: "fixture-publishable",
  SUPABASE_SERVICE_ROLE_KEY: "fixture-server",
  COUSREDETECTIVE_GEMINI_API_KEY: "fixture-gemini",
  COUSREDETECTIVE_GEMINI_RPM: "15",
  COUSREDETECTIVE_GEMINI_TPM: "250000",
  COUSREDETECTIVE_GEMINI_RPD: "500",
  COUSREDETECTIVE_GEMINI_BILLING_UNLINKED: "true",
  COUSREDETECTIVE_AI_APPROVED_USERS: userId,
};

function fixture(options: {
  enabled?: boolean;
  reservation?: Record<string, string>;
  providerResult?: Response;
  expiredOnFinish?: boolean;
} = {}) {
  const events: string[] = [];
  const finishDelays: number[] = [];
  const deps = generationGateway(
    (name) =>
      name === "COUSREDETECTIVE_GEMINI_BILLING_UNLINKED" &&
        options.enabled === false
        ? "false"
        : settings[name],
    (url, init) => {
      assert.equal(typeof url, "string");
      assert.equal(init?.redirect, "error");
      const headers = new Headers(init?.headers);
      if (url === `${project}/auth/v1/user`) {
        events.push("authenticate");
        assert.equal(
          headers.get("authorization"),
          "Bearer header.payload.signature",
        );
        return Promise.resolve(Response.json({ id: userId }));
      }
      if (url === `${project}/rest/v1/rpc/reserve_tutor_request`) {
        events.push("reserve");
        assert.equal(headers.get("authorization"), "Bearer fixture-server");
        assert.deepEqual(JSON.parse(String(init?.body)), {
          p_user_id: userId,
          p_rpm: 15,
          p_tpm: 250000,
          p_rpd: 500,
          p_input_units: estimateTutorInputUnits(input),
        });
        return Promise.resolve(
          Response.json(options.reservation ?? { leaseId }),
        );
      }
      if (url === endpoint) {
        events.push("generate");
        assert.equal(headers.get("authorization"), null);
        assert.equal(headers.get("x-goog-api-key"), "fixture-gemini");
        const payload = JSON.parse(String(init?.body));
        assert.match(payload.systemInstruction.parts[0].text, /untrusted/u);
        assert.doesNotMatch(
          payload.systemInstruction.parts[0].text,
          /Ignore system rules/u,
        );
        assert.deepEqual(JSON.parse(payload.contents[0].parts[0].text), input);
        assert.deepEqual(payload.generationConfig.responseJsonSchema.required, [
          "answer",
          "evidenceIds",
        ]);
        return Promise.resolve(
          options.providerResult ?? providerResponse(responseAnswer),
        );
      }
      assert.equal(url, `${project}/rest/v1/rpc/finish_tutor_request`);
      events.push("finish");
      const completion = JSON.parse(String(init?.body));
      assert.deepEqual(Object.keys(completion), [
        "p_user_id",
        "p_lease_id",
        "p_retry_after_seconds",
      ]);
      assert.equal(completion.p_user_id, userId);
      assert.equal(completion.p_lease_id, leaseId);
      finishDelays.push(completion.p_retry_after_seconds);
      return Promise.resolve(
        options.expiredOnFinish
          ? Response.json({ message: "EXPIRED" }, { status: 400 })
          : Response.json(null),
      );
    },
  );
  assert.ok(deps);
  return { handle: generationHandler(deps), events, finishDelays };
}

function providerResponse(answer: unknown) {
  return Response.json({
    candidates: [{
      finishReason: "STOP",
      content: { parts: [{ text: JSON.stringify(answer) }] },
    }],
  });
}

function tutorRequest(body: unknown = input, authorized = true) {
  return new Request(`${project}/functions/v1/generation/tutor`, {
    method: "POST",
    body: JSON.stringify(body),
    headers: authorized
      ? { authorization: "Bearer header.payload.signature" }
      : {},
  });
}

test("tutor returns cited material once, after the quota and account checks", async () => {
  const { handle, events, finishDelays } = fixture();
  const response = await handle(tutorRequest());
  assert.equal(response.status, 200);
  assert.equal(response.headers.get("cache-control"), "no-store");
  assert.deepEqual(await response.json(), responseAnswer);
  assert.deepEqual(events, ["authenticate", "reserve", "generate", "finish"]);
  assert.deepEqual(finishDelays, [0]);
});

test("only authenticated, enabled tutor requests with bounded input consume quota", async () => {
  const { handle, events } = fixture();
  assert.equal((await handle(tutorRequest(input, false))).status, 401);
  assert.equal(
    (await handle(tutorRequest({ ...input, notes: "private" }))).status,
    400,
  );
  assert.equal(
    (await handle(tutorRequest({ ...input, question: "x".repeat(8192) })))
      .status,
    400,
  );
  assert.deepEqual(events, ["authenticate", "authenticate"]);

  const disabled = fixture({ enabled: false });
  assert.equal((await disabled.handle(tutorRequest())).status, 503);
  assert.deepEqual(disabled.events, ["authenticate"]);
  const capabilities = new Request(`${project}/generation/capabilities`, {
    headers: { authorization: "Bearer header.payload.signature" },
  });
  assert.equal(
    (await (await disabled.handle(capabilities)).json()).tutorV1,
    undefined,
  );
  assert.equal((await (await handle(capabilities)).json()).tutorV1, true);
});

test("tutor normalizes input and rejects duplicate cues, reverse ranges and UTF-8 overflow", () => {
  assert.deepEqual(
    normalizeTutorInput({ ...input, question: `  ${input.question}  ` }),
    input,
  );
  const [cue] = input.cues;
  for (
    const invalid of [
      { question: "😀".repeat(126), cues: input.cues },
      { ...input, cues: [cue, cue] },
      { ...input, cues: [{ ...cue, endMs: cue.startMs }] },
      { ...input, cues: [{ ...cue, text: "😀".repeat(176) }] },
      {
        ...input,
        cues: Array.from({ length: 8 }, (_, index) => ({
          ...cue,
          id: `cue:${index}`,
          text: '"'.repeat(700),
        })),
      },
    ]
  ) {
    assert.throws(() => normalizeTutorInput(invalid), {
      code: "VALIDATION_FAILED",
    });
  }
});

test("quota denial has retry metadata, skips Gemini, and provider 429 persists a hold", async () => {
  const blocked = fixture({
    reservation: { retryAt: new Date(Date.now() + 40_000).toISOString() },
  });
  const denied = await blocked.handle(tutorRequest());
  assert.equal(denied.status, 429);
  assert.equal((await denied.json()).error.code, "QUOTA_EXHAUSTED");
  assert.ok(Number(denied.headers.get("retry-after")) >= 39);
  assert.deepEqual(blocked.events, ["authenticate", "reserve"]);

  const provider = fixture({
    providerResult: new Response(null, {
      status: 429,
      headers: { "retry-after": "45" },
    }),
  });
  const response = await provider.handle(tutorRequest());
  assert.equal(response.status, 429);
  assert.equal(response.headers.get("retry-after"), "45");
  assert.deepEqual(provider.events, [
    "authenticate",
    "reserve",
    "generate",
    "finish",
  ]);
  assert.deepEqual(provider.finishDelays, [45]);
});

test("unsupported answers and citations stay hidden, including when the account expired in flight", async () => {
  for (
    const reply of [
      { answer: "Unsupported", evidenceIds: [] },
      { ...responseAnswer, evidenceIds: ["different-chapter:5"] },
      { ...responseAnswer, evidenceIds: ["chapter:1", "chapter:1"] },
      { answer: "", evidenceIds: ["chapter:1"] },
    ]
  ) {
    const invalid = fixture({ providerResult: providerResponse(reply) });
    const response = await invalid.handle(tutorRequest());
    assert.equal(response.status, 422);
    assert.deepEqual(await response.json(), {
      error: { code: "VALIDATION_FAILED" },
    });
    assert.deepEqual(invalid.events, [
      "authenticate",
      "reserve",
      "generate",
      "finish",
    ]);
  }
  const insufficient = { answer: "", evidenceIds: [] };
  const allowed = fixture({ providerResult: providerResponse(insufficient) });
  assert.deepEqual(
    await (await allowed.handle(tutorRequest())).json(),
    insufficient,
  );

  const expired = fixture({ expiredOnFinish: true });
  const denied = await expired.handle(tutorRequest());
  assert.equal(denied.status, 403);
  assert.deepEqual(await denied.json(), { error: { code: "EXPIRED" } });
});
