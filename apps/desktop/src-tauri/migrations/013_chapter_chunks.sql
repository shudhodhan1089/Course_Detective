CREATE TABLE chapter_chunk_runs (
    id TEXT PRIMARY KEY,
    lesson_id TEXT NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    project TEXT NOT NULL,
    user_id TEXT NOT NULL,
    source_id TEXT NOT NULL REFERENCES source_videos(id) ON DELETE CASCADE,
    video_id TEXT NOT NULL CHECK (length(video_id) = 11),
    title TEXT NOT NULL,
    creator TEXT NOT NULL,
    lesson_start_ms INTEGER NOT NULL CHECK (lesson_start_ms >= 0),
    lesson_end_ms INTEGER NOT NULL CHECK (lesson_end_ms > lesson_start_ms),
    is_video INTEGER NOT NULL CHECK (is_video IN (0, 1)),
    UNIQUE (lesson_id, project, user_id)
) STRICT;

CREATE TABLE chapter_chunks (
    run_id TEXT NOT NULL REFERENCES chapter_chunk_runs(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    start_ms INTEGER NOT NULL CHECK (start_ms >= 0),
    end_ms INTEGER NOT NULL CHECK (end_ms > start_ms AND end_ms - start_ms <= 1200000),
    idempotency_key TEXT NOT NULL UNIQUE,
    job_id TEXT,
    reclaim_after_save INTEGER NOT NULL DEFAULT 0 CHECK (reclaim_after_save IN (0, 1)),
    acknowledged INTEGER NOT NULL DEFAULT 0 CHECK (acknowledged IN (0, 1)),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 3),
    status TEXT NOT NULL DEFAULT 'queued'
        CHECK (status IN ('queued', 'generating', 'paused_quota', 'ready', 'skipped', 'failed', 'cancelled')),
    retry_at TEXT,
    message TEXT,
    input TEXT CHECK (input IS NULL OR json_type(input) = 'object'),
    result TEXT CHECK (result IS NULL OR json_type(result) = 'object'),
    PRIMARY KEY (run_id, position),
    CHECK ((status = 'ready') = (result IS NOT NULL)),
    CHECK (result IS NULL OR input IS NOT NULL),
    CHECK (acknowledged = 0 OR (reclaim_after_save = 1 AND status = 'ready'))
) STRICT, WITHOUT ROWID;

CREATE INDEX chapter_chunks_pending ON chapter_chunks (run_id, position)
    WHERE status NOT IN ('ready', 'skipped');

CREATE INDEX chapter_chunks_unacknowledged ON chapter_chunks (run_id, position)
    WHERE status = 'ready' AND reclaim_after_save = 1 AND acknowledged = 0;
