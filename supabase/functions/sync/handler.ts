type Action = "enable" | "push" | "pull";

interface SyncDependencies {
  authenticate: (token: string) => Promise<string | null>;
  enable: (userId: string, epoch: number) => Promise<unknown>;
  push: (
    userId: string,
    epoch: number,
    mutations: unknown[],
  ) => Promise<unknown>;
  pull: (
    userId: string,
    epoch: number,
    cursor: number,
    limit: number,
  ) => Promise<unknown>;
}

const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;
const route = /^\/(?:functions\/v1\/)?sync\/(enable|push|pull)$/;
const maxBodyBytes = 128 * 1024;
const errorStatuses = {
  AUTH_REQUIRED: 401,
  VALIDATION_FAILED: 400,
  NOT_FOUND: 404,
  METHOD_NOT_ALLOWED: 405,
  EXPIRED: 403,
  CONFLICT: 409,
  STORAGE_LIMIT: 507,
  INTERNAL_ERROR: 500,
} as const;

function reply(body: unknown, status = 200): Response {
  return Response.json(body, {
    status,
    headers: { "cache-control": "no-store" },
  });
}

function failure(code: keyof typeof errorStatuses): Response {
  return reply({ error: { code } }, errorStatuses[code]);
}

async function readObject(
  request: Request,
): Promise<Record<string, unknown> | null> {
  const reader = request.body?.getReader();
  if (!reader) return null;
  const bytes = new Uint8Array(maxBodyBytes);
  let total = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (total + value.length > maxBodyBytes) {
        await reader.cancel();
        return null;
      }
      bytes.set(value, total);
      total += value.length;
    }
    const data = JSON.parse(
      new TextDecoder("utf-8", { fatal: true }).decode(
        bytes.subarray(0, total),
      ),
    );
    return data && typeof data === "object" && !Array.isArray(data)
      ? data
      : null;
  } catch {
    return null;
  } finally {
    reader.releaseLock();
  }
}

function integer(
  value: unknown,
  min: number,
  max = Number.MAX_SAFE_INTEGER,
): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) &&
    value >= min &&
    value <= max;
}

function queryNumber(
  query: URLSearchParams,
  name: string,
  fallback?: number,
): number {
  const value = query.getAll(name);
  if (value.length === 0) return fallback ?? NaN;
  return value.length === 1 && /^(0|[1-9][0-9]{0,15})$/.test(value[0])
    ? Number(value[0])
    : NaN;
}

function knownError(error: unknown): keyof typeof errorStatuses {
  if (error && typeof error === "object" && "code" in error) {
    switch (error.code) {
      case "NOT_FOUND":
      case "EXPIRED":
        // A valid JWT with no active profile must not expose another owner.
        return "EXPIRED";
      case "VALIDATION_FAILED":
      case "CONFLICT":
      case "STORAGE_LIMIT":
        return error.code;
    }
  }
  return "INTERNAL_ERROR";
}

export function syncHandler(deps: SyncDependencies) {
  return async (request: Request): Promise<Response> => {
    const url = new URL(request.url);
    const action = route.exec(url.pathname)?.[1] as Action | undefined;
    if (!action) return failure("NOT_FOUND");
    if (request.method !== (action === "pull" ? "GET" : "POST")) {
      return failure("METHOD_NOT_ALLOWED");
    }
    const token = /^Bearer ([^\s,]+)$/i.exec(
      request.headers.get("authorization") ?? "",
    )?.[1];
    if (!token || token.length > 8192) return failure("AUTH_REQUIRED");

    try {
      const user = await deps.authenticate(token);
      if (!user || !uuid.test(user)) return failure("AUTH_REQUIRED");
      if (action === "pull") {
        const query = url.searchParams;
        const epoch = queryNumber(query, "epoch");
        const cursor = queryNumber(query, "cursor", 0);
        const limit = queryNumber(query, "limit", 25);
        if (
          request.body ||
          [...query.keys()].some((key) =>
            !["epoch", "cursor", "limit"].includes(key)
          ) ||
          !integer(epoch, 1) || !integer(cursor, 0) || !integer(limit, 1, 50)
        ) {
          return failure("VALIDATION_FAILED");
        }
        return reply(await deps.pull(user, epoch, cursor, limit));
      }

      if (url.search) return failure("VALIDATION_FAILED");
      const body = await readObject(request);
      if (!body || !integer(body.epoch, 1)) return failure("VALIDATION_FAILED");
      if (action === "enable") {
        return Object.keys(body).length === 1
          ? reply(await deps.enable(user, body.epoch))
          : failure("VALIDATION_FAILED");
      }
      if (
        Object.keys(body).length !== 2 || !Array.isArray(body.mutations) ||
        body.mutations.length < 1 || body.mutations.length > 20
      ) {
        return failure("VALIDATION_FAILED");
      }
      return reply(await deps.push(user, body.epoch, body.mutations));
    } catch (error) {
      return failure(knownError(error));
    }
  };
}
