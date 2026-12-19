CREATE TABLE flashcards (
    id TEXT PRIMARY KEY,
    lesson_id TEXT NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    front TEXT NOT NULL CHECK (length(CAST(front AS BLOB)) BETWEEN 1 AND 500),
    back TEXT NOT NULL CHECK (length(CAST(back AS BLOB)) BETWEEN 1 AND 2000),
    due_at_ms INTEGER NOT NULL CHECK (due_at_ms >= 0),
    interval_days INTEGER NOT NULL DEFAULT 0 CHECK (interval_days IN (0, 1, 3, 7, 14, 30, 60)),
    revision INTEGER NOT NULL DEFAULT 0 CHECK (revision BETWEEN 0 AND 4294967295)
) STRICT;

CREATE INDEX flashcards_by_lesson_due ON flashcards (lesson_id, due_at_ms);

CREATE TABLE flashcard_reviews (
    card_id TEXT NOT NULL REFERENCES flashcards(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision BETWEEN 1 AND 4294967295),
    reviewed_at_ms INTEGER NOT NULL CHECK (reviewed_at_ms >= 0),
    rating TEXT NOT NULL CHECK (rating IN ('again', 'remembered')),
    PRIMARY KEY (card_id, revision)
) STRICT;
