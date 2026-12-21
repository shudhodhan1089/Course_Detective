import { deepStrictEqual, equal } from "node:assert/strict";
import { test } from "node:test";
import { generationGateway } from "../../supabase/functions/generation/gateway.ts";
import {
  type GenerationDependencies,
  generationHandler,
  type Job,
  RouteError,
} from "../../supabase/functions/generation/handler.ts";
import {
  GenerationError,
  type GenerationInput,
  type LessonOutput,
} from "../../supabase/functions/generation/gemini.ts";

const user = "361f655d-a442-4216-9dd0-7c7c919b14fd";
const jobId = "82bea160-944e-4c37-b95d-62037da08fba";
const lease = "ff405e98-bd75-411a-8278-2155d258a439";
const prefix = "https://example.invalid/functions/v1/generation/jobs";
const input: GenerationInput = {
  consent: true,
  source: {
    videoId: "eRsGyueVLvQ",
    title: "Sintel",
    creator: "Blender Foundation",
    startMs: 129000,
    endMs: 139000,
  },
  cues: [{ id: "cue-1", startMs: 129400, endMs: 133800, text: "Caption." }],
};
const lesson: LessonOutput = {
  title: "A lesson",
  objectives: ["Read the caption."],
  summary: "A summary.",
  sections: [{
    heading: "Caption context",
    body: "This section explains the caption.",
    evidenceIds: ["cue-1"],
  }],
};
const queued: Job = {
  id: jobId,
  status: "queued",
  input,
  result: null,
  retryAt: null,
  attempts: 0,
};

function deps(patch: Partial<GenerationDependencies> = {}) {
  return {
    enabled: true,
    authenticate: () => Promise.resolve({ userId: user, aiApproved: true }),
    create: () => Promise.resolve(queued),
    read: () => Promise.resolve(queued),
    reserve: () =>
      Promise.resolve({
        job: { ...queued, status: "generating" as const },
        leaseId: lease,
      }),
    finish: () =>
      Promise.resolve({ ...queued, status: "ready", result: lesson }),
    cancel: () => Promise.resolve({ ...queued, status: "cancelled" }),
    generate: () => Promise.resolve(lesson),
    ...patch,
  } satisfies GenerationDependencies;
}

function call(
  path = "",
  method = "POST",
  body?: unknown,
  auth = true,
): Request {
  return new Request(prefix + path, {
    method,
    headers: auth ? { authorization: "Bearer sample.access.token" } : {},
    body: body === undefined ? undefined : JSON.stringify(body),
  });
}

test("anonymous calls do not reach the job store", async () => {
  const handle = generationHandler(deps({
    create: () => Promise.reject(new Error("unexpected job access")),
  }));
  const response = await handle(call("", "POST", {}, false));
  equal(response.status, 401);
  deepStrictEqual(await response.json(), { error: { code: "AUTH_REQUIRED" } });
});

test("production approval blocks all AI before job writes or reservations and allows reading and cancellation", async () => {
  const env: Record<string, string> = {
    SUPABASE_URL: "https://abcdefghijklmnopqrst.supabase.co",
    SUPABASE_ANON_KEY: "fixture-publishable",
    SUPABASE_SERVICE_ROLE_KEY: "fixture-server",
    COUSREDETECTIVE_GEMINI_API_KEY: "fixture-gemini",
    COUSREDETECTIVE_GEMINI_RPM: "15",
    COUSREDETECTIVE_GEMINI_TPM: "250000",
    COUSREDETECTIVE_GEMINI_RPD: "500",
    COUSREDETECTIVE_GEMINI_BILLING_UNLINKED: "true",
    COUSREDETECTIVE_VIDEO_TUTOR_USERS: user.toUpperCase(),
    COUSREDETECTIVE_AI_APPROVED_USERS: "",
  };
  const endpoints: string[] = [];
  const request: typeof fetch = (url) => {
    const path = new URL(String(url)).pathname;
    endpoints.push(path);
    if (path === "/auth/v1/user") return Promise.resolve(Response.json({ id: user }));
    if (path.endsWith("/cancel_generation_job")) {
      return Promise.resolve(Response.json({ ...queued, status: "cancelled" }));
    }
    equal(path, "/rest/v1/rpc/read_generation_job");
    return Promise.resolve(Response.json(queued));
  };
  const gateway = generationGateway((name) => env[name], request);
  if (!gateway) throw new Error("expected gateway");
  const handle = generationHandler(gateway);
  const base = prefix.replace(/\/jobs$/, "");
  const capability = () => new Request(`${base}/capabilities`, {
    headers: { authorization: "Bearer sample.access.token" },
  });
  const { tutorV1, videoTutorV1, videoEvidenceV1 } = await (await handle(capability())).json();
  deepStrictEqual([tutorV1, videoTutorV1, videoEvidenceV1], [undefined, undefined, undefined]);
  for (const request of [call(), call(`/${jobId}/step`), ...[
    "/tutor", "/tutor/video", "/video-evidence",
  ].map((path) => new Request(base + path, {
    method: "POST",
    headers: { authorization: "Bearer sample.access.token" },
  }))]) {
    const response = await handle(request);
    equal(response.status, 403);
    deepStrictEqual(await response.json(), { error: { code: "AI_APPROVAL_REQUIRED" } });
  }
  equal(endpoints.every((path) => path === "/auth/v1/user"), true);
  equal((await handle(call(`/${jobId}`, "GET"))).status, 200);
  equal((await handle(call(`/${jobId}/cancel`))).status, 200);

  delete env.COUSREDETECTIVE_AI_APPROVED_USERS;
  const legacy = generationGateway((name) => env[name], request);
  if (!legacy) throw new Error("expected gateway");
  const available = await (await generationHandler(legacy)(capability())).json();
  deepStrictEqual([available.tutorV1, available.videoTutorV1, available.videoEvidenceV1], [true, true, true]);
});

