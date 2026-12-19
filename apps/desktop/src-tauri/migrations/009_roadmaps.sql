CREATE TABLE roadmaps (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 240),
    revision INTEGER NOT NULL CHECK (revision > 0),
    updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE roadmap_items (
    roadmap_id TEXT NOT NULL REFERENCES roadmaps(id) ON DELETE CASCADE,
    course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    PRIMARY KEY (roadmap_id, course_id),
    UNIQUE (roadmap_id, position)
) STRICT, WITHOUT ROWID;

CREATE INDEX roadmap_items_course ON roadmap_items (course_id);

CREATE TABLE roadmap_prerequisites (
    roadmap_id TEXT NOT NULL,
    course_id TEXT NOT NULL,
    required_course_id TEXT NOT NULL CHECK (required_course_id <> course_id),
    PRIMARY KEY (roadmap_id, course_id, required_course_id),
    FOREIGN KEY (roadmap_id, course_id) REFERENCES roadmap_items (roadmap_id, course_id) ON DELETE CASCADE,
    FOREIGN KEY (roadmap_id, required_course_id) REFERENCES roadmap_items (roadmap_id, course_id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;

CREATE INDEX roadmap_prerequisites_required ON roadmap_prerequisites (roadmap_id, required_course_id);
