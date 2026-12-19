use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Library, Result};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const RETRY_MS: i64 = 10 * 60 * 1000;
const INTERVALS: [u32; 6] = [1, 3, 7, 14, 30, 60];
const MISSING_LESSON: &str = "That chapter is no longer in this course.";
const MISSING_CARD: &str = "That flashcard is no longer in this chapter.";
const STALE_CARD: &str = "This flashcard changed. Refresh the chapter's flashcards and try again.";
const NOT_DUE: &str = "This flashcard is not due for review yet.";

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Flashcard {
    id: String,
    front: String,
    back: String,
    due_at_ms: i64,
    interval_days: u32,
    revision: u32,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlashcardRating {
    Again,
    Remembered,
}

impl FlashcardRating {
    fn as_str(self) -> &'static str {
        match self {
            Self::Again => "again",
            Self::Remembered => "remembered",
        }
    }
}

impl Library {
    pub fn list_lesson_flashcards(
        &self,
        course_id: &str,
        lesson_id: &str,
    ) -> Result<Vec<Flashcard>> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let belongs = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM lessons WHERE course_id = ?1 AND id = ?2)",
            params![course_id, lesson_id],
            |row| row.get::<_, bool>(0),
        )?;
        if !belongs {
            return Err(MISSING_LESSON.into());
        }

        let mut statement = transaction.prepare(
            "SELECT id, front, back, due_at_ms, interval_days, revision
             FROM flashcards WHERE lesson_id = ?1 ORDER BY due_at_ms, rowid",
        )?;
        let cards = statement
            .query_map([lesson_id], card_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(cards)
    }

    pub fn create_flashcard(
        &self,
        course_id: &str,
        lesson_id: &str,
        front: &str,
        back: &str,
    ) -> Result<Flashcard> {
        let (front, back) = card_text(front, back)?;
        let due = now_ms()?;
        self.connect()?
            .query_row(
                "INSERT INTO flashcards (id, lesson_id, front, back, due_at_ms)
                 SELECT ?3, id, ?4, ?5, ?6 FROM lessons WHERE course_id = ?1 AND id = ?2
                 RETURNING id, front, back, due_at_ms, interval_days, revision",
                params![
                    course_id,
                    lesson_id,
                    Uuid::new_v4().to_string(),
                    front,
                    back,
                    due
                ],
                card_row,
            )
            .optional()?
            .ok_or_else(|| MISSING_LESSON.into())
    }

    pub fn update_flashcard(
        &self,
        course_id: &str,
        lesson_id: &str,
        card_id: &str,
        expected_revision: u32,
        front: &str,
        back: &str,
    ) -> Result<Flashcard> {
        let (front, back) = card_text(front, back)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let card = scoped_card(&transaction, course_id, lesson_id, card_id)?;
        let revision = next_revision(&card, expected_revision)?;
        if card.front == front && card.back == back {
            return Ok(card);
        }
        let due = now_ms()?;
        let updated = transaction.query_row(
            "UPDATE flashcards SET front = ?2, back = ?3, due_at_ms = ?4,
                interval_days = 0, revision = ?5 WHERE id = ?1
             RETURNING id, front, back, due_at_ms, interval_days, revision",
            params![card_id, front, back, due, revision],
            card_row,
        )?;
        transaction.commit()?;
        Ok(updated)
    }

    pub fn review_flashcard(
        &self,
        course_id: &str,
        lesson_id: &str,
        card_id: &str,
        expected_revision: u32,
        rating: FlashcardRating,
    ) -> Result<Flashcard> {
        self.review_flashcard_at(
            course_id,
            lesson_id,
            card_id,
            expected_revision,
            rating,
            now_ms()?,
        )
    }

    fn review_flashcard_at(
        &self,
        course_id: &str,
        lesson_id: &str,
        card_id: &str,
        expected_revision: u32,
        rating: FlashcardRating,
        reviewed_at_ms: i64,
    ) -> Result<Flashcard> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let card = scoped_card(&transaction, course_id, lesson_id, card_id)?;
        let revision = next_revision(&card, expected_revision)?;
        if card.due_at_ms > reviewed_at_ms {
            return Err(NOT_DUE.into());
        }
        let (interval_days, delay_ms) = match rating {
            FlashcardRating::Again => (0, RETRY_MS),
            FlashcardRating::Remembered => {
                let days = INTERVALS
                    .into_iter()
                    .find(|&days| days > card.interval_days)
                    .unwrap_or(INTERVALS[INTERVALS.len() - 1]);
                (days, i64::from(days) * DAY_MS)
            }
        };
        let due = reviewed_at_ms
            .checked_add(delay_ms)
            .ok_or("The next review time could not be calculated.")?;
        let updated = transaction.query_row(
            "UPDATE flashcards SET due_at_ms = ?2, interval_days = ?3, revision = ?4 WHERE id = ?1
             RETURNING id, front, back, due_at_ms, interval_days, revision",
            params![card_id, due, interval_days, revision],
            card_row,
        )?;
        transaction.execute(
            "INSERT INTO flashcard_reviews (card_id, revision, reviewed_at_ms, rating)
             VALUES (?1, ?2, ?3, ?4)",
            params![card_id, revision, reviewed_at_ms, rating.as_str()],
        )?;
        transaction.commit()?;
        Ok(updated)
    }

    pub fn delete_flashcard(&self, course_id: &str, lesson_id: &str, card_id: &str) -> Result<()> {
        let deleted = self.connect()?.execute(
            "DELETE FROM flashcards WHERE id = ?3 AND lesson_id IN (
                SELECT id FROM lessons WHERE course_id = ?1 AND id = ?2
             )",
            params![course_id, lesson_id, card_id],
        )?;
        if deleted == 0 {
            return Err(MISSING_CARD.into());
        }
        Ok(())
    }
}

