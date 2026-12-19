use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{generation::evidence_text, youtube_video_id, Library, Result};

const WINDOW_MS: i64 = 120_000;
const MAX_EVIDENCE: usize = 8;
const INVALID: &str = "The returned video evidence could not be verified against this chapter.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyWindow {
    video_id: String,
    start_ms: i64,
    end_ms: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Observation {
    start_ms: i64,
    end_ms: i64,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvidenceReply {
    evidence: Vec<Observation>,
}

impl Library {
    pub(crate) fn video_study_window(
        &self,
        course_id: &str,
        lesson_id: &str,
        start_ms: Option<i64>,
    ) -> Result<StudyWindow> {
        study_window(&self.connect()?, course_id, lesson_id, start_ms)
    }

    pub fn saved_video_study_window(
        &self,
        course_id: &str,
        lesson_id: &str,
    ) -> Result<Option<StudyWindow>> {
        Ok(self
            .connect()?
            .query_row(
                "SELECT e.video_id, e.start_ms, e.end_ms FROM video_study_evidence e
             JOIN lessons l ON l.id = e.lesson_id WHERE l.course_id = ?1 AND l.id = ?2",
                params![course_id, lesson_id],
                |row| {
                    Ok(StudyWindow {
                        video_id: row.get(0)?,
                        start_ms: row.get(1)?,
                        end_ms: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub(crate) fn save_video_study_evidence(
        &self,
        course_id: &str,
        lesson_id: &str,
        requested: &StudyWindow,
        body: &[u8],
    ) -> Result<()> {
        let mut reply: EvidenceReply = serde_json::from_slice(body).map_err(|_| INVALID)?;
        if reply.evidence.is_empty() {
            return Err("Gemini did not find enough study evidence in this window.".into());
        }
        if reply.evidence.len() > MAX_EVIDENCE {
            return Err(INVALID.into());
        }
        let mut seen = HashSet::new();
        for item in &mut reply.evidence {
            item.text = evidence_text(&item.text, 700).ok_or(INVALID)?.to_owned();
            if item.start_ms < requested.start_ms
                || item.end_ms > requested.end_ms
                || item.start_ms >= item.end_ms
                || !seen.insert((item.start_ms, item.end_ms, item.text.as_str()))
            {
                return Err(INVALID.into());
            }
        }
        reply.evidence.sort_by_key(|item| item.start_ms);
        let evidence = serde_json::to_string(&reply.evidence).map_err(|_| INVALID)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if study_window(&transaction, course_id, lesson_id, Some(requested.start_ms))? != *requested
        {
            return Err(INVALID.into());
        }
        // Keep IDs stable while a draft or saved quiz references this window.
        transaction.execute(
            "INSERT INTO video_study_evidence (lesson_id, video_id, start_ms, end_ms, evidence)
             VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (lesson_id) DO NOTHING",
            params![
                lesson_id,
                requested.video_id,
                requested.start_ms,
                requested.end_ms,
                evidence
            ],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn video_generation_input(&self, course_id: &str, lesson_id: &str) -> Result<Value> {
        video_generation_input(&self.connect()?, course_id, lesson_id)
    }

    pub(crate) fn preferred_generation_input(
        &self,
        course_id: &str,
        lesson_id: &str,
    ) -> Result<Value> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let imported: bool = transaction.query_row(
            "SELECT s.caption_format IS NOT NULL FROM source_videos s JOIN lessons l ON l.course_id = s.course_id
             WHERE l.course_id = ?1 AND l.id = ?2",
            params![course_id, lesson_id], |row| row.get(0),
        ).optional()?.ok_or("That lesson is no longer in this course.")?;
        if imported {
            super::generation::build_input(&transaction, course_id, lesson_id, false)
        } else {
            video_generation_input(&transaction, course_id, lesson_id)
        }
    }
}

fn study_window(
    connection: &Connection,
    course_id: &str,
    lesson_id: &str,
    start_ms: Option<i64>,
) -> Result<StudyWindow> {
    let (url, start, end, has_captions): (String, i64, i64, bool) = connection.query_row(
        "SELECT s.youtube_url, l.start_ms, l.end_ms, s.caption_format IS NOT NULL
         FROM lessons l JOIN source_videos s ON s.course_id = l.course_id WHERE l.course_id = ?1 AND l.id = ?2",
        params![course_id, lesson_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    ).optional()?.ok_or("That lesson is no longer in this course.")?;
    if has_captions {
        return Err("Use the imported captions to generate this lesson.".into());
    }
    let start_ms = start_ms.unwrap_or(start);
    if !(start..end).contains(&start_ms) {
        return Err("Choose a starting time within this chapter.".into());
    }
    Ok(StudyWindow {
        video_id: youtube_video_id(&url)?,
        start_ms,
        end_ms: end.min(start_ms.saturating_add(WINDOW_MS)),
    })
}

pub(super) fn video_generation_input(
    connection: &Connection,
    course_id: &str,
    lesson_id: &str,
) -> Result<Value> {
    let (video_id, start_ms, end_ms, evidence, title, creator): (
        String,
        i64,
        i64,
        String,
        String,
        String,
    ) = connection
        .query_row(
            "SELECT e.video_id, e.start_ms, e.end_ms, e.evidence, c.title, s.creator
         FROM video_study_evidence e JOIN lessons l ON l.id = e.lesson_id
         JOIN courses c ON c.id = l.course_id JOIN source_videos s ON s.course_id = c.id
         WHERE c.id = ?1 AND l.id = ?2 AND s.video_id = e.video_id",
            params![course_id, lesson_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()?
        .ok_or("Analyze a video window before generating this chapter.")?;
    let observations: Vec<Observation> = serde_json::from_str(&evidence).map_err(|_| INVALID)?;
    let cues: Vec<_> = observations.into_iter().enumerate().map(|(index, item)| json!({
        "id": format!("video:{lesson_id}:{index}"), "startMs": item.start_ms, "endMs": item.end_ms, "text": item.text,
    })).collect();
    Ok(json!({
        "consent": true,
        "evidenceOrigin": "video",
        "source": { "videoId": video_id, "title": title, "creator": creator, "startMs": start_ms, "endMs": end_ms },
        "cues": cues,
    }))
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, Write};

    use serde_json::json;
    use uuid::Uuid;

    use super::*;
    use crate::{library::CaptionFile, transcript::Format};

    #[test]
    fn video_evidence_reopens_and_supports_drafts_and_offline_quiz_grading() {
        check_video_study(false);
        check_video_study(true);
    }

    fn check_video_study(attach_captions: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let input = serde_json::from_value(json!({
            "title": "Launch poll", "creator": "NASA", "youtubeUrl": "https://youtu.be/KKuYKc4x5xc",
            "chapters": [{"title":"Chapter", "startSeconds":5, "endSeconds":55}]
        }))
        .unwrap();
        let course = library.create_course(input, None).unwrap();
        let course_id = &course.summary.id;
        let lesson_id = &course.lessons[0].id;
        let window = library
            .video_study_window(course_id, lesson_id, None)
            .unwrap();
        let invalid = br#"{"evidence":[{"startMs":4999,"endMs":10000,"text":"Outside"}]}"#;
        assert!(library
            .save_video_study_evidence(course_id, lesson_id, &window, invalid)
            .is_err());
        assert!(library
            .saved_video_study_window(course_id, lesson_id)
            .unwrap()
            .is_none());
        let evidence = br#"{"evidence":[{"startMs":5000,"endMs":16000,"text":"Ten percent weather violation chance."},{"startMs":19000,"endMs":33000,"text":"Pasadena experienced earthquake activity."},{"startMs":40000,"endMs":55000,"text":"The NASA mission manager reported go."}]}"#;
        library
            .save_video_study_evidence(course_id, lesson_id, &window, evidence)
            .unwrap();
        let reopened = Library::initialize(path.clone()).unwrap();
        assert_eq!(
            reopened
                .saved_video_study_window(course_id, lesson_id)
                .unwrap(),
            Some(window)
        );
        assert!(reopened
            .list_lesson_cues(course_id, lesson_id, 0, 50)
            .unwrap()
            .is_empty());
        let input = reopened
            .preferred_generation_input(course_id, lesson_id)
            .unwrap();
        assert_eq!(input["evidenceOrigin"], "video");
        let ids: Vec<_> = input["cues"]
            .as_array()
            .unwrap()
            .iter()
            .map(|cue| cue["id"].as_str().unwrap().to_owned())
            .collect();
        let project = "https://abcdefghijklmnopqrst.supabase.co";
        let user = Uuid::new_v4().to_string();
        let checkpoint = reopened
            .prepare_generation_checkpoint_for_input(
                course_id,
                lesson_id,
                project,
                &user,
                (false, true, true),
            )
            .unwrap();
        assert!(checkpoint.video_evidence);
        assert!(reopened
            .placement_quiz(course_id, lesson_id)
            .unwrap()
            .is_none());

        // Importing a caption file later does not replace this job's pinned evidence.
        if attach_captions {
            let mut captions = tempfile::tempfile().unwrap();
            captions
                .write_all(b"1\n00:00:06,000 --> 00:00:08,000\nCaption text.\n")
                .unwrap();
            captions.rewind().unwrap();
            reopened
                .attach_course_captions(
                    course_id,
                    CaptionFile {
                        file: captions,
                        format: Format::Srt,
                    },
                )
                .unwrap();
            assert!(reopened
                .preferred_generation_input(course_id, lesson_id)
                .unwrap()
                .get("evidenceOrigin")
                .is_none());
        }
        let questions: Vec<_> = ids.iter().enumerate().map(|(i, id)| json!({
            "prompt": format!("Question {}", i + 1), "options": ["A", "B", "C", "D"],
            "correctIndex": 0, "explanation": "Source evidence supports it.", "evidenceIds": [id],
        })).collect();
        let snapshot = json!({
            "id": Uuid::new_v4().to_string(), "status":"ready", "attempts":1, "retryAt":null,
            "result":{"title":"Launch", "summary":"The launch poll.", "objectives":["Read the poll."],
                "sections":[{"heading":"Weather","body":"Weather chance was ten percent.","evidenceIds":[ids[0]]}], "quiz":questions},
        });
        let mut invalid = snapshot.clone();
        invalid["result"]["sections"][0]["evidenceIds"][0] = json!("unverified");
        assert!(reopened
            .save_generation_checkpoint(
                course_id,
                lesson_id,
                project,
                &user,
                &checkpoint.idempotency_key,
                &invalid
            )
            .is_err());
        reopened
            .save_generation_checkpoint(
                course_id,
                lesson_id,
                project,
                &user,
                &checkpoint.idempotency_key,
                &snapshot,
            )
            .unwrap();
        let offline = Library::initialize(path.clone()).unwrap();
        assert_eq!(
            offline
                .latest_generation_draft(course_id, lesson_id)
                .unwrap()
                .unwrap()["title"],
            "Launch"
        );
        assert_eq!(
            offline
                .draft_citations(course_id, lesson_id, &ids)
                .unwrap()
                .len(),
            3
        );
        let quiz =
            serde_json::to_value(offline.lesson_quiz(course_id, lesson_id).unwrap().unwrap())
                .unwrap();
        assert_eq!(quiz["questions"].as_array().unwrap().len(), 3);
        assert!(quiz["questions"][0].get("correctIndex").is_none());
        let grade = offline
            .grade_lesson_quiz(
                course_id,
                lesson_id,
                quiz["quizId"].as_str().unwrap(),
                &Uuid::new_v4().to_string(),
                &[0, 1, 0],
            )
            .unwrap();
        assert_eq!(serde_json::to_value(grade).unwrap()["correct"], 2);
        let placement = serde_json::to_value(
            offline
                .placement_quiz(course_id, lesson_id)
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(placement["questions"], quiz["questions"]);
        assert_eq!(placement["quizId"], quiz["quizId"]);
        let placement_id = placement["quizId"].as_str().unwrap();
        let repetition = offline
            .grade_placement_quiz(course_id, lesson_id, placement_id, &[0, 1, 0])
            .unwrap();
        assert_eq!(serde_json::to_value(repetition).unwrap()["mastered"], false);
        offline
            .grade_placement_quiz(course_id, lesson_id, placement_id, &[0, 0, 0])
            .unwrap();
        let reopened = Library::initialize(path).unwrap();
        let placements =
            serde_json::to_value(reopened.course_placement(course_id).unwrap()).unwrap();
        assert_eq!(placements[0]["available"], true);
        assert_eq!(
            placements[0]["result"],
            json!({"correct":3,"total":3,"mastered":true})
        );
        assert!(!reopened.get_course(course_id).unwrap().lessons[0].completed);
        let stored_quiz =
            serde_json::to_value(reopened.lesson_quiz(course_id, lesson_id).unwrap().unwrap())
                .unwrap();
        assert_eq!(stored_quiz["lastGrade"]["correct"], 2);
        let export = offline
            .export_course(
                course_id,
                super::super::course_export::CourseExportFormat::Json,
            )
            .unwrap();
        let archive: Value = serde_json::from_str(&export).unwrap();
        assert_eq!(
            archive["chapters"][0]["draft"]["sections"][0]["citations"][0]["aiDerived"],
            true
        );
        assert_eq!(
            archive["chapters"][0]["quiz"][0]["citations"][0]["startMs"],
            5_000
        );
    }
}
