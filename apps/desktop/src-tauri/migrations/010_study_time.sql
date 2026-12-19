CREATE TABLE study_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    elapsed_ms INTEGER NOT NULL CHECK (elapsed_ms > 0)
) STRICT;

CREATE INDEX study_sessions_by_course ON study_sessions(course_id);
