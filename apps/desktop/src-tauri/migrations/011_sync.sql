CREATE TABLE sync_binding (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    project TEXT NOT NULL,
    user_id TEXT NOT NULL,
    epoch INTEGER NOT NULL CHECK (epoch > 0),
    cursor INTEGER NOT NULL DEFAULT 0 CHECK (cursor >= 0),
    active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1)),
    superseded_resets INTEGER NOT NULL DEFAULT 0 CHECK (superseded_resets >= 0),
    applying INTEGER NOT NULL DEFAULT 0 CHECK (applying IN (0, 1))
) STRICT;

-- A change remains editable until a request is prepared. After that point
-- the payload is immutable even if the connection fails or another edit arrives.
CREATE TABLE sync_dirty (
    record_id TEXT PRIMARY KEY NOT NULL,
    course_id TEXT NOT NULL,
    lesson_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('progress', 'note')),
    operation TEXT NOT NULL CHECK (operation IN ('upsert', 'reset', 'delete')),
    base_version INTEGER NOT NULL CHECK (base_version >= 0),
    value TEXT
) STRICT;

CREATE TABLE sync_outbox (
    mutation_id TEXT PRIMARY KEY NOT NULL,
    record_id TEXT NOT NULL UNIQUE,
    payload TEXT NOT NULL
) STRICT;

-- Keep the newest version per ID, including records for an absent local course.
CREATE TABLE sync_remote (
    record_id TEXT PRIMARY KEY NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    cursor INTEGER NOT NULL UNIQUE CHECK (cursor > 0),
    payload TEXT NOT NULL,
    applied INTEGER NOT NULL DEFAULT 0 CHECK (applied IN (0, 1))
) STRICT;

CREATE TABLE sync_acked (
    record_id TEXT PRIMARY KEY NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0)
) STRICT;

CREATE VIEW sync_enqueue AS
SELECT record_id, course_id, lesson_id, kind, operation, value FROM sync_dirty WHERE 0;

CREATE TRIGGER sync_enqueue_write INSTEAD OF INSERT ON sync_enqueue
WHEN EXISTS (SELECT 1 FROM sync_binding WHERE applying = 0)
BEGIN
    INSERT INTO sync_dirty (record_id, course_id, lesson_id, kind, operation, base_version, value)
    VALUES (NEW.record_id, NEW.course_id, NEW.lesson_id, NEW.kind, NEW.operation,
            max(coalesce((SELECT version FROM sync_remote WHERE record_id = NEW.record_id AND applied = 1), 0),
                coalesce((SELECT version FROM sync_acked WHERE record_id = NEW.record_id), 0)), NEW.value)
    ON CONFLICT (record_id) DO UPDATE SET operation = excluded.operation, value = excluded.value;
END;

CREATE TRIGGER sync_note_insert AFTER INSERT ON lesson_notes BEGIN
    INSERT INTO sync_enqueue
    SELECT NEW.id, course_id, NEW.lesson_id, 'note', 'upsert',
           json_object('markdown', NEW.markdown, 'timestampMs', NEW.timestamp_ms)
    FROM lessons WHERE id = NEW.lesson_id;
END;

CREATE TRIGGER sync_note_update AFTER UPDATE OF markdown, timestamp_ms ON lesson_notes
WHEN OLD.markdown IS NOT NEW.markdown OR OLD.timestamp_ms IS NOT NEW.timestamp_ms
BEGIN
    INSERT INTO sync_enqueue
    SELECT NEW.id, course_id, NEW.lesson_id, 'note', 'upsert',
           json_object('markdown', NEW.markdown, 'timestampMs', NEW.timestamp_ms)
    FROM lessons WHERE id = NEW.lesson_id;
END;

CREATE TRIGGER sync_note_delete BEFORE DELETE ON lesson_notes BEGIN
    INSERT INTO sync_enqueue
    SELECT OLD.id, course_id, OLD.lesson_id, 'note', 'delete', NULL
    FROM lessons WHERE id = OLD.lesson_id;
END;

CREATE TRIGGER sync_progress_insert AFTER INSERT ON progress
WHEN NEW.completed = 1
BEGIN
    INSERT INTO sync_enqueue
    SELECT NEW.lesson_id, course_id, NEW.lesson_id, 'progress', 'upsert', '{"completed":true}'
    FROM lessons WHERE id = NEW.lesson_id;
END;

CREATE TRIGGER sync_progress_update AFTER UPDATE OF completed ON progress
WHEN NEW.completed <> OLD.completed
BEGIN
    INSERT INTO sync_enqueue
    SELECT NEW.lesson_id, course_id, NEW.lesson_id, 'progress',
           CASE WHEN NEW.completed = 1 THEN 'upsert' ELSE 'reset' END,
           CASE WHEN NEW.completed = 1 THEN '{"completed":true}' END
    FROM lessons WHERE id = NEW.lesson_id;
END;

-- Capture courses removed locally before their child rows cascade.
CREATE TRIGGER sync_lesson_delete BEFORE DELETE ON lessons BEGIN
    INSERT INTO sync_enqueue
    SELECT id, OLD.course_id, OLD.id, 'note', 'delete', NULL
    FROM lesson_notes WHERE lesson_id = OLD.id;

    INSERT INTO sync_enqueue
    SELECT OLD.id, OLD.course_id, OLD.id, 'progress', 'delete', NULL
    WHERE EXISTS (SELECT 1 FROM progress WHERE lesson_id = OLD.id);
END;
