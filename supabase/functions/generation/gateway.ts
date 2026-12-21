import {
  estimateTutorInputUnits,
  generateLesson,
  generateTutorAnswer,
  GenerationError,
} from "./gemini.ts";
import {
  type GenerationDependencies,
  type Job,
  RouteError,
} from "./handler.ts";
import {
  estimateVideoTutorUnits,
  generateVideoTutorAnswer,
  videoTutorSeconds,
} from "./video-tutor.ts";
import {
  estimateVideoEvidenceUnits,
  extractVideoEvidence,
} from "./video-evidence.ts";

type Env = (name: string) => string | undefined;
const rpcErrors = [
  "NOT_FOUND",
  "EXPIRED",
  "CONFLICT",
  "VALIDATION_FAILED",
  "STORAGE_LIMIT",
] as const;

function defaultKey(env: Env, name: string, legacy: string): string | null {
  const keys = env(name);
  if (!keys) return env(legacy) || null;
  try {
    const key = JSON.parse(keys)?.default;
    return typeof key === "string" && key ? key : null;
  } catch {
    return null;
  }
}

function projectOrigin(raw: string | undefined): string | null {
  if (!raw) return null;
  try {
    const url = new URL(raw);
    if (
      url.username || url.password || url.pathname !== "/" || url.search ||
      url.hash
    ) {
      return null;
    }
    const hosted = url.protocol === "https:" && !url.port &&
      /^[a-z0-9]{20}\.supabase\.co$/.test(url.hostname);
    const local = url.protocol === "http:" &&
      ["127.0.0.1", "localhost", "kong"].includes(url.hostname);
    return hosted || local ? url.origin : null;
  } catch {
    return null;
  }
}

function quota(value: string | undefined): number {
  if (!value || !/^\d+$/.test(value)) return 0;
  const result = Number(value);
  return Number.isSafeInteger(result) && result > 0 && result <= 1_000_000_000
    ? result
    : 0;
}

export function generationProjectGateway(
  env: Env,
  request: typeof fetch = fetch,
) {
  const origin = projectOrigin(env("SUPABASE_URL"));
  const publishable = defaultKey(
    env,
    "SUPABASE_PUBLISHABLE_KEYS",
    "SUPABASE_ANON_KEY",
  );
  const secret = defaultKey(
    env,
    "SUPABASE_SECRET_KEYS",
    "SUPABASE_SERVICE_ROLE_KEY",
  );
  if (!origin || !publishable || !secret) return null;
  const serviceHeaders: Record<string, string> = {
    "content-type": "application/json",
    apikey: secret,
  };
  if (!secret.startsWith("sb_secret_")) {
    serviceHeaders.authorization = `Bearer ${secret}`;
  }
  async function rpc<T>(name: string, args: Record<string, unknown>) {
    const response = await request(`${origin}/rest/v1/rpc/${name}`, {
      method: "POST",
      headers: serviceHeaders,
      body: JSON.stringify(args),
      signal: AbortSignal.timeout(8000),
      redirect: "error",
    });
    const value = await response.json();
    if (!response.ok) {
      const code = rpcErrors.find((item) => value?.message === item);
      throw new RouteError(code ?? "INTERNAL_ERROR");
    }
    return value as T;
  }

  return {
    rpc,
    async authenticate(token: string) {
      const response = await request(`${origin}/auth/v1/user`, {
        headers: { apikey: publishable, authorization: `Bearer ${token}` },
        redirect: "error",
        signal: AbortSignal.timeout(8000),
      });
      if ([401, 403].includes(response.status)) return null;
      if (!response.ok) throw new RouteError("INTERNAL_ERROR");
      const user = await response.json();
      return user?.is_anonymous !== true && typeof user?.id === "string"
        ? user.id
        : null;
    },
  };
}

