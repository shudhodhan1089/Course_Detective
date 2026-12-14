import {
  estimateGeminiInputUnits,
  GenerationError,
  type GenerationInput,
  type LessonOutput,
  normalizeGenerationInput,
} from "./gemini.ts";

export type JobStatus =
  | "queued"
  | "generating"
  | "paused_quota"
  | "ready"
  | "failed"
  | "cancelled";

export interface Job {
  id: string;
  status: JobStatus;
  input?: GenerationInput;
  result: LessonOutput | null;
  retryAt: string | null;
  attempts: number;
}

export interface GenerationDependencies {
  authenticate: (token: string) => Promise<string | null>;
  create: (user: string, key: string, input: GenerationInput) => Promise<Job>;
  read: (user: string, job: string) => Promise<Job>;
  reserve: (
    user: string,
    job: string,
    units: number,
  ) => Promise<{ job: Job; leaseId?: string }>;
  finish: (
    user: string,
    job: string,
    lease: string,
    status: JobStatus,
    result: LessonOutput | null,
    retrySeconds: number,
  ) => Promise<Job>;
  cancel: (user: string, job: string) => Promise<Job>;
  generate: (input: GenerationInput) => Promise<LessonOutput>;
  enabled: boolean;
}

const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;
const routePattern =
  /^\/(?:functions\/v1\/)?generation\/jobs(?:\/([0-9a-fA-F-]+)(?:\/(step|cancel))?)?$/;
const capabilitiesRoute = /^\/(?:functions\/v1\/)?generation\/capabilities$/;
const maxBodyBytes = 64 * 1024;
const statuses = {
  AUTH_REQUIRED: 401,
  NOT_FOUND: 404,
  METHOD_NOT_ALLOWED: 405,
  EXPIRED: 403,
  CONFLICT: 409,
  VALIDATION_FAILED: 400,
  STORAGE_LIMIT: 507,
  QUOTA_EXHAUSTED: 429,
  PROVIDER_UNAVAILABLE: 502,
  GENERATION_DISABLED: 503,
  INTERNAL_ERROR: 500,
} as const;

export class RouteError extends Error {
  readonly code: keyof typeof statuses;

  constructor(code: keyof typeof statuses) {
    super(code);
    this.code = code;
  }
}

function json(value: unknown, status = 200, headers?: HeadersInit): Response {
  const responseHeaders = new Headers(headers);
  responseHeaders.set("cache-control", "no-store");
  return Response.json(value, { status, headers: responseHeaders });
}

function jobView(job: Job) {
  const { id, status, result, retryAt, attempts } = job;
  return { id, status, result, retryAt, attempts };
}

function jobReply(job: Job, error?: GenerationError) {
  let code = error?.code;
  if (job.status === "paused_quota") code = "QUOTA_EXHAUSTED";
  if (!code) return json({ job: jobView(job) });
  const retryMs = job.retryAt ? Date.parse(job.retryAt) - Date.now() : 0;
  const retryAfter = Math.ceil(retryMs / 1000);
  const seconds = Number.isSafeInteger(retryAfter) && retryAfter > 0
    ? retryAfter
    : undefined;
  return json(
    { error: { code, retryAfterSeconds: seconds }, job: jobView(job) },
    code === "VALIDATION_FAILED" ? 422 : statuses[code],
    seconds === undefined ? undefined : { "retry-after": String(seconds) },
  );
}

async function readObject(request: Request): Promise<Record<string, unknown>> {
  const reader = request.body?.getReader();
  if (!reader) throw new RouteError("VALIDATION_FAILED");
  const buffer = new Uint8Array(maxBodyBytes);
  let total = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (total + value.length > maxBodyBytes) {
        await reader.cancel();
        throw new RouteError("VALIDATION_FAILED");
      }
      buffer.set(value, total);
      total += value.length;
    }
    const text = new TextDecoder("utf-8", { fatal: true }).decode(
      buffer.subarray(0, total),
    );
    const value = JSON.parse(text);
    if (!value || Array.isArray(value) || typeof value !== "object") {
      throw new RouteError("VALIDATION_FAILED");
    }
    return value;
  } catch {
    throw new RouteError("VALIDATION_FAILED");
  } finally {
    reader.releaseLock();
  }
}

async function step(
  deps: GenerationDependencies,
  user: string,
  jobId: string,
): Promise<Response> {
  if (!deps.enabled) throw new RouteError("GENERATION_DISABLED");
  const current = await deps.read(user, jobId);
  if (["ready", "failed", "cancelled"].includes(current.status)) {
    return jobReply(current);
  }
  const input = normalizeGenerationInput(current.input);
  const { job, leaseId } = await deps.reserve(
    user,
    jobId,
    estimateGeminiInputUnits(input),
  );
  if (!leaseId) return jobReply(job);

  let result: LessonOutput;
  try {
    result = await deps.generate(input);
  } catch (error) {
    const providerError = error instanceof GenerationError ? error : null;
    const status = providerError?.code === "QUOTA_EXHAUSTED"
      ? "paused_quota"
      : providerError?.code === "VALIDATION_FAILED"
      ? "failed"
      : "queued";
    const updated = await deps.finish(
      user,
      jobId,
      leaseId,
      status,
      null,
      providerError?.retryAfterSeconds ?? (status === "failed" ? 0 : 60),
    );
    if (!providerError) {
      return json({
        error: { code: "PROVIDER_UNAVAILABLE" },
        job: jobView(updated),
      }, 502);
    }
    return jobReply(updated, providerError);
  }
  return jobReply(await deps.finish(user, jobId, leaseId, "ready", result, 0));
}

export function generationHandler(deps: GenerationDependencies) {
  return async (request: Request): Promise<Response> => {
    try {
      const path = new URL(request.url).pathname;
      const capabilities = capabilitiesRoute.test(path);
      const route = routePattern.exec(path);
      if ((!capabilities && !route) || (route?.[1] && !uuid.test(route[1]))) {
        throw new RouteError("NOT_FOUND");
      }
      const [, jobId, action] = route ?? [];
      const requiredMethod = capabilities || (jobId && !action)
        ? "GET"
        : "POST";
      if (request.method !== requiredMethod) {
        return json({ error: { code: "METHOD_NOT_ALLOWED" } }, 405, {
          allow: requiredMethod,
        });
      }

      const authorization = request.headers.get("authorization") ?? "";
      const token = /^Bearer ([\w-]+\.[\w-]+\.[\w-]+)$/i.exec(
        authorization,
      )?.[1];
      const user = token && token.length <= 8192
        ? await deps.authenticate(token)
        : null;
      if (!user || !uuid.test(user)) throw new RouteError("AUTH_REQUIRED");

      if (capabilities) return json({ chapterContextV1: true });
      if (!jobId) {
        const { idempotencyKey, input } = await readObject(request);
        if (typeof idempotencyKey !== "string" || !uuid.test(idempotencyKey)) {
          throw new RouteError("VALIDATION_FAILED");
        }
        return json({
          job: jobView(
            await deps.create(
              user,
              idempotencyKey,
              normalizeGenerationInput(input),
            ),
          ),
        });
      }
      if (action === "step") return await step(deps, user, jobId);
      if (action === "cancel") return jobReply(await deps.cancel(user, jobId));
      return jobReply(await deps.read(user, jobId));
    } catch (error) {
      const code =
        error instanceof RouteError || error instanceof GenerationError
          ? error.code
          : "INTERNAL_ERROR";
      return json({ error: { code } }, statuses[code]);
    }
  };
}
