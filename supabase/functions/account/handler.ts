interface AccountDependencies {
  authenticate: (token: string) => Promise<string | null>;
  activity: (user: string, touch: boolean) => Promise<unknown>;
  requestDeletion: (user: string) => Promise<unknown>;
}

const userId = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;

function reply(body: unknown, status = 200): Response {
  return Response.json(body, {
    status,
    headers: { "cache-control": "no-store" },
  });
}

async function hasPayload(request: Request): Promise<boolean> {
  if (!request.body) return false;
  const reader = request.body.getReader();
  try {
    // The Edge gateway can forward a bodyless request as an empty stream.
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return false;
      if (value.byteLength > 0) return true;
    }
  } catch {
    return true;
  } finally {
    void reader.cancel().catch(() => {});
    reader.releaseLock();
  }
}

export function accountHandler(deps: AccountDependencies) {
  return async (request: Request): Promise<Response> => {
    const path = new URL(request.url).pathname;
    const activity = /^\/(?:functions\/v1\/)?account\/activity$/.test(path);
    const deletion = /^\/(?:functions\/v1\/)?account\/?$/.test(path);
    if (!activity && !deletion) {
      return reply({ error: { code: "NOT_FOUND" } }, 404);
    }
    if (
      activity && !["GET", "POST"].includes(request.method) ||
      deletion && request.method !== "DELETE"
    ) return reply({ error: { code: "METHOD_NOT_ALLOWED" } }, 405);

    const token = /^Bearer ([^\s,]+)$/i.exec(
      request.headers.get("authorization") ?? "",
    )?.[1];
    if (!token || token.length > 8192) {
      return reply({ error: { code: "AUTH_REQUIRED" } }, 401);
    }
    if (await hasPayload(request)) {
      return reply({ error: { code: "VALIDATION_FAILED" } }, 400);
    }

    try {
      const user = await deps.authenticate(token);
      if (!user || !userId.test(user)) {
        return reply({ error: { code: "AUTH_REQUIRED" } }, 401);
      }
      if (activity) {
        return reply(await deps.activity(user, request.method === "POST"));
      }
      return reply(await deps.requestDeletion(user), 202);
    } catch (error) {
      if (error && typeof error === "object" && "code" in error) {
        if (error.code === "NOT_FOUND" || error.code === "EXPIRED") {
          return reply({ error: { code: "EXPIRED" } }, 403);
        }
      }
      return reply({ error: { code: "INTERNAL_ERROR" } }, 500);
    }
  };
}
