import {
  estimateGeminiInputUnits,
  GenerationError,
  type GenerationInput,
  type LessonOutput,
  normalizeGenerationInput,
  normalizeTutorInput,
  type TutorAnswer,
  type TutorInput,
} from "./gemini.ts";
import {
  normalizeVideoTutorInput,
  type VideoCitation,
  type VideoTutorAnswer,
  type VideoTutorInput,
  type VideoWindow,
} from "./video-tutor.ts";
import { normalizeVideoEvidenceInput } from "./video-evidence.ts";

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
  authenticate: (
    token: string,
  ) => Promise<{ userId: string; aiApproved: boolean } | null>;
  create: (user: string, key: string, input: GenerationInput) => Promise<Job>;
  createReclaimable?: (
    user: string,
    key: string,
    input: GenerationInput,
  ) => Promise<Job>;
  acknowledgeResult?: (
    user: string,
    job: string,
    key: string,
  ) => Promise<{ acknowledged: true }>;
  read: (user: string, job: string) => Promise<Job>;
  activeJob?: (user: string) => Promise<Job | null>;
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
  tutor?: (user: string, input: TutorInput) => Promise<TutorAnswer>;
  videoTutorAllowed?: (user: string) => boolean;
  videoTutor?: (
    user: string,
    input: VideoTutorInput,
  ) => Promise<VideoTutorAnswer>;
  videoEvidence?: (
    user: string,
    window: VideoWindow,
  ) => Promise<{ evidence: VideoCitation[] }>;
  enabled: boolean;
}

const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;
const routePattern =
  /^\/(?:functions\/v1\/)?generation\/jobs(?:\/([0-9a-fA-F-]+)(?:\/(step|cancel|ack))?)?$/;
const capabilitiesRoute = /^\/(?:functions\/v1\/)?generation\/capabilities$/;
const activeJobRoute = /^\/(?:functions\/v1\/)?generation\/jobs\/active$/;
const tutorRoute = /^\/(?:functions\/v1\/)?generation\/tutor$/;
const videoTutorRoute = /^\/(?:functions\/v1\/)?generation\/tutor\/video$/;
const videoEvidenceRoute = /^\/(?:functions\/v1\/)?generation\/video-evidence$/;
const maxBodyBytes = 64 * 1024;
const statuses = {
  AUTH_REQUIRED: 401,
  AI_APPROVAL_REQUIRED: 403,
  NOT_FOUND: 404,
  METHOD_NOT_ALLOWED: 405,
  EXPIRED: 403,
  CONFLICT: 409,
  RESULT_ACKNOWLEDGED: 410,
  VALIDATION_FAILED: 400,
  VIDEO_UNAVAILABLE: 422,
  STORAGE_LIMIT: 507,
  QUOTA_EXHAUSTED: 429,
  PROVIDER_UNAVAILABLE: 502,
  GENERATION_DISABLED: 503,
  INTERNAL_ERROR: 500,
} as const;

export class RouteError extends Error {
  readonly code: keyof typeof statuses;
  readonly retryAfterSeconds?: number;

