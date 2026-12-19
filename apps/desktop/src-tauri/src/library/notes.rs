use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::Serialize;
use uuid::Uuid;

use super::{milliseconds, seconds, Library, Result, NOW};

const MAX_MARKDOWN_BYTES: usize = 32 * 1024;
const MISSING_LESSON: &str = "That lesson is no longer in this course.";
const MISSING_NOTE: &str = "That note is no longer in this lesson.";
const INVALID_TIMESTAMP: &str = "Choose a bookmark time within the chapter.";

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonNote {
    id: String,
    markdown: String,
    timestamp_seconds: Option<f64>,
    updated_at: String,
}

impl Library {
    pub fn list_lesson_notes(&self, course_id: &str, lesson_id: &str) -> Result<Vec<LessonNote>> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        lesson_bounds(&transaction, course_id, lesson_id)?;
        let mut notes = transaction.prepare(
            "SELECT id, markdown, timestamp_ms, updated_at FROM lesson_notes
             WHERE lesson_id = ?1 ORDER BY created_at DESC, rowid DESC",
        )?;
        let notes = notes
            .query_map([lesson_id], note_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(notes)
    }

    pub fn create_lesson_note(&self, course_id: &str, lesson_id: &str) -> Result<LessonNote> {
        self.connect()?
            .query_row(
                &format!(
                    "INSERT INTO lesson_notes (id, lesson_id, created_at, updated_at)
                     SELECT ?3, id, {NOW}, {NOW} FROM lessons WHERE course_id = ?1 AND id = ?2
                     RETURNING id, markdown, timestamp_ms, updated_at"
                ),
                params![course_id, lesson_id, Uuid::new_v4().to_string()],
                note_row,
            )
            .optional()?
            .ok_or_else(|| MISSING_LESSON.into())
    }

    pub fn save_lesson_note(
        &self,
        course_id: &str,
        lesson_id: &str,
        note_id: &str,
        markdown: &str,
        timestamp_seconds: Option<f64>,
    ) -> Result<LessonNote> {
        if markdown.len() > MAX_MARKDOWN_BYTES {
            return Err("Use up to 32 KiB of Markdown in one note.".into());
        }
        if markdown
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\t' | '\n' | '\r'))
        {
            return Err("Remove unsupported control characters from the note.".into());
        }

        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (start_ms, end_ms) = lesson_bounds(&transaction, course_id, lesson_id)?;
        let timestamp_ms = timestamp_seconds
            .map(|time| {
                let millis = milliseconds(time).ok_or(INVALID_TIMESTAMP)?;
                if time < seconds(start_ms)
                    || time >= seconds(end_ms)
                    || !(start_ms..end_ms).contains(&millis)
                {
                    return Err(INVALID_TIMESTAMP);
                }
                Ok(millis)
            })
            .transpose()?;
        let saved = transaction
            .query_row(
                &format!(
                    "UPDATE lesson_notes SET markdown = ?3, timestamp_ms = ?4, updated_at = {NOW}
                     WHERE lesson_id = ?1 AND id = ?2
                     RETURNING id, markdown, timestamp_ms, updated_at"
                ),
                params![lesson_id, note_id, markdown, timestamp_ms],
                note_row,
            )
            .optional()?
            .ok_or(MISSING_NOTE)?;
        transaction.commit()?;
        Ok(saved)
    }

    pub fn delete_lesson_note(
        &self,
        course_id: &str,
        lesson_id: &str,
        note_id: &str,
    ) -> Result<()> {
        let deleted = self.connect()?.execute(
            "DELETE FROM lesson_notes
             WHERE id = ?3 AND lesson_id IN (SELECT id FROM lessons WHERE course_id = ?1 AND id = ?2)",
            params![course_id, lesson_id, note_id],
        )?;
        if deleted == 0 {
            return Err(MISSING_NOTE.into());
        }
        Ok(())
    }
}