fn card_text<'a>(front: &'a str, back: &'a str) -> Result<(&'a str, &'a str)> {
    let front = front.trim();
    let back = back.trim();
    if front.is_empty() || back.is_empty() {
        return Err("Enter a prompt and an answer for the flashcard.".into());
    }
    if front.len() > 500 || back.len() > 2000 {
        return Err("Use up to 500 UTF-8 bytes for the prompt and 2,000 for the answer.".into());
    }
    if front
        .chars()
        .chain(back.chars())
        .any(|character| character.is_control() && !matches!(character, '\t' | '\n' | '\r'))
    {
        return Err("Remove unsupported control characters from the flashcard.".into());
    }
    Ok((front, back))
}

fn next_revision(card: &Flashcard, expected: u32) -> Result<u32> {
    if card.revision != expected {
        return Err(STALE_CARD.into());
    }
    expected.checked_add(1).ok_or_else(|| STALE_CARD.into())
}

fn now_ms() -> Result<i64> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "The device clock could not be read.")?;
    i64::try_from(now.as_millis()).map_err(|_| "The device clock is out of range.".into())
}

fn scoped_card(
    connection: &Connection,
    course_id: &str,
    lesson_id: &str,
    card_id: &str,
) -> Result<Flashcard> {
    connection
        .query_row(
            "SELECT f.id, f.front, f.back, f.due_at_ms, f.interval_days, f.revision
             FROM flashcards f JOIN lessons l ON l.id = f.lesson_id
             WHERE l.course_id = ?1 AND l.id = ?2 AND f.id = ?3",
            params![course_id, lesson_id, card_id],
            card_row,
        )
        .optional()?
        .ok_or_else(|| MISSING_CARD.into())
}

