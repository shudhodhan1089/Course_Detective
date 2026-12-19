ALTER TABLE generation_checkpoints ADD COLUMN include_quiz INTEGER NOT NULL DEFAULT 0
    CHECK (include_quiz IN (0, 1));

CREATE TABLE quiz_attempts (
    id TEXT PRIMARY KEY,
    lesson_id TEXT NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    quiz_id TEXT NOT NULL REFERENCES generation_checkpoints(idempotency_key) ON DELETE CASCADE,
    choices TEXT NOT NULL CHECK (json_valid(choices) AND json_type(choices) = 'array'),
    correct INTEGER NOT NULL CHECK (correct >= 0),
    total INTEGER NOT NULL CHECK (total BETWEEN 3 AND 5 AND correct <= total),
    submitted_at TEXT NOT NULL
) STRICT;

CREATE INDEX quiz_attempts_by_lesson ON quiz_attempts (lesson_id, quiz_id, submitted_at DESC);
