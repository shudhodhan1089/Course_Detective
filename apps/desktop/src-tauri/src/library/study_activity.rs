use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

use super::{Library, Result};

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyActivity {
    chapters: u32,
    chapters_completed: u32,
    quiz_attempts: u32,
    quiz_answers: u32,
    quiz_correct: u32,
    flashcard_reviews: u32,
    flashcards_due: u32,
    active_study_ms: u64,
}

impl Library {
    pub fn record_study_time(
        &self,
        course_id: &str,
        session_id: &str,
        elapsed_ms: u64,
    ) -> Result<()> {
        let session_id = Uuid::parse_str(session_id)
            .map_err(|_| "Invalid study session.")?
            .hyphenated()
            .to_string();
        if elapsed_ms == 0 || elapsed_ms > super::MAX_TIMESTAMP_MS as u64 {
            return Err("Invalid study time.".into());
        }
        let connection = self.connect()?;
        let count = connection.execute(
            "INSERT INTO study_sessions (id, course_id, elapsed_ms)
             SELECT ?1, id, ?3 FROM courses WHERE id = ?2
             ON CONFLICT (id) DO UPDATE SET elapsed_ms = max(study_sessions.elapsed_ms, excluded.elapsed_ms)
             WHERE study_sessions.course_id = excluded.course_id",
            params![session_id, course_id, elapsed_ms],
        )?;
        if count == 0 {
            return Err("This study session does not belong to the selected course.".into());
        }
        Ok(())
    }

