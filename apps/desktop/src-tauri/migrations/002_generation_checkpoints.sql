CREATE TABLE generation_checkpoints (
    lesson_id TEXT NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    project TEXT NOT NULL,
    user_id TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    job_id TEXT,
    status TEXT NOT NULL DEFAULT 'queued'
        CHECK (status IN ('queued', 'generating', 'paused_quota', 'ready', 'failed', 'cancelled')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 3),
    retry_at TEXT,
    result TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (lesson_id, project, user_id),
    CHECK (job_id IS NOT NULL OR (status = 'queued' AND attempts = 0)),
    CHECK ((status = 'ready') = (result IS NOT NULL)),
    CHECK (result IS NULL OR json_type(result) = 'object')
) STRICT;
