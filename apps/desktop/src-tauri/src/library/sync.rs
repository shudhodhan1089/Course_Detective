use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use super::{Library, Result, MAX_TIMESTAMP_MS, NOW};

const WRONG_ACCOUNT: &str = "Sync is off for this account. Enable it explicitly to continue.";
const INVALID_REPLY: &str = "The cloud returned an invalid sync response.";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    pub epoch: i64,
    pub cursor: i64,
    pub pending: u32,
    pub unmatched: u32,
    pub superseded_resets: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Scope {
    record_id: String,
    course_id: String,
    lesson_id: String,
    kind: Kind,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Progress,
    Note,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushReply {
    epoch: i64,
    acks: Vec<Ack>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ack {
    mutation_id: String,
    record_id: String,
    version: i64,
    status: AckStatus,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum AckStatus {
    Applied,
    Unchanged,
    ConflictCopy,
    Tombstoned,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullReply {
    epoch: i64,
    next_cursor: i64,
    has_more: bool,
    records: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Remote {
    #[serde(flatten)]
    scope: Scope,
    version: i64,
    cursor: i64,
    deleted: bool,
    value: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NoteValue {
    markdown: String,
    #[serde(deserialize_with = "explicit_optional")]
    timestamp_ms: Option<i64>,
}

fn explicit_optional<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<i64>, D::Error> {
    Option::deserialize(deserializer)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProgressValue {
    completed: bool,
}

fn valid_uuid(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}

fn valid_server_number(value: i64) -> bool {
    (1..=MAX_TIMESTAMP_MS).contains(&value)
}

impl Library {
    pub fn sync_state(&self, project: &str, user: &str) -> Result<Option<SyncState>> {
        Ok(self
            .connect()?
            .query_row(
                "SELECT epoch, cursor,
                    (SELECT count(*) FROM sync_dirty) + (SELECT count(*) FROM sync_outbox),
                    (SELECT count(*) FROM sync_remote r
                     WHERE r.applied = 0
                     AND NOT EXISTS (SELECT 1 FROM sync_dirty d WHERE d.record_id = r.record_id)
                     AND NOT EXISTS (SELECT 1 FROM sync_outbox o WHERE o.record_id = r.record_id)),
                    superseded_resets
                 FROM sync_binding WHERE project = ?1 AND user_id = ?2 AND active = 1",
                params![project, user],
                |row| {
                    Ok(SyncState {
                        epoch: row.get(0)?,
                        cursor: row.get(1)?,
                        pending: row.get(2)?,
                        unmatched: row.get(3)?,
                        superseded_resets: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn sync_enable(&self, project: &str, user: &str, epoch: i64) -> Result<()> {
        if project.is_empty() || !valid_uuid(user) || !valid_server_number(epoch) {
            return Err(WRONG_ACCOUNT.into());
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "UPDATE sync_binding SET active = 1 WHERE project = ?1 AND user_id = ?2 AND epoch = ?3",
            params![project, user, epoch],
        )? == 1
        {
            tx.commit()?;
            return Ok(());
        }
        clear_binding(&tx)?;
        tx.execute(
            "INSERT INTO sync_binding (singleton, project, user_id, epoch) VALUES (1, ?1, ?2, ?3)",
            params![project, user, epoch],
        )?;
        tx.execute_batch(
            "INSERT INTO sync_enqueue
             SELECT n.id, l.course_id, n.lesson_id, 'note', 'upsert',
                    json_object('markdown', n.markdown, 'timestampMs', n.timestamp_ms)
             FROM lesson_notes n JOIN lessons l ON l.id = n.lesson_id;
             INSERT INTO sync_enqueue
             SELECT p.lesson_id, l.course_id, p.lesson_id, 'progress', 'upsert',
                    json_object('completed', json(iif(p.completed, 'true', 'false')))
             FROM progress p JOIN lessons l ON l.id = p.lesson_id;",
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn sync_disable(&self, project: &str, user: &str) -> Result<()> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE sync_binding SET active = 0 WHERE project = ?1 AND user_id = ?2",
            params![project, user],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn sync_batch(&self, project: &str, user: &str, epoch: i64) -> Result<Vec<Value>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_binding(&tx, project, user, epoch)?;
        if let Some(payload) = tx
            .query_row("SELECT payload FROM sync_outbox LIMIT 1", [], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
        {
            return Ok(vec![
                serde_json::from_str(&payload).map_err(|_| INVALID_REPLY)?
            ]);
        }
        let queued = tx
            .query_row(
                "SELECT record_id, course_id, lesson_id, kind, operation, base_version, value
                 FROM sync_dirty ORDER BY rowid LIMIT 1",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, Option<String>>(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((record_id, course_id, lesson_id, kind, operation, base, body)) = queued else {
            return Ok(Vec::new());
        };
        let mutation_id = Uuid::new_v4().to_string();
        let mut payload = json!({
            "mutationId": mutation_id, "recordId": record_id, "courseId": course_id,
            "lessonId": lesson_id, "kind": kind, "operation": operation, "baseVersion": base
        });
        if let Some(body) = body {
            payload["value"] = serde_json::from_str(&body).map_err(|_| INVALID_REPLY)?;
        }
        tx.execute(
            "INSERT INTO sync_outbox VALUES (?1, ?2, ?3)",
            params![mutation_id, record_id, payload.to_string()],
        )?;
        tx.execute("DELETE FROM sync_dirty WHERE record_id = ?1", [record_id])?;
        tx.commit()?;
        Ok(vec![payload])
    }

    pub fn sync_ack(&self, project: &str, user: &str, epoch: i64, reply: &Value) -> Result<()> {
        let reply: PushReply = serde_json::from_value(reply.clone()).map_err(|_| INVALID_REPLY)?;
        let [ack] = reply.acks.as_slice() else {
            return Err(INVALID_REPLY.into());
        };
        if reply.epoch != epoch || !valid_server_number(ack.version) || !valid_uuid(&ack.record_id)
        {
            return Err(INVALID_REPLY.into());
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_binding(&tx, project, user, epoch)?;
        let (id, payload): (String, String) = tx
            .query_row(
                "SELECT record_id, payload FROM sync_outbox WHERE mutation_id = ?1",
                [&ack.mutation_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(INVALID_REPLY)?;
        let sent: Value = serde_json::from_str(&payload).map_err(|_| INVALID_REPLY)?;
        let base = sent["baseVersion"].as_i64().ok_or(INVALID_REPLY)?;
        if (ack.record_id != id) != (ack.status == AckStatus::ConflictCopy)
            || (ack.status == AckStatus::ConflictCopy
                && (sent["kind"] != "note" || ack.version != 1))
            || (ack.record_id == id && ack.version < base)
        {
            return Err(INVALID_REPLY.into());
        }

        if ack.status == AckStatus::Tombstoned && sent["kind"] == "note" {
            preserve_deleted_note_edit(&tx, &sent)?;
            tx.execute("DELETE FROM sync_dirty WHERE record_id = ?1", [&id])?;
        } else if ack.record_id == id {
            tx.execute(
                "UPDATE sync_dirty SET base_version = max(base_version, ?2)
                 WHERE record_id = ?1 AND base_version = ?3",
                params![id, ack.version, base],
            )?;
        }
        tx.execute(
            "INSERT INTO sync_acked VALUES (?1, ?2)
             ON CONFLICT (record_id) DO UPDATE SET version = max(version, excluded.version)",
            params![ack.record_id, ack.version],
        )?;
        tx.execute(
            "UPDATE sync_remote SET applied = 0 WHERE record_id = ?1",
            [&id],
        )?;
        tx.execute(
            "DELETE FROM sync_outbox WHERE mutation_id = ?1",
            [&ack.mutation_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn sync_pull(
        &self,
        project: &str,
        user: &str,
        epoch: i64,
        expected_cursor: i64,
        reply: &Value,
    ) -> Result<()> {
        let reply: PullReply = serde_json::from_value(reply.clone()).map_err(|_| INVALID_REPLY)?;
        if reply.epoch != epoch
            || reply.records.len() > 50
            || (reply.has_more && reply.records.is_empty())
        {
            return Err(INVALID_REPLY.into());
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if require_binding(&tx, project, user, epoch)? != expected_cursor {
            return Err(INVALID_REPLY.into());
        }
        let mut cursor = expected_cursor;
        for payload in &reply.records {
            let entry: Remote =
                serde_json::from_value(payload.clone()).map_err(|_| INVALID_REPLY)?;
            if !valid_remote(&entry) || entry.cursor <= cursor {
                return Err(INVALID_REPLY.into());
            }
            cursor = entry.cursor;
            let changed = tx.execute(
                "INSERT INTO sync_remote (record_id, version, cursor, payload) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (record_id) DO UPDATE SET version = excluded.version, cursor = excluded.cursor,
                    payload = excluded.payload, applied = 0 WHERE excluded.version > sync_remote.version",
                params![entry.scope.record_id, entry.version, entry.cursor, payload.to_string()],
            )?;
            if changed != 1 {
                return Err(INVALID_REPLY.into());
            }
        }
        if cursor != reply.next_cursor {
            return Err(INVALID_REPLY.into());
        }
        retire_superseded_reset(&tx)?;
        apply_waiting_records(&tx)?;
        tx.execute("UPDATE sync_binding SET cursor = ?1", [cursor])?;
        tx.commit()?;
        Ok(())
    }
}

fn require_binding(tx: &Transaction<'_>, project: &str, user: &str, epoch: i64) -> Result<i64> {
    tx.query_row(
        "SELECT cursor FROM sync_binding WHERE project = ?1 AND user_id = ?2 AND epoch = ?3 AND active = 1",
        params![project, user, epoch],
        |row| row.get(0),
    )
    .optional()?
    .ok_or_else(|| WRONG_ACCOUNT.into())
}

fn clear_binding(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "DELETE FROM sync_binding; DELETE FROM sync_dirty; DELETE FROM sync_outbox;
         DELETE FROM sync_remote; DELETE FROM sync_acked;",
    )?;
    Ok(())
}

fn valid_remote(entry: &Remote) -> bool {
    let scope = &entry.scope;
    valid_uuid(&scope.record_id)
        && valid_uuid(&scope.course_id)
        && valid_uuid(&scope.lesson_id)
        && (scope.kind != Kind::Progress || scope.record_id == scope.lesson_id)
        && valid_server_number(entry.cursor)
        && valid_server_number(entry.version)
        && if entry.deleted {
            entry.value.is_null()
        } else if scope.kind == Kind::Note {
            serde_json::from_value::<NoteValue>(entry.value.clone()).is_ok_and(|note| {
                note.markdown.len() <= 32_768
                    && note
                        .timestamp_ms
                        .is_none_or(|ts| (0..=MAX_TIMESTAMP_MS).contains(&ts))
            })
        } else {
            serde_json::from_value::<ProgressValue>(entry.value.clone()).is_ok()
        }
}

fn retire_superseded_reset(tx: &Transaction<'_>) -> Result<()> {
    // A reset may already have committed if the network dropped its reply.
    // Pulling precedes only after a definitive server 409 or between pushes.
    // A larger version disqualifies the old reset even if its receipt exists.
    let removed = tx.execute(
        "DELETE FROM sync_outbox AS sent WHERE json_extract(sent.payload, '$.operation') = 'reset'
         AND EXISTS (SELECT 1 FROM sync_remote r
                     WHERE r.record_id = sent.record_id
                     AND r.version > json_extract(sent.payload, '$.baseVersion'))",
        [],
    )?;
    if removed > 0 {
        tx.execute(
            "UPDATE sync_binding SET superseded_resets = superseded_resets + ?1",
            [removed],
        )?;
    }
    Ok(())
}

fn apply_waiting_records(tx: &Transaction<'_>) -> Result<()> {
    let mut select = tx.prepare(
        "SELECT r.payload, l.start_ms, l.end_ms FROM sync_remote r
         JOIN lessons l ON l.id = json_extract(r.payload, '$.lessonId')
                       AND l.course_id = json_extract(r.payload, '$.courseId')
         WHERE r.applied = 0 AND NOT EXISTS (
            SELECT 1 FROM sync_acked a WHERE a.record_id = r.record_id AND a.version > r.version
         ) AND NOT EXISTS (SELECT 1 FROM sync_dirty d WHERE d.record_id = r.record_id)
           AND NOT EXISTS (SELECT 1 FROM sync_outbox o WHERE o.record_id = r.record_id)
         ORDER BY r.cursor",
    )?;
    let rows = select
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    tx.execute("UPDATE sync_binding SET applying = 1", [])?;
    for (payload, start, end) in rows {
        let entry: Remote = serde_json::from_str(&payload).map_err(|_| INVALID_REPLY)?;
        if apply_record(tx, &entry, start, end)? {
            tx.execute(
                "UPDATE sync_remote SET applied = 1 WHERE record_id = ?1",
                [&entry.scope.record_id],
            )?;
        }
    }
    tx.execute("UPDATE sync_binding SET applying = 0", [])?;
    Ok(())
}

fn apply_record(tx: &Transaction<'_>, entry: &Remote, start: i64, end: i64) -> Result<bool> {
    let scope = &entry.scope;
    match (scope.kind, entry.deleted) {
        (Kind::Note, false) => {
            let note: NoteValue =
                serde_json::from_value(entry.value.clone()).map_err(|_| INVALID_REPLY)?;
            if note
                .timestamp_ms
                .is_some_and(|time| !(start..end).contains(&time))
            {
                return Ok(false);
            }
            let written = tx.execute(
                &format!("INSERT INTO lesson_notes (id, lesson_id, markdown, timestamp_ms, created_at, updated_at)
                          VALUES (?1, ?2, ?3, ?4, {NOW}, {NOW})
                          ON CONFLICT (id) DO UPDATE SET markdown = excluded.markdown,
                          timestamp_ms = excluded.timestamp_ms, updated_at = excluded.updated_at
                          WHERE lesson_notes.lesson_id = excluded.lesson_id"),
                params![scope.record_id, scope.lesson_id, note.markdown, note.timestamp_ms],
            )?;
            if written == 0 {
                return Ok(false);
            }
        }
        (Kind::Note, true) => {
            tx.execute(
                "DELETE FROM lesson_notes WHERE id = ?1 AND lesson_id = ?2",
                params![scope.record_id, scope.lesson_id],
            )?;
        }
        (Kind::Progress, false) => {
            let progress: ProgressValue =
                serde_json::from_value(entry.value.clone()).map_err(|_| INVALID_REPLY)?;
            tx.execute(
                &format!(
                    "INSERT INTO progress (lesson_id, completed, updated_at) VALUES (?1, ?2, {NOW})
                          ON CONFLICT (lesson_id) DO UPDATE SET completed = excluded.completed,
                          updated_at = excluded.updated_at"
                ),
                params![scope.lesson_id, progress.completed],
            )?;
        }
        (Kind::Progress, true) => {
            tx.execute(
                "DELETE FROM progress WHERE lesson_id = ?1",
                [&scope.lesson_id],
            )?;
        }
    }
    Ok(true)
}

fn preserve_deleted_note_edit(tx: &Transaction<'_>, sent: &Value) -> Result<()> {
    if sent["operation"] != "upsert" {
        return Ok(());
    }
    let id = sent["recordId"].as_str().ok_or(INVALID_REPLY)?;
    let lesson = sent["lessonId"].as_str().ok_or(INVALID_REPLY)?;
    tx.execute("UPDATE sync_binding SET applying = 1", [])?;
    tx.execute(
        &format!("INSERT INTO lesson_notes (id, lesson_id, markdown, timestamp_ms, created_at, updated_at)
                  SELECT ?3, lesson_id, markdown, timestamp_ms, {NOW}, {NOW}
                  FROM lesson_notes WHERE id = ?1 AND lesson_id = ?2"),
        params![id, lesson, Uuid::new_v4().to_string()],
    )?;
    tx.execute("UPDATE sync_binding SET applying = 0", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = "https://example.supabase.co";

    fn fixture() -> (
        tempfile::TempDir,
        Library,
        super::super::CourseDetail,
        String,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("sync.sqlite3")).unwrap();
        let input = serde_json::from_value(json!({
            "title": "Sample course", "creator": "Sample creator",
            "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
            "chapters": [{"title": "First chapter", "startSeconds": 0, "endSeconds": 42}]
        }))
        .unwrap();
        let course = library.create_course(input, None).unwrap();
        (dir, library, course, Uuid::new_v4().to_string())
    }

    fn ack(sent: &Value, record: &str, version: i64, status: &str) -> Value {
        json!({"epoch":1, "acks":[{
            "mutationId": sent["mutationId"], "recordId":record, "version":version, "status":status
        }]})
    }

    fn page(cursor: i64, records: Vec<Value>) -> Value {
        json!({"epoch": 1, "nextCursor": cursor, "hasMore": false, "records": records})
    }

    fn note(course: &str, lesson: &str, id: &str, version: i64, cursor: i64, text: &str) -> Value {
        json!({
            "recordId":id, "courseId":course, "lessonId":lesson, "kind":"note",
            "version":version, "cursor":cursor, "deleted":false,
            "value":{"markdown":text, "timestampMs":null}, "conflictOf":null, "resetVersion":0
        })
    }

    #[test]
    fn opt_in_retry_pause_and_local_edit_keep_one_stable_mutation() {
        let (dir, library, course, user) = fixture();
        let course_id = &course.summary.id;
        let lesson = &course.lessons[0].id;
        let saved =
            serde_json::to_value(library.create_lesson_note(course_id, lesson).unwrap()).unwrap();
        let note_id = saved["id"].as_str().unwrap();
        library
            .save_lesson_note(course_id, lesson, note_id, "draft", None)
            .unwrap();
        assert!(library.sync_state(PROJECT, &user).unwrap().is_none());
        assert!(library.sync_batch(PROJECT, &user, 1).is_err());
        library.sync_enable(PROJECT, &user, 1).unwrap();
        let first = library.sync_batch(PROJECT, &user, 1).unwrap().remove(0);
        let library = Library::initialize(dir.path().join("sync.sqlite3")).unwrap();
        library.sync_disable(PROJECT, &user).unwrap();
        assert!(library.sync_batch(PROJECT, &user, 1).is_err());
        library
            .save_lesson_note(course_id, lesson, note_id, "later", None)
            .unwrap();
        library.sync_enable(PROJECT, &user, 1).unwrap();
        assert_eq!(
            library.sync_batch(PROJECT, &user, 1).unwrap().as_slice(),
            std::slice::from_ref(&first)
        );
        library
            .sync_ack(PROJECT, &user, 1, &ack(&first, note_id, 1, "applied"))
            .unwrap();
        let next = library.sync_batch(PROJECT, &user, 1).unwrap().remove(0);
        assert_ne!(first["mutationId"], next["mutationId"]);
        assert_eq!(next["value"]["markdown"], "later");
        assert_eq!(next["baseVersion"], 1);
        let another = Uuid::new_v4().to_string();
        assert!(library.sync_batch(PROJECT, &another, 1).is_err());
        library.sync_enable(PROJECT, &another, 1).unwrap();
        assert!(library.sync_state(PROJECT, &user).unwrap().is_none());
        assert_eq!(
            library.sync_batch(PROJECT, &another, 1).unwrap()[0]["baseVersion"],
            0
        );
    }

    #[test]
    fn conflict_copies_and_unknown_records_survive_atomic_paged_pull() {
        let (_dir, library, course, user) = fixture();
        let course_id = &course.summary.id;
        let lesson = &course.lessons[0].id;
        let saved =
            serde_json::to_value(library.create_lesson_note(course_id, lesson).unwrap()).unwrap();
        let note_id = saved["id"].as_str().unwrap();
        library
            .save_lesson_note(course_id, lesson, note_id, "local", None)
            .unwrap();
        library.sync_enable(PROJECT, &user, 1).unwrap();
        let sent = library.sync_batch(PROJECT, &user, 1).unwrap().remove(0);
        let copy = Uuid::new_v4().to_string();
        library
            .sync_ack(PROJECT, &user, 1, &ack(&sent, &copy, 1, "conflict_copy"))
            .unwrap();
        let absent = Uuid::new_v4().to_string();
        let unknown = note(&absent, &absent, &absent, 1, 3, "unknown course");
        let records = vec![
            note(course_id, lesson, note_id, 2, 1, "remote"),
            note(course_id, lesson, &copy, 1, 2, "local"),
            unknown,
        ];
        assert!(library
            .sync_pull(PROJECT, &user, 1, 0, &page(4, records.clone()))
            .is_err());
        assert_eq!(
            library.sync_state(PROJECT, &user).unwrap().unwrap().cursor,
            0
        );
        library
            .sync_pull(PROJECT, &user, 1, 0, &page(3, records))
            .unwrap();
        let notes = library.list_lesson_notes(course_id, lesson).unwrap();
        assert_eq!(notes.len(), 2);
        let notes = serde_json::to_value(notes).unwrap();
        let notes = notes.as_array().unwrap();
        assert!(notes
            .iter()
            .any(|n| n["id"] == note_id && n["markdown"] == "remote"));
        assert!(notes
            .iter()
            .any(|n| n["id"] == copy && n["markdown"] == "local"));
        let state = library.sync_state(PROJECT, &user).unwrap().unwrap();
        assert_eq!((state.cursor, state.unmatched, state.pending), (3, 1, 0));
    }

    #[test]
    fn cloud_version_can_retire_an_obsolete_reset_without_leaking_it_to_new_account() {
        let (_dir, library, course, user) = fixture();
        let course_id = &course.summary.id;
        let lesson = &course.lessons[0].id;
        library.sync_enable(PROJECT, &user, 1).unwrap();
        library
            .set_lesson_completed(course_id, lesson, true)
            .unwrap();
        let completed = library.sync_batch(PROJECT, &user, 1).unwrap().remove(0);
        library
            .sync_ack(PROJECT, &user, 1, &ack(&completed, lesson, 1, "applied"))
            .unwrap();
        library
            .set_lesson_completed(course_id, lesson, false)
            .unwrap();
        let reset = library.sync_batch(PROJECT, &user, 1).unwrap().remove(0);
        assert_eq!(reset["operation"], "reset");
        assert!(reset.get("value").is_none());
        let entry = json!({
            "recordId":lesson, "courseId":course_id, "lessonId":lesson, "kind":"progress",
            "version":2, "cursor":2, "deleted":false, "value":{"completed":true}
        });
        library
            .sync_pull(PROJECT, &user, 1, 0, &page(2, vec![entry]))
            .unwrap();
        assert!(library.sync_batch(PROJECT, &user, 1).unwrap().is_empty());
        assert!(library.get_course(course_id).unwrap().lessons[0].completed);
        assert_eq!(
            library
                .sync_state(PROJECT, &user)
                .unwrap()
                .unwrap()
                .superseded_resets,
            1
        );
    }

    #[test]
    fn cloud_tombstones_cannot_resurrect_a_note_and_keep_unsent_work_as_a_local_copy() {
        let (_dir, library, course, user) = fixture();
        let course_id = &course.summary.id;
        let lesson = &course.lessons[0].id;
        let saved =
            serde_json::to_value(library.create_lesson_note(course_id, lesson).unwrap()).unwrap();
        let id = saved["id"].as_str().unwrap();
        library
            .save_lesson_note(course_id, lesson, id, "unsent content", None)
            .unwrap();
        library.sync_enable(PROJECT, &user, 1).unwrap();
        let sent = library.sync_batch(PROJECT, &user, 1).unwrap().remove(0);
        library
            .sync_ack(PROJECT, &user, 1, &ack(&sent, id, 3, "tombstoned"))
            .unwrap();
        let tombstone = json!({
            "recordId":id, "courseId":course_id, "lessonId":lesson,
            "kind":"note", "version":3, "cursor":3, "deleted":true, "value":null
        });
        library
            .sync_pull(PROJECT, &user, 1, 0, &page(3, vec![tombstone]))
            .unwrap();
        let notes =
            serde_json::to_value(library.list_lesson_notes(course_id, lesson).unwrap()).unwrap();
        assert_eq!(notes.as_array().unwrap().len(), 1);
        assert_ne!(notes[0]["id"], id);
        assert_eq!(notes[0]["markdown"], "unsent content");
        assert!(library.sync_batch(PROJECT, &user, 1).unwrap().is_empty());
    }
}