test("a rostered email automatically unlocks AI only when Supabase Auth confirms it", async () => {
  const env: Record<string, string> = {
    SUPABASE_URL: "https://abcdefghijklmnopqrst.supabase.co",
    SUPABASE_ANON_KEY: "fixture-publishable",
    SUPABASE_SERVICE_ROLE_KEY: "fixture-server",
    COUSREDETECTIVE_GEMINI_API_KEY: "fixture-gemini",
    COUSREDETECTIVE_GEMINI_RPM: "15",
    COUSREDETECTIVE_GEMINI_TPM: "250000",
    COUSREDETECTIVE_GEMINI_RPD: "500",
    COUSREDETECTIVE_GEMINI_BILLING_UNLINKED: "true",
    COUSREDETECTIVE_AI_APPROVED_EMAILS: "  other@example.test, Learner@Example.test ",
  };
  const confirmedAt = "2026-12-20T00:00:00Z";
  let account = {
    id: user,
    email: "learner@example.test",
    confirmed_at: confirmedAt,
    email_confirmed_at: null as string | null,
    user_metadata: { email: "learner@example.test", email_confirmed_at: confirmedAt },
  };
  let creates = 0;
  const fetcher: typeof fetch = (url, options) => {
    const path = new URL(String(url)).pathname;
    if (path === "/auth/v1/user") return Promise.resolve(Response.json(account));
    equal(path, "/rest/v1/rpc/create_generation_job");
    equal(JSON.parse(String(options?.body)).p_user_id, user);
    creates++;
    return Promise.resolve(Response.json(queued));
  };
  const gateway = generationGateway((name) => env[name], fetcher);
  if (!gateway) throw new Error("expected gateway");
  const handle = generationHandler(gateway);
  const capability = () => new Request(prefix.replace(/\/jobs$/, "/capabilities"), {
    headers: { authorization: "Bearer sample.access.token" },
  });
  const enqueue = () => call("", "POST", { idempotencyKey: jobId, input });

  equal((await handle(enqueue())).status, 403);
  account = { ...account, email_confirmed_at: "invalid timestamp" };
  equal((await handle(enqueue())).status, 403);
  account = { ...account, email_confirmed_at: confirmedAt };
  const { tutorV1, videoTutorV1, videoEvidenceV1 } = await (await handle(capability())).json();
  deepStrictEqual([tutorV1, videoTutorV1, videoEvidenceV1], [true, true, true]);
  equal((await handle(enqueue())).status, 200);
  account = { ...account, email: "learner+alias@example.test" };
  equal((await handle(enqueue())).status, 403);

  account = { ...account, email: "learner@example.test" };
  delete env.COUSREDETECTIVE_AI_APPROVED_EMAILS;
  const revoked = generationGateway((name) => env[name], fetcher);
  if (!revoked) throw new Error("expected gateway");
  equal((await generationHandler(revoked)(enqueue())).status, 403);
  equal(creates, 1);
});

