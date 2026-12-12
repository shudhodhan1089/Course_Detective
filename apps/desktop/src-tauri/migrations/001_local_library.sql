CREATE TABLE courses (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE source_videos (
    id TEXT PRIMARY KEY,
    course_id TEXT NOT NULL UNIQUE REFERENCES courses(id) ON DELETE CASCADE,
    video_id TEXT NOT NULL,
    youtube_url TEXT NOT NULL,
    creator TEXT NOT NULL,
    caption_format TEXT CHECK (caption_format IN ('srt', 'vtt'))
) STRICT;

CREATE TABLE lessons (
    id TEXT PRIMARY KEY,
    course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    title TEXT NOT NULL,
    start_ms INTEGER NOT NULL CHECK (start_ms >= 0),
    end_ms INTEGER NOT NULL CHECK (end_ms > start_ms),
    UNIQUE (course_id, position)
) STRICT;

CREATE TABLE evidence_cues (
    source_id TEXT NOT NULL REFERENCES source_videos(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position > 0),
    original_cue_id TEXT,
    start_ms INTEGER NOT NULL CHECK (start_ms >= 0),
    end_ms INTEGER NOT NULL CHECK (end_ms > start_ms),
    text TEXT NOT NULL,
    PRIMARY KEY (source_id, position)
) STRICT, WITHOUT ROWID;

CREATE INDEX evidence_cue_range ON evidence_cues (source_id, start_ms, position, end_ms);

CREATE TABLE progress (
    lesson_id TEXT PRIMARY KEY REFERENCES lessons(id) ON DELETE CASCADE,
    completed INTEGER NOT NULL CHECK (completed IN (0, 1)),
    updated_at TEXT NOT NULL
) STRICT;

CREATE VIEW course_summary AS
SELECT c.id, c.title, c.archived, c.pinned, c.updated_at, s.creator, s.video_id,
       sum(l.end_ms - l.start_ms) / 60000.0 AS course_minutes,
       count(l.id) AS lesson_count,
       coalesce(sum(p.completed), 0) AS completed_lessons
FROM courses c
JOIN source_videos s ON s.course_id = c.id
JOIN lessons l ON l.course_id = c.id
LEFT JOIN progress p ON p.lesson_id = l.id
GROUP BY c.id;