export function generationGateway(
  env: Env,
  request: typeof fetch = fetch,
): GenerationDependencies | null {
  const project = generationProjectGateway(env, request);
  if (!project) return null;
  const { authenticate, rpc } = project;
  const apiKey = env("COUSREDETECTIVE_GEMINI_API_KEY");
  const rpm = quota(env("COUSREDETECTIVE_GEMINI_RPM"));
  const tpm = quota(env("COUSREDETECTIVE_GEMINI_TPM"));
  const rpd = quota(env("COUSREDETECTIVE_GEMINI_RPD"));
  const enabled = env("COUSREDETECTIVE_GEMINI_BILLING_UNLINKED") === "true" &&
    Boolean(apiKey && rpm && tpm && rpd);
  const approvedUsers = new Set(
    (env("COUSREDETECTIVE_AI_APPROVED_USERS") ??
      env("COUSREDETECTIVE_VIDEO_TUTOR_USERS") ?? "").split(",")
      .map((value) => value.trim().toLowerCase())
      .filter((value) =>
        /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(value)
      ),
  );
  const aiAllowed = (user: string) => approvedUsers.has(user.toLowerCase());
  const videoTutorAllowed = (user: string) => enabled && aiAllowed(user);

  async function withTutorLease<T>(
    user: string,
    units: number,
    generate: () => Promise<T>,
    videoSeconds?: number,
  ): Promise<T> {
    const video = videoSeconds !== undefined;
    const reservation = await rpc<{ leaseId: string } | { retryAt: string }>(
      video ? "reserve_video_tutor_request" : "reserve_tutor_request",
      {
        p_user_id: user,
        p_rpm: rpm,
        p_tpm: tpm,
        p_rpd: rpd,
        p_input_units: units,
        ...(video ? { p_video_seconds: videoSeconds } : {}),
      },
    );
    if (!("leaseId" in reservation)) {
      const seconds = Math.ceil(
        (Date.parse(reservation.retryAt) - Date.now()) / 1_000,
      );
      throw new RouteError(
        "QUOTA_EXHAUSTED",
        Number.isSafeInteger(seconds) ? Math.max(1, seconds) : undefined,
      );
    }
    let retrySeconds = 0;
    try {
      return await generate();
    } catch (error) {
      if (error instanceof GenerationError) {
        if (error.code === "QUOTA_EXHAUSTED") {
          retrySeconds = Math.max(1, error.retryAfterSeconds ?? 60);
        }
        const failure = error.providerFailure;
        if (failure) {
          console.warn(JSON.stringify({
            event: video ? "gemini_video_tutor_error" : "gemini_tutor_error",
            ...failure,
          }));
          if (
            video && failure.stage === "http" && !failure.googleReason &&
            (failure.httpStatus === 404 ||
              (failure.httpStatus === 400 &&
                failure.googleStatus === "INVALID_ARGUMENT"))
          ) {
            throw new RouteError("VIDEO_UNAVAILABLE");
          }
        }
      }
      throw error;
    } finally {
      // Recheck the account before returning the transient answer.
      await rpc<null>(
        video ? "finish_video_tutor_request" : "finish_tutor_request",
        {
          p_user_id: user,
          p_lease_id: reservation.leaseId,
          p_retry_after_seconds: retrySeconds,
        },
      );
    }
  }

  return {
    authenticate,
    enabled,
    aiAllowed,
    create: (user, key, input) =>
      rpc<Job>("create_generation_job", {
        p_user_id: user,
        p_idempotency_key: key,
        p_input: input,
      }),
    read: (user, job) =>
      rpc<Job>("read_generation_job", { p_user_id: user, p_job_id: job }),
    activeJob: async (user) => {
      const { job } = await rpc<{ job: Job | null }>(
        "read_active_generation_job",
        { p_user_id: user },
      );
      return job;
    },
    reserve: (user, job, units) =>
      rpc<{ job: Job; leaseId?: string }>("reserve_generation_step", {
        p_user_id: user,
        p_job_id: job,
        p_rpm: rpm,
        p_tpm: tpm,
        p_rpd: rpd,
        p_input_units: units,
      }),
    finish: (user, job, lease, status, result, retrySeconds) =>
      rpc<Job>("finish_generation_step", {
        p_user_id: user,
        p_job_id: job,
        p_lease_id: lease,
        p_status: status,
        p_result: result,
        p_retry_after_seconds: retrySeconds,
      }),
    cancel: (user, job) =>
      rpc<Job>("cancel_generation_job", { p_user_id: user, p_job_id: job }),
    async generate(input) {
      if (!enabled || !apiKey) throw new RouteError("GENERATION_DISABLED");
      try {
        return await generateLesson({ apiKey, input, fetcher: request });
      } catch (error) {
        if (error instanceof GenerationError && error.providerFailure) {
          console.warn(JSON.stringify({
            event: "gemini_generation_error",
            ...error.providerFailure,
          }));
        }
        throw error;
      }
    },
    async tutor(user, input) {
      if (!enabled || !apiKey) throw new RouteError("GENERATION_DISABLED");
      return await withTutorLease(
        user,
        estimateTutorInputUnits(input),
        () => generateTutorAnswer({ apiKey, input, fetcher: request }),
      );
    },
    videoTutorAllowed,
    async videoTutor(user, input) {
      if (!apiKey || !videoTutorAllowed(user)) {
        throw new RouteError("GENERATION_DISABLED");
      }
      const units = estimateVideoTutorUnits(input);
      if (units > tpm) throw new RouteError("QUOTA_EXHAUSTED");
      return await withTutorLease(
        user,
        units,
        () => generateVideoTutorAnswer(apiKey, input, request),
        videoTutorSeconds(input),
      );
    },
    async videoEvidence(user, window) {
      if (!apiKey || !videoTutorAllowed(user)) {
        throw new RouteError("GENERATION_DISABLED");
      }
      const units = estimateVideoEvidenceUnits(window);
      if (units > tpm) throw new RouteError("QUOTA_EXHAUSTED");
      return await withTutorLease(
        user,
        units,
        () => extractVideoEvidence(apiKey, window, request),
        videoTutorSeconds(window),
      );
    },
  };
}
