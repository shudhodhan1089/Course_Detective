use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    generation::{build_input, evidence_text},
    Library, Result, NOW,
};

const INVALID_QUIZ: &str = "The saved quiz could not be verified.";
const STALE_QUIZ: &str = "This quiz changed. Refresh the quiz before submitting.";
const INVALID_ATTEMPT: &str = "This quiz attempt could not be verified.";
const INVALID_CHOICES: &str = "Choose one answer for every question.";
pub(super) const LATEST_QUIZ_JOIN: &str = "LEFT JOIN generation_checkpoints c ON c.rowid = (
    SELECT g.rowid FROM generation_checkpoints g
    WHERE g.lesson_id = l.id AND g.status = 'ready' AND g.include_quiz = 1
      AND json_type(g.result, '$.quiz') = 'array'
      AND json_array_length(g.result, '$.quiz') > 0
    ORDER BY g.updated_at DESC, g.rowid DESC LIMIT 1
)";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct QuizQuestion {
    prompt: String,
    options: Vec<String>,
    correct_index: u8,
    explanation: String,
    evidence_ids: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonQuiz {
    quiz_id: String,
    questions: Vec<QuizPrompt>,
    last_grade: Option<QuizGrade>,
}

#[derive(Serialize)]
pub(super) struct QuizPrompt {
    prompt: String,
    options: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizGrade {
    pub(super) correct: usize,
    pub(super) total: usize,
    items: Vec<GradedQuestion>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct GradedQuestion {
    selected_index: u8,
    correct_index: u8,
    explanation: String,
    evidence_ids: Vec<String>,
}

pub(super) struct SavedQuiz {
    pub(super) id: String,
    pub(super) questions: Vec<QuizQuestion>,
}

pub(super) fn prompts(questions: Vec<QuizQuestion>) -> Vec<QuizPrompt> {
    questions
        .into_iter()
        .map(|question| QuizPrompt {
            prompt: question.prompt,
            options: question.options,
        })
        .collect()
}

impl Library {
    pub fn lesson_quiz(&self, course_id: &str, lesson_id: &str) -> Result<Option<LessonQuiz>> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let Some(quiz) = saved_quiz(&transaction, course_id, lesson_id)? else {
            return Ok(None);
        };
        let last_choices: Option<String> = transaction
            .query_row(
                "SELECT choices FROM quiz_attempts WHERE lesson_id = ?1 AND quiz_id = ?2
                 ORDER BY submitted_at DESC, rowid DESC LIMIT 1",
                params![lesson_id, quiz.id],
                |row| row.get(0),
            )
            .optional()?;
        let last_grade = last_choices
            .map(|choices| {
                let choices: Vec<u8> =
                    serde_json::from_str(&choices).map_err(|_| INVALID_ATTEMPT)?;
                grade(&quiz.questions, &choices)
            })
            .transpose()?;
        Ok(Some(LessonQuiz {
            quiz_id: quiz.id,
            questions: prompts(quiz.questions),
            last_grade,
        }))
    }

    pub fn grade_lesson_quiz(
        &self,
        course_id: &str,
        lesson_id: &str,
        quiz_id: &str,
        attempt_id: &str,
        choices: &[u8],
    ) -> Result<QuizGrade> {
        let attempt_id = Uuid::parse_str(attempt_id)
            .map_err(|_| INVALID_ATTEMPT)?
            .to_string();
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let quiz = saved_quiz(&transaction, course_id, lesson_id)?
            .filter(|quiz| quiz.id == quiz_id)
            .ok_or(STALE_QUIZ)?;
        let grade = grade(&quiz.questions, choices)?;
        let choices = serde_json::to_string(choices).map_err(|_| INVALID_CHOICES)?;
        let inserted = transaction.execute(
            &format!(
                "INSERT INTO quiz_attempts (id, lesson_id, quiz_id, choices, correct, total, submitted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, {NOW})
                 ON CONFLICT (id) DO NOTHING"
            ),
            params![attempt_id, lesson_id, quiz_id, choices, grade.correct, grade.total],
        )?;
        if inserted == 0 {
            let identical: bool = transaction.query_row(
                "SELECT EXISTS (SELECT 1 FROM quiz_attempts
                 WHERE id = ?1 AND lesson_id = ?2 AND quiz_id = ?3 AND choices = ?4)",
                params![attempt_id, lesson_id, quiz_id, choices],
                |row| row.get(0),
            )?;
            if !identical {
                return Err(INVALID_ATTEMPT.into());
            }
        }
        transaction.commit()?;
        Ok(grade)
    }
}

