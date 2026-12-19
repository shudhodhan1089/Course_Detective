CREATE TABLE placement_results (
    lesson_id TEXT NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    quiz_id TEXT NOT NULL REFERENCES generation_checkpoints(idempotency_key) ON DELETE CASCADE,
    correct INTEGER NOT NULL CHECK (correct >= 0),
    total INTEGER NOT NULL CHECK (total BETWEEN 3 AND 5 AND correct <= total),
    assessed_at TEXT NOT NULL,
    PRIMARY KEY (lesson_id, quiz_id)
) STRICT, WITHOUT ROWID;