  constructor(code: keyof typeof statuses, retryAfterSeconds?: number) {
    super(code);
    this.code = code;
    this.retryAfterSeconds = retryAfterSeconds;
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

async function readObject(
  request: Request,
  limit = maxBodyBytes,
): Promise<Record<string, unknown>> {
  const reader = request.body?.getReader();
  if (!reader) throw new RouteError("VALIDATION_FAILED");
  const buffer = new Uint8Array(limit);
  let total = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (total + value.length > limit) {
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
  if (input.evidenceOrigin === "video" && !deps.videoTutorAllowed?.(user)) {
    throw new RouteError("GENERATION_DISABLED");
  }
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
      const activeJob = activeJobRoute.test(path);
      const tutor = tutorRoute.test(path);
      const videoTutor = videoTutorRoute.test(path);
      const videoEvidence = videoEvidenceRoute.test(path);
      const route = routePattern.exec(path);
      if (
        (!capabilities && !activeJob && !tutor && !videoTutor &&
          !videoEvidence && !route) ||
        (route?.[1] && !uuid.test(route[1]))
      ) {
        throw new RouteError("NOT_FOUND");
      }
      const [, jobId, action] = route ?? [];
      const requiredMethod = capabilities || activeJob || (jobId && !action)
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
      const account = token && token.length <= 8192
        ? await deps.authenticate(token)
        : null;
      if (!account || !uuid.test(account.userId)) {
        throw new RouteError("AUTH_REQUIRED");
      }
      const { userId: user, aiApproved: approved } = account;
      if (
        !approved &&
        (tutor || videoTutor || videoEvidence || action === "step" ||
          (route && !jobId))
      ) throw new RouteError("AI_APPROVAL_REQUIRED");

      const videoAllowed = approved && deps.enabled &&
        (videoTutor || videoEvidence || capabilities) &&
        deps.videoTutorAllowed?.(user);

      if (capabilities) {
        return json({
          chapterContextV1: true,
          chapterQuizV1: true,
          ...(deps.activeJob ? { activeJobV1: true } : {}),
          ...(deps.createReclaimable && deps.acknowledgeResult
            ? { chunkResultAckV1: true }
            : {}),
          ...(approved && deps.enabled && deps.tutor ? { tutorV1: true } : {}),
          ...(videoAllowed && deps.videoTutor ? { videoTutorV1: true } : {}),
          ...(videoAllowed && deps.videoEvidence
            ? { videoEvidenceV1: true }
            : {}),
        });
      }
      if (activeJob) {
        if (!deps.activeJob) throw new RouteError("NOT_FOUND");
        const job = await deps.activeJob(user);
        return json({ job: job ? jobView(job) : null });
      }
      if (tutor) {
        if (!deps.enabled || !deps.tutor) {
          throw new RouteError("GENERATION_DISABLED");
        }
        const input = normalizeTutorInput(await readObject(request, 8_192));
        try {
          return json(await deps.tutor(user, input));
        } catch (error) {
          if (
            error instanceof GenerationError &&
            error.code === "VALIDATION_FAILED"
          ) return json({ error: { code: error.code } }, 422);
          throw error;
        }
      }
      if (videoTutor) {
        if (!videoAllowed || !deps.videoTutor) {
          throw new RouteError("GENERATION_DISABLED");
        }
        const input = normalizeVideoTutorInput(
          await readObject(request, 4_096),
        );
        try {
          return json(await deps.videoTutor(user, input));
        } catch (error) {
          if (
            error instanceof GenerationError &&
            error.code === "VALIDATION_FAILED"
          ) {
            return json({ error: { code: error.code } }, 422);
          }
          throw error;
        }
      }
      if (videoEvidence) {
        if (!videoAllowed || !deps.videoEvidence) {
          throw new RouteError("GENERATION_DISABLED");
        }
        const input = normalizeVideoEvidenceInput(
          await readObject(request, 1_024),
        );
        return json(await deps.videoEvidence(user, input));
      }
      if (!jobId) {
        const { idempotencyKey, input, reclaimAfterSave } = await readObject(
          request,
        );
        if (
          typeof idempotencyKey !== "string" || !uuid.test(idempotencyKey) ||
          (reclaimAfterSave !== undefined &&
            typeof reclaimAfterSave !== "boolean")
        ) {
          throw new RouteError("VALIDATION_FAILED");
        }
        const normalized = normalizeGenerationInput(input);
        if (
          normalized.evidenceOrigin === "video" &&
          (!deps.enabled || !deps.videoTutorAllowed?.(user))
        ) {
          throw new RouteError("GENERATION_DISABLED");
        }
        const create = reclaimAfterSave ? deps.createReclaimable : deps.create;
        if (!create) throw new RouteError("GENERATION_DISABLED");
        return json({
          job: jobView(await create(user, idempotencyKey, normalized)),
        });
      }
      if (action === "step") return await step(deps, user, jobId);
      if (action === "cancel") return jobReply(await deps.cancel(user, jobId));
      if (action === "ack") {
        if (!deps.acknowledgeResult) throw new RouteError("NOT_FOUND");
        const { idempotencyKey } = await readObject(request, 512);
        if (typeof idempotencyKey !== "string" || !uuid.test(idempotencyKey)) {
          throw new RouteError("VALIDATION_FAILED");
        }
        return json(await deps.acknowledgeResult(user, jobId, idempotencyKey));
      }
      return jobReply(await deps.read(user, jobId));
    } catch (error) {
      const code =
        error instanceof RouteError || error instanceof GenerationError
          ? error.code
          : "INTERNAL_ERROR";
      const retryAfterSeconds = code === "QUOTA_EXHAUSTED" &&
          (error instanceof RouteError || error instanceof GenerationError)
        ? error.retryAfterSeconds
        : undefined;
      return json(
        { error: { code, retryAfterSeconds } },
        statuses[code],
        retryAfterSeconds === undefined
          ? undefined
          : { "retry-after": String(retryAfterSeconds) },
      );
    }
  };
}
