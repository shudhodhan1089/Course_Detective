use rusqlite::{params, TransactionBehavior};
use serde::Serialize;

use super::{
    quizzes::{grade, prompts, saved_quiz, QuizPrompt, LATEST_QUIZ_JOIN},
    Library, Result, NOW,
};

const STALE_PLACEMENT: &str =
    "These questions changed. Reopen the placement test before submitting.";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacementChapter {
    lesson_id: String,
    title: String,
    available: bool,
    result: Option<PlacementResult>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacementQuiz {
    quiz_id: String,
    questions: Vec<QuizPrompt>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PlacementResult {
    correct: usize,
    total: usize,
    mastered: bool,
}

impl PlacementResult {
    fn new(correct: usize, total: usize) -> Self {
        Self {
            correct,
            total,
            mastered: correct == total,
        }
    }
}

impl Library {
    pub fn course_placement(&self, course_id: &str) -> Result<Vec<PlacementChapter>> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let exists: bool = transaction.query_row(
            "SELECT EXISTS (SELECT 1 FROM courses WHERE id = ?1)",
            [course_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err("That course is no longer in the local library.".into());
        }
        let mut query = transaction.prepare(&format!(
            "SELECT l.id, l.title, c.idempotency_key IS NOT NULL, p.correct, p.total
             FROM lessons l {LATEST_QUIZ_JOIN}
             LEFT JOIN placement_results p ON p.lesson_id = l.id AND p.quiz_id = c.idempotency_key
             WHERE l.course_id = ?1 ORDER BY l.position"
        ))?;
        let rows = query.query_map([course_id], |row| {
            let correct: Option<usize> = row.get(3)?;
            let total: Option<usize> = row.get(4)?;
            Ok(PlacementChapter {
                lesson_id: row.get(0)?,
                title: row.get(1)?,
                available: row.get(2)?,
                result: correct
                    .zip(total)
                    .map(|(correct, total)| PlacementResult::new(correct, total)),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn placement_quiz(
        &self,
        course_id: &str,
        lesson_id: &str,
    ) -> Result<Option<PlacementQuiz>> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        Ok(
            saved_quiz(&transaction, course_id, lesson_id)?.map(|quiz| PlacementQuiz {
                quiz_id: quiz.id,
                questions: prompts(quiz.questions),
            }),
        )
    }

    pub fn grade_placement_quiz(
        &self,
        course_id: &str,
        lesson_id: &str,
        quiz_id: &str,
        choices: &[u8],
    ) -> Result<PlacementResult> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let quiz = saved_quiz(&transaction, course_id, lesson_id)?
            .filter(|quiz| quiz.id == quiz_id)
            .ok_or(STALE_PLACEMENT)?;
        let grade = grade(&quiz.questions, choices)?;
        let result = PlacementResult::new(grade.correct, grade.total);
        transaction.execute(
            &format!(
                "INSERT INTO placement_results (lesson_id, quiz_id, correct, total, assessed_at)
                 VALUES (?1, ?2, ?3, ?4, {NOW})
                 ON CONFLICT (lesson_id, quiz_id) DO UPDATE SET
                    correct = excluded.correct, total = excluded.total, assessed_at = excluded.assessed_at"
            ),
            params![lesson_id, quiz.id, result.correct, result.total],
        )?;
        transaction.commit()?;
        Ok(result)
    }
}