fn lesson_bounds(connection: &Connection, course_id: &str, lesson_id: &str) -> Result<(i64, i64)> {
    connection
        .query_row(
            "SELECT start_ms, end_ms FROM lessons WHERE course_id = ?1 AND id = ?2",
            params![course_id, lesson_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| MISSING_LESSON.into())
}

fn note_row(row: &Row<'_>) -> rusqlite::Result<LessonNote> {
    Ok(LessonNote {
        id: row.get(0)?,
        markdown: row.get(1)?,
        timestamp_seconds: row.get::<_, Option<i64>>(2)?.map(seconds),
        updated_at: row.get(3)?,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::library::{CourseDetail, CourseInput};

    fn new_course(library: &Library) -> CourseDetail {
        let input: CourseInput = serde_json::from_value(json!({
            "title": "Study fixture",
            "creator": "Fixture creator",
            "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
            "chapters": [
                {"title": "First", "startSeconds": 10, "endSeconds": 20},
                {"title": "Second", "startSeconds": 20, "endSeconds": 25}
            ]
        }))
        .unwrap();
        library.create_course(input, None).unwrap()
    }

    #[test]
    fn notes_reopen_in_stable_order_and_remain_scoped_to_their_lesson() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let course = new_course(&library);
        let course_id = &course.summary.id;
        let lesson_id = &course.lessons[0].id;
        let other_lesson = &course.lessons[1].id;
        let other_course = new_course(&library).summary.id;
        assert!(library
            .list_lesson_notes(course_id, lesson_id)
            .unwrap()
            .is_empty());
        let note = library.create_lesson_note(course_id, lesson_id).unwrap();
        let blank = library.create_lesson_note(course_id, lesson_id).unwrap();
        let markdown = "# Review\r\n- café\n\n<script>Stored as text</script>\n";
        let written = library
            .save_lesson_note(course_id, lesson_id, &note.id, markdown, Some(10.1236))
            .unwrap();
        assert_eq!(written.markdown, markdown);
        assert_eq!(written.timestamp_seconds, Some(10.124));
        assert!(library
            .create_lesson_note(&other_course, lesson_id)
            .is_err());
        assert!(library.list_lesson_notes(&other_course, lesson_id).is_err());
        assert!(library
            .save_lesson_note(course_id, other_lesson, &note.id, "wrong lesson", None)
            .is_err());
        assert!(library
            .delete_lesson_note(&other_course, lesson_id, &note.id)
            .is_err());
        assert!(library
            .delete_lesson_note(course_id, other_lesson, &note.id)
            .is_err());
        drop(library);

        let reopened = Library::initialize(path).unwrap();
        let reopened_notes = reopened.list_lesson_notes(course_id, lesson_id).unwrap();
        assert_eq!(
            reopened_notes.iter().collect::<Vec<_>>(),
            vec![&blank, &written]
        );
        assert_eq!(
            reopened
                .save_lesson_note(course_id, lesson_id, &note.id, markdown, None)
                .unwrap()
                .timestamp_seconds,
            None
        );
        reopened
            .delete_lesson_note(course_id, lesson_id, &blank.id)
            .unwrap();
        assert_eq!(
            reopened
                .list_lesson_notes(course_id, lesson_id)
                .unwrap()
                .len(),
            1
        );
        reopened.delete_course(course_id).unwrap();
        let count: i64 = reopened
            .connect()
            .unwrap()
            .query_row("SELECT count(*) FROM lesson_notes", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn rejects_invalid_markdown_and_timestamps_without_overwriting_a_saved_note() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite3")).unwrap();
        let course = new_course(&library);
        let course_id = &course.summary.id;
        let lesson_id = &course.lessons[0].id;
        let note = library.create_lesson_note(course_id, lesson_id).unwrap();
        let max_text = "é".repeat(MAX_MARKDOWN_BYTES / 2);
        let saved = library
            .save_lesson_note(course_id, lesson_id, &note.id, &max_text, Some(10.0))
            .unwrap();
        for invalid in [9.9999, 19.9999, 20.0, f64::NAN, f64::INFINITY] {
            assert!(library
                .save_lesson_note(course_id, lesson_id, &note.id, "changed", Some(invalid))
                .is_err());
        }
        for invalid in ["a\0b".to_owned(), format!("{max_text}a")] {
            assert!(library
                .save_lesson_note(course_id, lesson_id, &note.id, &invalid, None)
                .is_err());
        }
        assert_eq!(
            library.list_lesson_notes(course_id, lesson_id).unwrap(),
            vec![saved]
        );
    }

    #[test]
    fn migrates_version_three_without_changing_progress_or_generation_checkpoints() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let existing = Library { path: path.clone() };
        let connection = existing.connect().unwrap();
        for migration in [
            include_str!("../../migrations/001_local_library.sql"),
            include_str!("../../migrations/002_generation_checkpoints.sql"),
            include_str!("../../migrations/003_generation_context.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 3).unwrap();
        drop(connection);
        let course = new_course(&existing);
        let course_id = &course.summary.id;
        let lesson_id = &course.lessons[0].id;
        existing
            .set_lesson_completed(course_id, lesson_id, true)
            .unwrap();
        let project = "https://abcdefghijklmnopqrst.supabase.co";
        let user = Uuid::new_v4().to_string();
        let key = Uuid::new_v4().to_string();
        // Seed the pre-quiz schema with the columns the v3 app used.
        existing.connect().unwrap().execute(
            &format!("INSERT INTO generation_checkpoints (lesson_id, project, user_id, idempotency_key, include_context, updated_at)
                      VALUES (?1, ?2, ?3, ?4, 1, {NOW})"),
            params![lesson_id, project, user, key],
        ).unwrap();

        let migrated = Library::initialize(path).unwrap();
        assert!(migrated.get_course(course_id).unwrap().lessons[0].completed);
        assert_eq!(
            migrated
                .load_generation_checkpoint(course_id, lesson_id, project, &user)
                .unwrap(),
            Some(crate::library::GenerationCheckpoint {
                idempotency_key: key,
                job_id: None,
                include_context: true,
                include_quiz: false,
                video_evidence: false,
            })
        );
        assert!(migrated
            .create_lesson_note(course_id, lesson_id)
            .unwrap()
            .markdown
            .is_empty());
    }
}
