-- Keep the original caption as the authority. The search index stores tokens
-- only and uses a rowid map because evidence_cues is a WITHOUT ROWID table.
CREATE TABLE tutor_evidence_keys (
    id INTEGER PRIMARY KEY,
    source_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    UNIQUE (source_id, position),
    FOREIGN KEY (source_id, position) REFERENCES evidence_cues(source_id, position) ON DELETE CASCADE
) STRICT;

CREATE VIRTUAL TABLE tutor_evidence_fts USING fts5(
    source_key,
    cue_text,
    content = '',
    contentless_delete = 1,
    tokenize = 'unicode61'
);

INSERT INTO tutor_evidence_keys (source_id, position)
SELECT source_id, position FROM evidence_cues;

INSERT INTO tutor_evidence_fts (rowid, source_key, cue_text)
SELECT k.id, 'v' || replace(k.source_id, '-', ''), c.text
FROM tutor_evidence_keys k
JOIN evidence_cues c USING (source_id, position);

CREATE TRIGGER tutor_evidence_insert AFTER INSERT ON evidence_cues BEGIN
    INSERT INTO tutor_evidence_keys (source_id, position)
    VALUES (new.source_id, new.position);
    INSERT INTO tutor_evidence_fts (rowid, source_key, cue_text)
    VALUES (last_insert_rowid(), 'v' || replace(new.source_id, '-', ''), new.text);
END;

CREATE TRIGGER tutor_evidence_update AFTER UPDATE OF text ON evidence_cues BEGIN
    UPDATE tutor_evidence_fts
    SET source_key = 'v' || replace(new.source_id, '-', ''), cue_text = new.text
    WHERE rowid = (
        SELECT id FROM tutor_evidence_keys
        WHERE source_id = new.source_id AND position = new.position
    );
END;

CREATE TRIGGER tutor_evidence_delete AFTER DELETE ON tutor_evidence_keys BEGIN
    DELETE FROM tutor_evidence_fts WHERE rowid = old.id;
END;
