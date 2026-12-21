import assert from "node:assert/strict";
import test from "node:test";
import { generationGateway } from "../../supabase/functions/generation/gateway.ts";
import { generationHandler } from "../../supabase/functions/generation/handler.ts";

const project = "https://abcdefghijklmnopqrst.supabase.co";
const user = "10000000-1000-4000-8000-000000000001";
const jobId = "20000000-2000-4000-8000-000000000001";
const key = "30000000-3000-4000-8000-000000000001";
const input = {
  consent: true,
  source: {
    videoId: "VMj-3S1tku0",
    title: "Intro",
    creator: "Creator",
    startMs: 0,
    endMs: 60_000,
  },
  cues: [{ id: "cue-1", startMs: 0, endMs: 1_000, text: "Intro." }],
};

test("only an opt-in chapter job uses the reclamation contract", async () => {
  const env: Record<string, string> = {
    SUPABASE_URL: project,
    SUPABASE_ANON_KEY: "fixture-public",
    SUPABASE_SERVICE_ROLE_KEY: "fixture-secret",
    COUSREDETECTIVE_AI_APPROVED_USERS: user,
  };
  let calls: string[] = [];
  const dependencies = generationGateway(
    (key) => env[key],
    async (target, request) => {
      const path = new URL(String(target)).pathname;
      if (path === "/auth/v1/user") return Response.json({ id: user });
      const action = path.split("/").at(-1)!;
      calls.push(action);
      const body = JSON.parse(String(request?.body));
      assert.equal(body.p_user_id, user);
      if (action === "read_generation_job") {
        assert.equal(body.p_job_id, jobId);
        return Response.json({ message: "RESULT_ACKNOWLEDGED" }, {
          status: 400,
        });
      }
      assert.equal(body.p_idempotency_key, key);
      if (action === "acknowledge_generation_result") {
        assert.equal(body.p_job_id, jobId);
        return Response.json({ acknowledged: true });
      }
      assert.deepEqual(body.p_input, input);
      return Response.json({
        id: jobId,
        status: "queued",
        attempts: 0,
        retryAt: null,
        result: null,
        input,
      });
    },
  );
  assert.ok(dependencies);
  const handle = generationHandler(dependencies);
  function call(path: string, body?: Record<string, unknown>, auth = true) {
    return handle(
      new Request(`${project}/functions/v1/generation/${path}`, {
        method: body ? "POST" : "GET",
        headers: auth ? { authorization: "Bearer a.b.c" } : {},
        body: body ? JSON.stringify(body) : undefined,
      }),
    );
  }
  const capability = await call("capabilities");
  assert.equal((await capability.json()).chunkResultAckV1, true);
  assert.equal(
    (await call(`jobs/${jobId}/ack`, { idempotencyKey: key }, false)).status,
    401,
  );
  assert.equal(
    (await call(`jobs/${jobId}/ack`, { idempotencyKey: "invalid" })).status,
    400,
  );
  assert.equal(
    (await call("jobs", {
      idempotencyKey: key,
      input,
      reclaimAfterSave: "true",
    }))
      .status,
    400,
  );
  assert.deepEqual(calls, []);
  assert.equal(
    (await call("jobs", { idempotencyKey: key, input })).status,
    200,
  );
  assert.deepEqual(calls, ["create_generation_job"]);
  calls = [];
  const created = await call("jobs", {
    idempotencyKey: key,
    input,
    reclaimAfterSave: true,
  });
  assert.equal(created.status, 200);
  assert.ok(!("input" in (await created.json()).job));
  assert.deepEqual(calls, ["create_reclaimable_generation_job"]);
  calls = [];
  const acknowledged = await call(`jobs/${jobId}/ack`, { idempotencyKey: key });
  assert.equal(acknowledged.status, 200);
  assert.deepEqual(await acknowledged.json(), { acknowledged: true });
  const reclaimed = await call(`jobs/${jobId}`);
  assert.equal(reclaimed.status, 410);
  assert.deepEqual(await reclaimed.json(), {
    error: { code: "RESULT_ACKNOWLEDGED" },
  });
  assert.deepEqual(calls, [
    "acknowledge_generation_result",
    "read_generation_job",
  ]);
});
