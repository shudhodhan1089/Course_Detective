interface VideoMetadata {
  durationSeconds: number;
  title: string;
  creator: string;
}

const errors = {
  NOT_FOUND: 404,
  METHOD_NOT_ALLOWED: 405,
  INVALID_VIDEO_ID: 400,
  SOURCE_UNAVAILABLE: 404,
  SOURCE_LIVE: 422,
  METADATA_QUOTA: 429,
  METADATA_UNAVAILABLE: 502,
  METADATA_DISABLED: 503,
} as const;

type ErrorCode = keyof typeof errors;
type VideoLookup = {
  metadata: VideoMetadata;
  publicVideo: boolean;
  embedAllowed: boolean;
};
type Lookup =
  | VideoLookup
  | { code: ErrorCode };

const provider = "https://www.googleapis.com/youtube/v3/videos";
const videoId = /^[A-Za-z0-9_-]{11}$/;
const route = /^\/(?:functions\/v1\/)?source-metadata\/?$/;
const maxResponseBytes = 16 * 1024;
const cacheLifetime = 10 * 60_000;
const maxCacheEntries = 256;
const maxConcurrent = 4;
const requestsPerMinute = 60;
const minute = 60_000;
const quotaReasons = new Set([
  "quotaExceeded",
  "rateLimitExceeded",
  "userRateLimitExceeded",
  "dailyLimitExceeded",
]);

function error(code: ErrorCode, retryAfter?: number): Response {
  const headers = new Headers({ "cache-control": "no-store" });
  if (retryAfter !== undefined) headers.set("retry-after", String(retryAfter));
  if (code === "METHOD_NOT_ALLOWED") headers.set("allow", "GET");
  return Response.json({ error: { code } }, { status: errors[code], headers });
}

function metadataResponse(result: VideoLookup): Response {
  return Response.json(result.metadata, {
    headers: {
      "cache-control": "no-store",
      "x-coursedetective-embed-allowed": String(result.embedAllowed),
    },
  });
}

function object(value: unknown): Record<string, unknown> | undefined {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : undefined;
}

function label(value: unknown): string | undefined {
  if (typeof value !== "string") return;
  const trimmed = value.trim();
  if (trimmed && [...trimmed].length <= 240 && !/\p{Cc}/u.test(trimmed)) {
    return trimmed;
  }
}

function durationSeconds(value: unknown): number | undefined {
  if (typeof value !== "string") return;
  // videos.list uses ISO 8601 days, hours, minutes and seconds. Years and
  // months cannot be converted to a fixed video duration.
  const parsed =
    /^P(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+(?:\.\d{1,3})?)S)?)?$/
      .exec(value);
  if (!parsed || parsed[0] !== value || value.endsWith("T")) return;
  const [, days, hours, minutes, seconds] = parsed;
  const total = Number(days ?? 0) * 86400 + Number(hours ?? 0) * 3600 +
    Number(minutes ?? 0) * 60 + Number(seconds ?? 0);
  if (total > 0 && Number.isSafeInteger(Math.round(total * 1000))) return total;
}

async function readMetadata(response: Response): Promise<unknown> {
  const reader = response.body?.getReader();
  if (!reader) return null;
  const bytes = new Uint8Array(maxResponseBytes);
  let offset = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      if (offset + value.length > bytes.length) {
        await reader.cancel();
        return null;
      }
      bytes.set(value, offset);
      offset += value.length;
    }
    return JSON.parse(
      new TextDecoder("utf-8", { fatal: true }).decode(
        bytes.subarray(0, offset),
      ),
    );
  } catch {
    return null;
  } finally {
    reader.releaseLock();
  }
}

