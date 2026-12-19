CREATE TABLE video_study_evidence (
    lesson_id TEXT PRIMARY KEY REFERENCES lessons(id) ON DELETE CASCADE,
    video_id TEXT NOT NULL CHECK (length(video_id) = 11),
    start_ms INTEGER NOT NULL CHECK (start_ms >= 0),
    end_ms INTEGER NOT NULL CHECK (end_ms > start_ms AND end_ms - start_ms <= 120000),
    evidence TEXT NOT NULL CHECK (json_valid(evidence) AND json_type(evidence) = 'array' AND json_array_length(evidence) BETWEEN 1 AND 8)
) STRICT;

ALTER TABLE generation_checkpoints ADD COLUMN video_evidence INTEGER NOT NULL DEFAULT 0
    CHECK (video_evidence IN (0, 1));