test("video-derived drafts require preview access before enqueueing or spending quota", async () => {
  const fromVideo = {
    ...input,
    evidenceOrigin: "video",
    includeQuiz: true,
  } as const;
  let created = 0;
  let reserved = 0;
  let approved = false;
  const handle = generationHandler(deps({
    videoTutorAllowed: (owner) => owner === user && approved,
    create: (owner, _, value) => {
      equal(owner, user);
      deepStrictEqual(value, fromVideo);
      created++;
      return Promise.resolve({ ...queued, input: value });
    },
    read: () => Promise.resolve({ ...queued, input: fromVideo }),
    reserve: () => {
      reserved++;
      return deps().reserve(user, jobId, 1);
    },
  }));
  const request = (input: unknown) =>
    call("", "POST", { idempotencyKey: lease, input });
  equal((await handle(request(fromVideo))).status, 503);
  equal((await handle(call(`/${jobId}/step`))).status, 503);
  equal(created, 0);
  equal(reserved, 0);
  approved = true;
  equal((await handle(request({ ...fromVideo, context: {} }))).status, 400);
  equal((await handle(request(fromVideo))).status, 200);
  equal((await handle(call(`/${jobId}/step`))).status, 200);
  equal(created, 1);
  equal(reserved, 1);
});

test("active draft lookup uses the authenticated owner and exposes only job status", async () => {
  const retryAt = "2026-12-18T12:15:00.000Z";
  let reads = 0;
  const unexpected = () => Promise.reject(new Error("unexpected job action"));
  const handle = generationHandler(deps({
    enabled: false,
    create: unexpected,
    read: unexpected,
    cancel: unexpected,
    activeJob: (owner) => {
      equal(owner, user);
      return Promise.resolve(
        ++reads === 1 ? { ...queued, status: "paused_quota", retryAt } : null,
      );
    },
  }));

  const denied = await handle(call("/active", "GET", undefined, false));
  equal(denied.status, 401);
  const wrongMethod = await handle(call("/active", "POST", {}));
  equal(wrongMethod.status, 405);
  equal(wrongMethod.headers.get("allow"), "GET");
  const existing = await handle(call("/active", "GET"));
  equal(existing.status, 200);
  equal(existing.headers.get("cache-control"), "no-store");
  deepStrictEqual(await existing.json(), {
    job: {
      id: jobId,
      status: "paused_quota",
      result: null,
      retryAt,
      attempts: 0,
    },
  });
  const missing = await handle(
    new Request("https://example.invalid/generation/jobs/active", {
      headers: { authorization: "Bearer sample.access.token" },
    }),
  );
  equal(missing.status, 200);
  deepStrictEqual(await missing.json(), { job: null });
  equal(reads, 2);

  const capability = await handle(
    new Request(prefix.replace(/\/jobs$/, "/capabilities"), {
      headers: { authorization: "Bearer sample.access.token" },
    }),
  );
  equal((await capability.json()).activeJobV1, true);
});

test("expired accounts cannot recover a blocking draft", async () => {
  const handle = generationHandler(deps({
    activeJob: () => Promise.reject(new RouteError("EXPIRED")),
  }));
  const response = await handle(call("/active", "GET"));
  equal(response.status, 403);
  deepStrictEqual(await response.json(), { error: { code: "EXPIRED" } });
});

test("generation capabilities are authenticated and do not need generation enabled", async () => {
  let authentications = 0;
  const unexpected = () => Promise.reject(new Error("unexpected job access"));
  const handle = generationHandler(deps({
    enabled: false,
    authenticate: (token) => {
      equal(token, "sample.access.token");
      authentications++;
      return Promise.resolve({ userId: user, aiApproved: true });
    },
    create: unexpected,
    read: unexpected,
    generate: unexpected,
  }));
  const headers = { authorization: "Bearer sample.access.token" };
  for (
    const path of [
      "/functions/v1/generation/capabilities",
      "/generation/capabilities",
    ]
  ) {
    const url = `https://example.invalid${path}`;
    const denied = await handle(new Request(url));
    equal(denied.status, 401);
    const response = await handle(new Request(url, { headers }));
    equal(response.status, 200);
    equal(response.headers.get("cache-control"), "no-store");
    deepStrictEqual(await response.json(), {
      chapterContextV1: true,
      chapterQuizV1: true,
    });
    const wrongMethod = await handle(
      new Request(url, { method: "POST", headers }),
    );
    equal(wrongMethod.status, 405);
    equal(wrongMethod.headers.get("allow"), "GET");
  }
  equal(authentications, 2);
});