pub(super) fn saved_quiz(
    connection: &Connection,
    course_id: &str,
    lesson_id: &str,
) -> Result<Option<SavedQuiz>> {
    let snapshot: (Option<String>, Option<String>, bool) = connection
        .query_row(
            &format!(
                "SELECT c.idempotency_key, json_extract(c.result, '$.quiz'), coalesce(c.video_evidence, 0)
                 FROM lessons l {LATEST_QUIZ_JOIN}
                 WHERE l.course_id = ?1 AND l.id = ?2"
            ),
            params![course_id, lesson_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or("That chapter is no longer in this course.")?;
    let (Some(id), Some(payload), video) = snapshot else {
        return Ok(None);
    };
    let questions: Vec<QuizQuestion> = serde_json::from_str(&payload).map_err(|_| INVALID_QUIZ)?;
    if questions.iter().all(|question| {
        question
            .evidence_ids
            .iter()
            .all(|id| id.starts_with("chunk:"))
    }) {
        let mut evidence = HashSet::new();
        for id in questions.iter().flat_map(|question| &question.evidence_ids) {
            if super::generation::chunk_citation(connection, lesson_id, id)?.is_some() {
                evidence.insert(id.as_str());
            }
        }
        if !validate_quiz(&questions, &evidence) {
            return Err(INVALID_QUIZ.into());
        }
        return Ok(Some(SavedQuiz { id, questions }));
    }
    let input = if video {
        super::video_study::video_generation_input(connection, course_id, lesson_id)?
    } else {
        build_input(connection, course_id, lesson_id, false)?
    };
    let evidence = input["cues"]
        .as_array()
        .ok_or(INVALID_QUIZ)?
        .iter()
        .filter_map(|cue| cue["id"].as_str())
        .collect();
    if !validate_quiz(&questions, &evidence) {
        return Err(INVALID_QUIZ.into());
    }
    Ok(Some(SavedQuiz { id, questions }))
}

pub(super) fn validate_quiz(questions: &[QuizQuestion], evidence: &HashSet<&str>) -> bool {
    if questions.is_empty() {
        return true;
    }
    if !(3..=5).contains(&questions.len()) {
        return false;
    }
    let mut prompts = HashSet::new();
    questions.iter().all(|question| {
        let mut options = HashSet::new();
        let mut citations = HashSet::new();
        evidence_text(&question.prompt, 320)
            .is_some_and(|prompt| prompts.insert(prompt.to_lowercase()))
            && question.options.len() == 4
            && question.options.iter().all(|option| {
                evidence_text(option, 240).is_some_and(|text| options.insert(text.to_lowercase()))
            })
            && question.correct_index < 4
            && evidence_text(&question.explanation, 960).is_some()
            && (1..=3).contains(&question.evidence_ids.len())
            && question
                .evidence_ids
                .iter()
                .all(|id| evidence.contains(id.as_str()) && citations.insert(id.as_str()))
    })
}

pub(super) fn grade(questions: &[QuizQuestion], choices: &[u8]) -> Result<QuizGrade> {
    if questions.len() != choices.len() || choices.iter().any(|choice| *choice >= 4) {
        return Err(INVALID_CHOICES.into());
    }
    let items: Vec<_> = questions
        .iter()
        .zip(choices)
        .map(|(question, selected)| GradedQuestion {
            selected_index: *selected,
            correct_index: question.correct_index,
            explanation: question.explanation.clone(),
            evidence_ids: question.evidence_ids.clone(),
        })
        .collect();
    let correct = items
        .iter()
        .filter(|item| item.selected_index == item.correct_index)
        .count();
    Ok(QuizGrade {
        correct,
        total: questions.len(),
        items,
    })
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, Write};

    use serde_json::{json, Value};

    use super::*;
    use crate::library::{CaptionFile, CourseInput};
    use crate::transcript::Format;

    const PROJECT: &str = "https://abcdefghijklmnopqrst.supabase.co";
    const USER: &str = "00000000-0000-4000-8000-000000000001";
    const OTHER_USER: &str = "00000000-0000-4000-8000-000000000002";

    fn imported_course(library: &Library) -> (String, String, String) {
        let input: CourseInput = serde_json::from_value(json!({
            "title": "Fictional garden", "creator": "Fixture maker",
            "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
            "chapters": [
                {"title": "First chapter", "startSeconds": 0, "endSeconds": 10},
                {"title": "Second chapter", "startSeconds": 10, "endSeconds": 20}
            ]
        }))
        .unwrap();
        let mut file = tempfile::tempfile().unwrap();
        writeln!(
            file,
            "1\n00:00:02,000 --> 00:00:08,000\nLeaf, stem, and root.\n\n2\n00:00:12,000 --> 00:00:18,000\nSeed and fruit.\n"
        )
        .unwrap();
        file.rewind().unwrap();
        let course = library
            .create_course(
                input,
                Some(CaptionFile {
                    file,
                    format: Format::Srt,
                }),
            )
            .unwrap();
        (
            course.summary.id,
            course.lessons[0].id.clone(),
            course.lessons[1].id.clone(),
        )
    }

    fn draft(evidence: &Value, prompt_label: &str) -> Value {
        let questions: Vec<_> = (0..3)
            .map(|index| {
                json!({
                    "prompt": format!("{prompt_label} question {index}"),
                    "options": ["Leaf", "Stem", "Root", "Flower"],
                    "correctIndex": index,
                    "explanation": "The chapter names this part of a plant.",
                    "evidenceIds": [evidence],
                })
            })
            .collect();
        json!({
            "title": "Fictional garden", "summary": "A plant has different parts.",
            "objectives": ["Identify three parts"],
            "sections": [{"heading": "Parts", "body": "The main parts.", "evidenceIds": [evidence]}],
            "quiz": questions,
        })
    }

    fn store_quiz(
        library: &Library,
        course: &str,
        lesson: &str,
        user: &str,
        label: &str,
    ) -> String {
        let checkpoint = library
            .prepare_generation_checkpoint_with_features(course, lesson, PROJECT, user, false, true)
            .unwrap();
        let input = library.generation_input(course, lesson).unwrap();
        library
            .save_generation_checkpoint(
                course,
                lesson,
                PROJECT,
                user,
                &checkpoint.idempotency_key,
                &json!({
                    "id": Uuid::new_v4().to_string(), "status": "ready",
                    "attempts": 1, "retryAt": null,
                    "result": draft(&input["cues"][0]["id"], label)
                }),
            )
            .unwrap();
        checkpoint.idempotency_key
    }

    #[test]
    fn scores_and_reopens_the_quiz_without_revealing_answers_before_submission() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let (course, first, second) = imported_course(&library);
        assert!(library.lesson_quiz(&course, &first).unwrap().is_none());
        let quiz = store_quiz(&library, &course, &first, USER, "Parts");
        let before = serde_json::to_value(library.lesson_quiz(&course, &first).unwrap()).unwrap();
        assert_eq!(before["quizId"], quiz);
        assert_eq!(before["questions"][0]["prompt"], "Parts question 0");
        assert!(before["questions"][0].get("correctIndex").is_none());
        assert!(before["questions"][0].get("explanation").is_none());
        assert!(before["lastGrade"].is_null());

        let attempt = Uuid::new_v4().to_string();
        assert!(library
            .grade_lesson_quiz(&course, &first, &quiz, &attempt, &[0, 1])
            .is_err());
        assert!(library
            .grade_lesson_quiz(&course, &first, &quiz, &attempt, &[0, 1, 4])
            .is_err());
        assert!(library
            .grade_lesson_quiz(&course, &second, &quiz, &attempt, &[0, 3, 2])
            .is_err());
        assert!(library.lesson_quiz("other course", &first).is_err());

        let grade = library
            .grade_lesson_quiz(&course, &first, &quiz, &attempt, &[0, 3, 2])
            .unwrap();
        assert_eq!((grade.correct, grade.total), (2, 3));
        assert_eq!(
            (grade.items[1].selected_index, grade.items[1].correct_index),
            (3, 1)
        );
        let source = library.generation_input(&course, &first).unwrap();
        assert_eq!(grade.items[1].evidence_ids[0], source["cues"][0]["id"]);
        assert_eq!(
            library
                .grade_lesson_quiz(&course, &first, &quiz, &attempt, &[0, 3, 2])
                .unwrap(),
            grade
        );
        assert!(library
            .grade_lesson_quiz(&course, &first, &quiz, &attempt, &[0, 1, 2])
            .is_err());
        drop(library);

        let library = Library::initialize(path).unwrap();
        let reopened = library.lesson_quiz(&course, &first).unwrap().unwrap();
        assert_eq!(reopened.quiz_id, quiz);
        assert_eq!(reopened.last_grade, Some(grade));
        let count: u32 = library
            .connect()
            .unwrap()
            .query_row("SELECT count(*) FROM quiz_attempts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);

        let newer = store_quiz(&library, &course, &first, OTHER_USER, "Newest");
        let selected = library.lesson_quiz(&course, &first).unwrap().unwrap();
        assert_eq!(selected.quiz_id, newer);
        assert!(selected.last_grade.is_none());
        assert!(library
            .grade_lesson_quiz(&course, &first, &quiz, &attempt, &[0, 3, 2])
            .is_err());
        assert!(library
            .grade_lesson_quiz(&course, &first, &newer, &attempt, &[0, 3, 2])
            .is_err());
        library.delete_course(&course).unwrap();
        let count: u32 = library
            .connect()
            .unwrap()
            .query_row("SELECT count(*) FROM quiz_attempts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn placement_uses_current_quiz_and_keeps_mastery_separate_from_progress() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let (course, first, second) = imported_course(&library);
        let quiz = store_quiz(&library, &course, &first, USER, "Parts");

        let chapters = serde_json::to_value(library.course_placement(&course).unwrap()).unwrap();
        assert_eq!(chapters[0]["available"], true);
        assert!(chapters[0]["result"].is_null());
        assert_eq!(chapters[1]["available"], false);
        assert!(library.placement_quiz(&course, &second).unwrap().is_none());

        let preview =
            serde_json::to_value(library.placement_quiz(&course, &first).unwrap()).unwrap();
        assert_eq!(preview["quizId"], quiz);
        assert_eq!(preview["questions"][0]["prompt"], "Parts question 0");
        assert!(preview["questions"][0].get("correctIndex").is_none());
        assert!(preview["questions"][0].get("explanation").is_none());
        assert!(library
            .grade_placement_quiz(&course, &first, &quiz, &[0, 1, 4])
            .is_err());
        assert!(library
            .grade_placement_quiz("other course", &first, &quiz, &[0, 1, 2])
            .is_err());
        let review = serde_json::to_value(
            library
                .grade_placement_quiz(&course, &first, &quiz, &[0, 1, 3])
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            review,
            json!({ "correct": 2, "total": 3, "mastered": false })
        );
        let result = serde_json::to_value(
            library
                .grade_placement_quiz(&course, &first, &quiz, &[0, 1, 2])
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            result,
            json!({ "correct": 3, "total": 3, "mastered": true })
        );
        assert_eq!(
            library
                .get_course(&course)
                .unwrap()
                .summary
                .completed_lessons,
            0
        );
        assert!(library
            .lesson_quiz(&course, &first)
            .unwrap()
            .unwrap()
            .last_grade
            .is_none());

        let library = Library::initialize(path).unwrap();
        let chapters = serde_json::to_value(library.course_placement(&course).unwrap()).unwrap();
        assert_eq!(chapters[0]["result"], result);
        store_quiz(&library, &course, &first, OTHER_USER, "New question set");
        let chapters = serde_json::to_value(library.course_placement(&course).unwrap()).unwrap();
        assert!(chapters[0]["result"].is_null());
        assert!(library
            .grade_placement_quiz(&course, &first, &quiz, &[0, 1, 2])
            .is_err());

        library.delete_course(&course).unwrap();
        let count: u32 = library
            .connect()
            .unwrap()
            .query_row("SELECT count(*) FROM placement_results", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn upgrades_version_five_without_changing_notes_flashcards_or_pending_requests() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let library = Library { path: path.clone() };
        let connection = library.connect().unwrap();
        for migration in [
            include_str!("../../migrations/001_local_library.sql"),
            include_str!("../../migrations/002_generation_checkpoints.sql"),
            include_str!("../../migrations/003_generation_context.sql"),
            include_str!("../../migrations/004_lesson_notes.sql"),
            include_str!("../../migrations/005_flashcards.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 5).unwrap();
        let (course, first, _) = imported_course(&library);
        let note = library.create_lesson_note(&course, &first).unwrap();
        let card = library
            .create_flashcard(&course, &first, "Question", "Answer")
            .unwrap();
        let pending_key = Uuid::new_v4().to_string();
        connection.execute(
            &format!("INSERT INTO generation_checkpoints (lesson_id, project, user_id, idempotency_key, updated_at, include_context)
                 VALUES (?1, ?2, ?3, ?4, {NOW}, 1)"),
            params![first, PROJECT, USER, pending_key],
        ).unwrap();
        drop(connection);
        drop(library);

        let upgraded = Library::initialize(path).unwrap();
        assert_eq!(
            upgraded.list_lesson_notes(&course, &first).unwrap(),
            vec![note]
        );
        assert_eq!(
            upgraded.list_lesson_flashcards(&course, &first).unwrap(),
            vec![card]
        );
        let checkpoint = upgraded
            .load_generation_checkpoint(&course, &first, PROJECT, USER)
            .unwrap()
            .unwrap();
        assert_eq!(checkpoint.idempotency_key, pending_key);
        assert!(checkpoint.include_context);
        assert!(!checkpoint.include_quiz);
        assert!(upgraded.lesson_quiz(&course, &first).unwrap().is_none());
    }
}