async function fetchMetadata(
  fetcher: typeof fetch,
  id: string,
  key: string,
): Promise<Lookup> {
  const target = new URL(provider);
  target.searchParams.set("id", id);
  target.searchParams.set("part", "snippet,contentDetails,status");
  target.searchParams.set(
    "fields",
    "items(id,snippet(title,channelTitle,liveBroadcastContent),contentDetails(duration),status(privacyStatus,madeForKids,embeddable))",
  );
  try {
    const response = await fetcher(target, {
      headers: { accept: "application/json", "x-goog-api-key": key },
      redirect: "error",
      signal: AbortSignal.timeout(4_000),
    });
    if (response.status === 429) return { code: "METADATA_QUOTA" };
    const payload = object(await readMetadata(response));
    if (!response.ok) {
      const providerError = object(payload?.error);
      const details = providerError?.errors;
      if (
        providerError?.status === "RESOURCE_EXHAUSTED" ||
        Array.isArray(details) && details.some((entry) => {
            const reason = object(entry)?.reason;
            return typeof reason === "string" && quotaReasons.has(reason);
          })
      ) return { code: "METADATA_QUOTA" };
      return {
        code: response.status === 404
          ? "SOURCE_UNAVAILABLE"
          : "METADATA_UNAVAILABLE",
      };
    }
    const items = payload?.items;
    if (!Array.isArray(items) || items.length > 1) {
      return { code: "METADATA_UNAVAILABLE" };
    }
    if (items.length === 0) return { code: "SOURCE_UNAVAILABLE" };
    const item = object(items[0]);
    const snippet = object(item?.snippet);
    const status = object(item?.status);
    const privacy = status?.privacyStatus;
    if (item?.id !== id) return { code: "METADATA_UNAVAILABLE" };
    if (privacy === "private") return { code: "SOURCE_UNAVAILABLE" };
    if (privacy !== "public" && privacy !== "unlisted") {
      return { code: "METADATA_UNAVAILABLE" };
    }
    const broadcast = snippet?.liveBroadcastContent;
    if (broadcast === "live" || broadcast === "upcoming") {
      return { code: "SOURCE_LIVE" };
    }
    if (broadcast !== "none" && broadcast !== "completed") {
      return { code: "METADATA_UNAVAILABLE" };
    }
    const duration = durationSeconds(object(item?.contentDetails)?.duration);
    const title = label(snippet?.title);
    const creator = label(snippet?.channelTitle);
    if (!duration || !title || !creator) {
      return { code: "METADATA_UNAVAILABLE" };
    }
    return {
      metadata: { durationSeconds: duration, title, creator },
      publicVideo: privacy === "public",
      embedAllowed: status?.madeForKids === false && status.embeddable === true,
    };
  } catch {
    return { code: "METADATA_UNAVAILABLE" };
  }
}

export function sourceMetadataHandler(
  apiKey: string | undefined,
  fetcher: typeof fetch = fetch,
  now: () => number = Date.now,
) {
  const key = apiKey?.trim();
  const cache = new Map<string, { result: VideoLookup; expires: number }>();
  const pending = new Map<string, Promise<Lookup>>();
  let windowEnds = 0;
  let lookups = 0;
  let quotaUntil = 0;

  return async (request: Request): Promise<Response> => {
    const url = new URL(request.url);
    if (!route.test(url.pathname)) return error("NOT_FOUND");
    if (request.method !== "GET") return error("METHOD_NOT_ALLOWED");
    const id = url.searchParams.get("v");
    if (
      !id || id.length !== 11 || !videoId.test(id) ||
      url.searchParams.size !== 1
    ) {
      return error("INVALID_VIDEO_ID");
    }
    if (!key) return error("METADATA_DISABLED");

    const time = now();
    const cached = cache.get(id);
    if (cached && cached.expires > time) {
      return metadataResponse(cached.result);
    }
    if (cached) cache.delete(id);

    let lookup = pending.get(id);
    if (!lookup) {
      if (time >= windowEnds) {
        windowEnds = time + minute;
        lookups = 0;
      }
      if (time < quotaUntil || lookups >= requestsPerMinute) {
        return error(
          "METADATA_QUOTA",
          Math.ceil((Math.max(quotaUntil, windowEnds) - time) / 1000),
        );
      }
      if (pending.size >= maxConcurrent) return error("METADATA_QUOTA", 1);
      lookups++;
      lookup = fetchMetadata(fetcher, id, key).then((result) => {
        pending.delete(id);
        if ("metadata" in result && result.publicVideo) {
          if (cache.size >= maxCacheEntries) {
            const oldest = cache.keys().next().value;
            if (oldest !== undefined) cache.delete(oldest);
          }
          cache.set(id, {
            result,
            expires: now() + cacheLifetime,
          });
        } else if ("code" in result && result.code === "METADATA_QUOTA") {
          quotaUntil = now() + minute;
        }
        return result;
      });
      pending.set(id, lookup);
    }
    const result = await lookup;
    if ("code" in result) {
      return error(
        result.code,
        result.code === "METADATA_QUOTA" ? 60 : undefined,
      );
    }
    return metadataResponse(result);
  };
}