    pub fn study_activity(&self, course_id: &str) -> Result<StudyActivity> {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "The device clock is unavailable.")?;
        let now_ms =
            i64::try_from(elapsed.as_millis()).map_err(|_| "The device clock is out of range.")?;
        self.study_activity_at(course_id, now_ms)
    }

    fn study_activity_at(&self, course_id: &str, now_ms: i64) -> Result<StudyActivity> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let activity = transaction
            .query_row(
                "WITH course_lessons AS (
                    SELECT id FROM lessons WHERE course_id = ?1
                 ), course_cards AS (
                    SELECT id, due_at_ms FROM flashcards WHERE lesson_id IN (SELECT id FROM course_lessons)
                 ), quiz_totals AS (
                    SELECT count(*) AS attempts, coalesce(sum(total), 0) AS answers,
                           coalesce(sum(correct), 0) AS correct
                    FROM quiz_attempts WHERE lesson_id IN (SELECT id FROM course_lessons)
                 )
                 SELECT
                    (SELECT count(*) FROM course_lessons),
                    (SELECT count(*) FROM progress
                     WHERE completed = 1 AND lesson_id IN (SELECT id FROM course_lessons)),
                    attempts, answers, correct,
                    (SELECT count(*) FROM flashcard_reviews WHERE card_id IN (SELECT id FROM course_cards)),
                    (SELECT count(*) FROM course_cards WHERE due_at_ms <= ?2),
                    (SELECT coalesce(sum(elapsed_ms), 0) FROM study_sessions WHERE course_id = ?1)
                 FROM courses CROSS JOIN quiz_totals WHERE courses.id = ?1",
                params![course_id, now_ms],
                |row| {
                    Ok(StudyActivity {
                        chapters: row.get(0)?,
                        chapters_completed: row.get(1)?,
                        quiz_attempts: row.get(2)?,
                        quiz_answers: row.get(3)?,
                        quiz_correct: row.get(4)?,
                        flashcard_reviews: row.get(5)?,
                        flashcards_due: row.get(6)?,
                        active_study_ms: row.get(7)?,
                    })
                },
            )
            .optional()?
            .ok_or("That course is no longer in the local library.")?;
        transaction.commit()?;
        Ok(activity)
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use serde_json::json;
    use uuid::Uuid;

    use super::*;

    fn fixture_course(library: &Library, title: &str) -> super::super::CourseDetail {
        let input = serde_json::from_value(json!({
            "title": title,
            "creator": "Test creator",
            "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
            "chapters": [
                {"title": "First chapter", "startSeconds": 0, "endSeconds": 10},
                {"title": "Second chapter", "startSeconds": 10, "endSeconds": 20}
            ]
        }))
        .unwrap();
        library.create_course(input, None).unwrap()
    }

    fn seed_quiz_attempts(connection: &Connection, lesson_id: &str, scores: &[(u32, u32)]) {
        let key = Uuid::new_v4().to_string();
        connection
            .execute(
                "INSERT INTO generation_checkpoints (lesson_id, project, user_id, idempotency_key,
                     include_quiz, job_id, status, attempts, result, updated_at)
                 VALUES (?1, 'https://abcdefghijklmnopqrst.supabase.co', ?2, ?3, 1, ?4,
                     'ready', 1, '{}', '2026-12-14T00:00:00Z')",
                params![
                    lesson_id,
                    Uuid::new_v4().to_string(),
                    key,
                    Uuid::new_v4().to_string()
                ],
            )
            .unwrap();

        for (correct, total) in scores {
            let choices = json!(vec![0; *total as usize]).to_string();
            connection
                .execute(
                    "INSERT INTO quiz_attempts (id, lesson_id, quiz_id, choices, correct, total, submitted_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, '2026-12-14T00:00:00Z')",
                    params![Uuid::new_v4().to_string(), lesson_id, key, choices, correct, total],
                )
                .unwrap();
        }
    }

    fn seed_flashcard(connection: &Connection, lesson_id: &str, due_at_ms: i64, reviews: u32) {
        let card_id = Uuid::new_v4().to_string();
        connection
            .execute(
                "INSERT INTO flashcards (id, lesson_id, front, back, due_at_ms, revision)
                 VALUES (?1, ?2, 'Question', 'Answer', ?3, ?4)",
                params![card_id, lesson_id, due_at_ms, reviews],
            )
            .unwrap();
        for revision in 1..=reviews {
            connection
                .execute(
                    "INSERT INTO flashcard_reviews (card_id, revision, reviewed_at_ms, rating)
                     VALUES (?1, ?2, 50, 'remembered')",
                    params![card_id, revision],
                )
                .unwrap();
        }
    }

    #[test]
    fn aggregates_real_study_rows_without_cross_course_or_cross_metric_counts() {
        let temp = tempfile::tempdir().unwrap();
        let library = Library::initialize(temp.path().join("library.sqlite3")).unwrap();
        let course = fixture_course(&library, "Selected course");
        let other = fixture_course(&library, "Other course");
        let course_id = &course.summary.id;
        assert_eq!(
            library.study_activity_at(course_id, 100).unwrap(),
            StudyActivity {
                chapters: 2,
                ..StudyActivity::default()
            }
        );

        library
            .set_lesson_completed(course_id, &course.lessons[0].id, true)
            .unwrap();
        library
            .set_lesson_completed(course_id, &course.lessons[1].id, false)
            .unwrap();
        library
            .set_lesson_completed(&other.summary.id, &other.lessons[0].id, true)
            .unwrap();
        let connection = library.connect().unwrap();
        seed_quiz_attempts(&connection, &course.lessons[0].id, &[(2, 3), (1, 4)]);
        seed_quiz_attempts(&connection, &course.lessons[1].id, &[(5, 5)]);
        seed_quiz_attempts(&connection, &other.lessons[0].id, &[(5, 5)]);
        seed_flashcard(&connection, &course.lessons[0].id, 99, 2);
        seed_flashcard(&connection, &course.lessons[0].id, 100, 0);
        seed_flashcard(&connection, &course.lessons[1].id, 101, 1);
        seed_flashcard(&connection, &other.lessons[0].id, 100, 5);

        let activity = library.study_activity_at(course_id, 100).unwrap();
        assert_eq!(
            serde_json::to_value(activity).unwrap(),
            json!({
                "chapters": 2, "chaptersCompleted": 1, "quizAttempts": 3, "quizAnswers": 12,
                "quizCorrect": 8, "flashcardReviews": 3, "flashcardsDue": 2, "activeStudyMs": 0
            })
        );
        assert_eq!(
            library
                .study_activity_at(course_id, 101)
                .unwrap()
                .flashcards_due,
            3
        );
        assert!(library.study_activity_at("missing-course", 100).is_err());
    }

    #[test]
    fn elapsed_study_time_resists_retries_and_isolated_course_updates() {
        let temp = tempfile::tempdir().unwrap();
        let database = temp.path().join("library.sqlite3");
        let library = Library::initialize(database.clone()).unwrap();
        let course = fixture_course(&library, "Selected course");
        let other = fixture_course(&library, "Other course");
        let session = Uuid::new_v4().to_string();
        let second_session = Uuid::new_v4().to_string();
        for total in [2000, 3900, 3900, 1400] {
            library
                .record_study_time(&course.summary.id, &session, total)
                .unwrap();
        }
        assert!(library
            .record_study_time(&other.summary.id, &session, 5000)
            .is_err());
        library
            .record_study_time(&course.summary.id, &second_session, 1200)
            .unwrap();
        let library = Library::initialize(database).unwrap();
        assert_eq!(
            library
                .study_activity(&course.summary.id)
                .unwrap()
                .active_study_ms,
            5100
        );
        assert_eq!(
            library
                .study_activity(&other.summary.id)
                .unwrap()
                .active_study_ms,
            0
        );
    }
}
