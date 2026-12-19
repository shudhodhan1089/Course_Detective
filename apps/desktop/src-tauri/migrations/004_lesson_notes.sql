CREATE TABLE lesson_notes (
    id TEXT PRIMARY KEY,
    lesson_id TEXT NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    markdown TEXT NOT NULL DEFAULT '' CHECK (length(CAST(markdown AS BLOB)) <= 32768),
    timestamp_ms INTEGER CHECK (timestamp_ms >= 0),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE INDEX lesson_notes_by_lesson ON lesson_notes (lesson_id, created_at DESC);