fn card_row(row: &Row<'_>) -> rusqlite::Result<Flashcard> {
    Ok(Flashcard {
        id: row.get(0)?,
        front: row.get(1)?,
        back: row.get(2)?,
        due_at_ms: row.get(3)?,
        interval_days: row.get(4)?,
        revision: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::library::CourseDetail;

    fn test_course(library: &Library) -> CourseDetail {
        let input = serde_json::from_value(json!({
            "title": "Flashcard fixture",
            "creator": "Fixture creator",
            "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
            "chapters": [
                { "title": "First", "startSeconds": 0, "endSeconds": 10 },
                { "title": "Second", "startSeconds": 10, "endSeconds": 25 }
            ]
        }))
        .unwrap();
        library.create_course(input, None).unwrap()
    }

    #[test]
    fn reviews_schedule_real_events_once_and_reopen_offline() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("flashcards.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let course = test_course(&library);
        let course_id = &course.summary.id;
        let lesson_id = &course.lessons[0].id;
        let mut card = library
            .create_flashcard(course_id, lesson_id, "  Primer? ", " Answer ")
            .unwrap();
        let id = card.id.clone();
        assert_eq!((&card.front[..], &card.back[..]), ("Primer?", "Answer"));
        let first_review_time = card.due_at_ms;

        for interval_days in [1, 3, 7, 14, 30, 60, 60] {
            let old = card;
            card = library
                .review_flashcard_at(
                    course_id,
                    lesson_id,
                    &id,
                    old.revision,
                    FlashcardRating::Remembered,
                    old.due_at_ms,
                )
                .unwrap();
            assert_eq!(card.interval_days, interval_days);
            assert_eq!(
                card.due_at_ms,
                old.due_at_ms + i64::from(interval_days) * DAY_MS
            );
            assert_eq!(card.revision, old.revision + 1);
            let duplicate = library.review_flashcard_at(
                course_id,
                lesson_id,
                &id,
                old.revision,
                FlashcardRating::Remembered,
                card.due_at_ms,
            );
            assert_eq!(duplicate.unwrap_err().to_string(), STALE_CARD);
        }

        let early = library.review_flashcard_at(
            course_id,
            lesson_id,
            &id,
            card.revision,
            FlashcardRating::Again,
            card.due_at_ms - 1,
        );
        assert_eq!(early.unwrap_err().to_string(), NOT_DUE);
        let due = card.due_at_ms;
        let lapsed = library
            .review_flashcard_at(
                course_id,
                lesson_id,
                &id,
                card.revision,
                FlashcardRating::Again,
                due,
            )
            .unwrap();
        assert_eq!(lapsed.due_at_ms, due + RETRY_MS);
        assert_eq!(lapsed.interval_days, 0);
        drop(library);

        let reopened = Library::initialize(path).unwrap();
        let count = reopened.connect().unwrap().query_row(
            "SELECT count(*) FROM flashcard_reviews WHERE card_id = ?1 AND reviewed_at_ms >= ?2",
            params![id, first_review_time],
            |row| row.get::<_, i64>(0),
        ).unwrap();
        assert_eq!(count, 8);
        assert_eq!(
            reopened
                .list_lesson_flashcards(course_id, lesson_id)
                .unwrap(),
            [lapsed]
        );
        reopened.delete_course(course_id).unwrap();
        let remaining = reopened.connect().unwrap().query_row(
            "SELECT (SELECT count(*) FROM flashcards) + (SELECT count(*) FROM flashcard_reviews)",
            [],
            |row| row.get::<_, i64>(0),
        ).unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn edits_validate_and_keep_revision_and_scope_consistent() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::initialize(directory.path().join("flashcards.sqlite3")).unwrap();
        let course = test_course(&library);
        let another_course = test_course(&library);
        let course_id = &course.summary.id;
        let lesson = &course.lessons[0].id;
        let other_lesson = &course.lessons[1].id;
        let card = library
            .create_flashcard(course_id, lesson, "Q", "A")
            .unwrap();
        let reviewed = library
            .review_flashcard_at(
                course_id,
                lesson,
                &card.id,
                0,
                FlashcardRating::Remembered,
                card.due_at_ms,
            )
            .unwrap();
        assert_eq!(
            library
                .update_flashcard(course_id, lesson, &card.id, reviewed.revision, "Q", " A ")
                .unwrap(),
            reviewed
        );
        let updated = library
            .update_flashcard(
                course_id,
                lesson,
                &card.id,
                reviewed.revision,
                "Q",
                "Corrected",
            )
            .unwrap();
        assert_eq!(updated.interval_days, 0);
        assert!(updated.due_at_ms < reviewed.due_at_ms);
        assert_eq!(updated.revision, reviewed.revision + 1);

        assert!(library
            .update_flashcard(course_id, lesson, &card.id, 0, "Stale", "Update")
            .is_err());
        assert!(library
            .update_flashcard(
                course_id,
                other_lesson,
                &card.id,
                updated.revision,
                "Cross",
                "Chapter"
            )
            .is_err());
        assert!(library
            .create_flashcard(&another_course.summary.id, lesson, "Cross", "Course")
            .is_err());
        assert!(library
            .list_lesson_flashcards(&another_course.summary.id, lesson)
            .is_err());
        assert!(library
            .delete_flashcard(&another_course.summary.id, lesson, &card.id)
            .is_err());
        assert!(library
            .create_flashcard(course_id, lesson, &"é".repeat(251), "Too wide")
            .is_err());
        assert!(library
            .create_flashcard(course_id, lesson, "Valid", &"é".repeat(1_001))
            .is_err());
        assert!(library
            .create_flashcard(course_id, lesson, "Valid", "bad\0text")
            .is_err());
        assert!(library
            .create_flashcard(course_id, lesson, "", "Empty prompt")
            .is_err());
        assert_eq!(
            library.list_lesson_flashcards(course_id, lesson).unwrap(),
            [updated]
        );
        library
            .delete_flashcard(course_id, lesson, &card.id)
            .unwrap();
        assert!(library
            .list_lesson_flashcards(course_id, lesson)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn upgrades_version_four_and_preserves_notes_and_progress() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let existing = Library { path: path.clone() };
        let connection = existing.connect().unwrap();
        for migration in [
            include_str!("../../migrations/001_local_library.sql"),
            include_str!("../../migrations/002_generation_checkpoints.sql"),
            include_str!("../../migrations/003_generation_context.sql"),
            include_str!("../../migrations/004_lesson_notes.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 4).unwrap();
        drop(connection);
        let course = test_course(&existing);
        let id = &course.summary.id;
        let lesson = &course.lessons[0].id;
        existing.set_lesson_completed(id, lesson, true).unwrap();
        let notes = existing.create_lesson_note(id, lesson).unwrap();

        let migrated = Library::initialize(path).unwrap();
        assert!(migrated.get_course(id).unwrap().lessons[0].completed);
        assert_eq!(migrated.list_lesson_notes(id, lesson).unwrap(), [notes]);
        assert!(migrated
            .list_lesson_flashcards(id, lesson)
            .unwrap()
            .is_empty());
        assert!(migrated
            .create_flashcard(id, lesson, "Ready now?", "Yes.")
            .is_ok());
    }
}