test("create stores authenticated chapter context and quiz opt-in without exposing input", async () => {
  const contextualInput = {
    ...input,
    context: {
      before: [{
        id: "private-caption-before",
        startMs: input.source.startMs - 1_000,
        endMs: input.source.startMs,
        text: "Adjacent caption",
      }],
      after: [],
    },
    includeQuiz: true,
  };
  const handle = generationHandler(deps({
    create: (owner, key, data) => {
      equal(owner, user);
      equal(key, jobId);
      deepStrictEqual(data, contextualInput);
      return Promise.resolve({ ...queued, input: data });
    },
  }));
  const response = await handle(call("", "POST", {
    idempotencyKey: jobId,
    input: contextualInput,
  }));
  equal(response.status, 200);
  deepStrictEqual(await response.json(), {
    job: {
      id: jobId,
      status: "queued",
      attempts: 0,
      result: null,
      retryAt: null,
    },
  });
});

test("create validates consent and stores the authenticated owner without echoing captions", async () => {
  let calls = 0;
  const handle = generationHandler(deps({
    create: (owner, key, data) => {
      calls++;
      equal(owner, user);
      equal(key, jobId);
      deepStrictEqual(data, input);
      return Promise.resolve(queued);
    },
  }));
  const denied = await handle(call("", "POST", {
    idempotencyKey: jobId,
    input: { ...input, consent: false },
  }));
  equal(denied.status, 400);
  const response = await handle(call("", "POST", {
    idempotencyKey: jobId,
    input,
  }));
  equal(response.status, 200);
  equal((await response.json()).job.input, undefined);
  equal(calls, 1);
});

test("a bounded request rejects an oversized body before creating a job", async () => {
  const handle = generationHandler(deps({
    create: () => Promise.reject(new Error("unexpected job access")),
  }));
  const response = await handle(
    call("", "POST", { payload: "x".repeat(65536) }),
  );
  equal(response.status, 400);
});

test("step requires free configuration and an issued lease before generating", async () => {
  let calls = 0;
  const path = `/${jobId}/step`;
  const generate = () => {
    calls++;
    return Promise.resolve(lesson);
  };
  const disabled = generationHandler(deps({ enabled: false, generate }));
  equal((await disabled(call(path))).status, 503);

  const paused = generationHandler(deps({
    reserve: () =>
      Promise.resolve({
        job: {
          ...queued,
          status: "paused_quota",
          retryAt: new Date(Date.now() + 60000).toISOString(),
        },
      }),
    generate,
  }));
  const response = await paused(call(path));
  equal(response.status, 429);
  equal((await response.json()).error.code, "QUOTA_EXHAUSTED");
  equal(Number(response.headers.get("retry-after")) > 0, true);
  equal(calls, 0);
});

test("step reserves an input budget and commits the result with its lease", async () => {
  const handle = generationHandler(deps({
    reserve: (owner, id, units) => {
      equal(owner, user);
      equal(id, jobId);
      equal(units >= new TextEncoder().encode(input.cues[0].text).length, true);
      return Promise.resolve({
        job: { ...queued, status: "generating" },
        leaseId: lease,
      });
    },
    finish: (owner, id, actualLease, status, result, retry) => {
      deepStrictEqual([owner, id, actualLease, status, result, retry], [
        user,
        jobId,
        lease,
        "ready",
        lesson,
        0,
      ]);
      return Promise.resolve({ ...queued, status: "ready", result });
    },
  }));
  const response = await handle(call(`/${jobId}/step`));
  equal(response.status, 200);
  deepStrictEqual((await response.json()).job.result, lesson);
});

test("provider 429 checkpoints the active job and returns its retry time", async () => {
  const handle = generationHandler(deps({
    generate: () =>
      Promise.reject(new GenerationError("QUOTA_EXHAUSTED", "Quota", 120)),
    finish: (owner, id, actualLease, status, result, retry) => {
      deepStrictEqual([owner, id, actualLease, status, result, retry], [
        user,
        jobId,
        lease,
        "paused_quota",
        null,
        120,
      ]);
      return Promise.resolve({
        ...queued,
        status: "paused_quota",
        attempts: 1,
        retryAt: new Date(Date.now() + retry * 1000).toISOString(),
      });
    },
  }));
  const response = await handle(call(`/${jobId}/step`));
  equal(response.status, 429);
  equal((await response.json()).job.status, "paused_quota");
  equal(Number(response.headers.get("retry-after")) > 0, true);
});

test("a stale lease cannot return a successful lesson after cancellation", async () => {
  const handle = generationHandler(deps({
    finish: () => Promise.reject(new RouteError("CONFLICT")),
  }));
  const response = await handle(call(`/${jobId}/step`));
  equal(response.status, 409);
  deepStrictEqual(await response.json(), { error: { code: "CONFLICT" } });
});

test("gateway sends the user token only to Auth and bounds service access to this project", async () => {
  const env: Record<string, string> = {
    SUPABASE_URL: "https://abcdefghijklmnopqrst.supabase.co",
    SUPABASE_PUBLISHABLE_KEYS: '{"default":"sb_publishable_test"}',
    SUPABASE_SECRET_KEYS: '{"default":"sb_secret_test"}',
  };
  const endpoints: string[] = [];
  const gateway = generationGateway((key) => env[key], (address, options) => {
    const url = String(address);
    endpoints.push(url);
    const headers = new Headers(options?.headers);
    equal(options?.redirect, "error");
    if (url.endsWith("/auth/v1/user")) {
      equal(headers.get("apikey"), "sb_publishable_test");
      equal(headers.get("authorization"), "Bearer sample.access.token");
      return Promise.resolve(Response.json({ id: user }));
    }
    equal(headers.get("apikey"), "sb_secret_test");
    equal(headers.has("authorization"), false);
    if (url.endsWith("/rest/v1/rpc/read_active_generation_job")) {
      deepStrictEqual(JSON.parse(String(options?.body)), { p_user_id: user });
      return Promise.resolve(Response.json({ job: null }));
    }
    deepStrictEqual(JSON.parse(String(options?.body)), {
      p_user_id: user,
      p_job_id: jobId,
    });
    return Promise.resolve(Response.json(queued));
  });
  if (!gateway) throw new Error("expected gateway");
  equal(gateway.enabled, false);
  const handle = generationHandler(gateway);
  const response = await handle(call(`/${jobId}`, "GET"));
  equal(response.status, 200);
  const active = await handle(call("/active", "GET"));
  equal(active.status, 200);
  deepStrictEqual(await active.json(), { job: null });
  deepStrictEqual(endpoints, [
    env.SUPABASE_URL + "/auth/v1/user",
    env.SUPABASE_URL + "/rest/v1/rpc/read_generation_job",
    env.SUPABASE_URL + "/auth/v1/user",
    env.SUPABASE_URL + "/rest/v1/rpc/read_active_generation_job",
  ]);
  equal(
    generationGateway((key) =>
      key === "SUPABASE_URL" ? "https://example.invalid" : env[key]
    ),
    null,
  );
});

test("a Gemini rejection logs only safe codes and keeps the job queued", async ({ mock }) => {
  const warn = mock.method(console, "warn", () => {});
  const env: Record<string, string> = {
    SUPABASE_URL: "https://abcdefghijklmnopqrst.supabase.co",
    SUPABASE_PUBLISHABLE_KEYS: '{"default":"sb_publishable_test"}',
    SUPABASE_SECRET_KEYS: '{"default":"sb_secret_test"}',
    COUSREDETECTIVE_GEMINI_API_KEY: "private-test-key",
    COUSREDETECTIVE_GEMINI_BILLING_UNLINKED: "true",
    COUSREDETECTIVE_GEMINI_RPM: "15",
    COUSREDETECTIVE_GEMINI_TPM: "250000",
    COUSREDETECTIVE_GEMINI_RPD: "500",
  };
  let calls = 0;
  const gateway = generationGateway((name) => env[name], () => {
    calls++;
    return Promise.resolve(Response.json({
      error: {
        status: "INVALID_ARGUMENT",
        message: "private-test-key Caption.",
        details: [
          {
            "@type": "type.googleapis.com/google.rpc.ErrorInfo",
            reason: "private-test-key",
          },
          {
            "@type": "type.googleapis.com/google.rpc.ErrorInfo",
            reason: "API_KEY_INVALID",
            metadata: { key: "private-test-key" },
          },
        ],
      },
    }, { status: 400 }));
  });
  if (!gateway) throw new Error("expected gateway");
  const handle = generationHandler(deps({
    generate: gateway.generate,
    finish(_user, _job, _lease, status, result, delay) {
      equal(status, "queued");
      equal(result, null);
      equal(delay, 60);
      return Promise.resolve({ ...queued, attempts: 1 });
    },
  }));
  const response = await handle(call(`/${jobId}/step`));
  equal(response.status, 502);
  const payload = await response.json();
  deepStrictEqual(payload.error, { code: "PROVIDER_UNAVAILABLE" });
  equal(payload.job.status, "queued");
  equal(payload.job.attempts, 1);
  equal(calls, 1);
  equal(warn.mock.callCount(), 1);
  deepStrictEqual(JSON.parse(String(warn.mock.calls[0].arguments[0])), {
    event: "gemini_generation_error",
    stage: "http",
    httpStatus: 400,
    googleStatus: "INVALID_ARGUMENT",
    googleReason: "API_KEY_INVALID",
  });
});
