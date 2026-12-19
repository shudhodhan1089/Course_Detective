use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{generation::evidence_text, Library, Result};

// These bounds match the Edge Function's tutor request and reply contract.
const MAX_QUESTION_BYTES: usize = 500;
const MAX_CUE_BYTES: usize = 700;
const MAX_CUES: usize = 8;
const MAX_SEARCH_TERMS: usize = 12;
const MAX_REQUEST_BYTES: usize = 8_192;
const MAX_ANSWER_BYTES: usize = 2_500;
const VIDEO_WINDOW_MS: i64 = 120_000;
const INVALID_ANSWER: &str =
    "The tutor answer could not be verified against the submitted captions.";
const INVALID_VIDEO_ANSWER: &str = "The tutor returned invalid video timestamps or evidence.";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TutorCue {
    id: String,
    start_ms: i64,
    end_ms: i64,
    text: String,
}

#[derive(Serialize)]
pub(crate) struct TutorInput {
    question: String,
    cues: Vec<TutorCue>,
}

#[derive(Default, Serialize)]
pub struct TutorReply {
    answer: String,
    citations: Vec<TutorCue>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VideoTutorInput {
    video_id: String,
    start_ms: i64,
    end_ms: i64,
    question: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VideoTutorCitation {
    start_ms: i64,
    end_ms: i64,
    text: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VideoTutorReply {
    answer: Option<String>,
    citations: Vec<VideoTutorCitation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WireReply {
    answer: String,
    evidence_ids: Vec<String>,
}

impl Library {
    pub(crate) fn video_tutor_input(
        &self,
        course_id: &str,
        lesson_id: &str,
        question: &str,
        start_ms: Option<i64>,
    ) -> Result<VideoTutorInput> {
        let question = evidence_text(question, MAX_QUESTION_BYTES)
            .ok_or("Enter a question of up to 500 bytes.")?;
        let (url, lesson_start, lesson_end, captions): (String, i64, i64, bool) = self
            .connect()?
            .query_row(
                "SELECT s.youtube_url, l.start_ms, l.end_ms, s.caption_format IS NOT NULL
                 FROM lessons l JOIN source_videos s ON s.course_id = l.course_id
                 WHERE l.course_id = ?1 AND l.id = ?2",
                params![course_id, lesson_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or("That lesson is no longer in this course.")?;
        if captions {
            return Err("Use the caption tutor for this course.".into());
        }
        let start_ms = start_ms.unwrap_or(lesson_start);
        if !(lesson_start..lesson_end).contains(&start_ms) {
            return Err("Choose a starting time within this chapter.".into());
        }
        Ok(VideoTutorInput {
            video_id: super::youtube_video_id(&url)?,
            start_ms,
            end_ms: lesson_end.min(start_ms.saturating_add(VIDEO_WINDOW_MS)),
            question: question.to_owned(),
        })
    }

    pub(crate) fn lesson_tutor_input(
        &self,
        course_id: &str,
        lesson_id: &str,
        question: &str,
    ) -> Result<TutorInput> {
        let question = evidence_text(question, MAX_QUESTION_BYTES)
            .ok_or("Enter a question of up to 500 bytes.")?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let (source_id, start_ms, end_ms): (String, i64, i64) = transaction
            .query_row(
                "SELECT s.id, l.start_ms, l.end_ms FROM lessons l
                 JOIN source_videos s ON s.course_id = l.course_id
                 WHERE l.course_id = ?1 AND l.id = ?2",
                params![course_id, lesson_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or("That lesson is no longer in this course.")?;
        let mut input = TutorInput {
            question: question.to_owned(),
            cues: Vec::new(),
        };
        let Some(search) = search_expression(&source_id, question) else {
            return Ok(input);
        };
        let mut select = transaction.prepare(
            "SELECT c.position, max(c.start_ms, ?2), min(c.end_ms, ?3), c.text
             FROM tutor_evidence_fts
             JOIN tutor_evidence_keys k ON k.id = tutor_evidence_fts.rowid
             JOIN evidence_cues c USING (source_id, position)
             WHERE tutor_evidence_fts MATCH ?1 AND k.source_id = ?4
               AND c.start_ms < ?3 AND c.end_ms > ?2
               AND length(CAST(c.text AS BLOB)) <= ?5
             ORDER BY bm25(tutor_evidence_fts, 0.0, 1.0), c.start_ms, c.position
             LIMIT ?6",
        )?;
        let entries = select.query_map(
            params![search, start_ms, end_ms, source_id, MAX_CUE_BYTES, MAX_CUES],
            |row| {
                let position: i64 = row.get(0)?;
                Ok(TutorCue {
                    id: format!("{source_id}:{position}"),
                    start_ms: row.get(1)?,
                    end_ms: row.get(2)?,
                    text: row.get(3)?,
                })
            },
        )?;
        for entry in entries {
            let mut cue = entry?;
            let Some(text) = evidence_text(&cue.text, MAX_CUE_BYTES) else {
                continue;
            };
            cue.text = text.to_owned();
            input.cues.push(cue);
            let bytes = serde_json::to_vec(&input)
                .map_err(|_| "The tutor request could not be prepared.")?;
            if bytes.len() > MAX_REQUEST_BYTES {
                input.cues.pop();
                break;
            }
        }
        input.cues.sort_by_key(|cue| cue.start_ms);
        Ok(input)
    }
}

impl VideoTutorInput {
    pub(crate) fn validate_reply(&self, body: &[u8]) -> Result<VideoTutorReply> {
        let mut reply: VideoTutorReply =
            serde_json::from_slice(body).map_err(|_| INVALID_VIDEO_ANSWER)?;
        if reply.answer.is_none() && reply.citations.is_empty() {
            return Ok(reply);
        }
        let answer = reply
            .answer
            .as_deref()
            .and_then(|value| evidence_text(value, MAX_ANSWER_BYTES))
            .ok_or(INVALID_VIDEO_ANSWER)?
            .to_owned();
        if !(1..=3).contains(&reply.citations.len()) {
            return Err(INVALID_VIDEO_ANSWER.into());
        }
        let mut seen = HashSet::new();
        for citation in &mut reply.citations {
            if citation.start_ms < self.start_ms
                || citation.end_ms > self.end_ms
                || citation.start_ms >= citation.end_ms
            {
                return Err(INVALID_VIDEO_ANSWER.into());
            }
            citation.text = evidence_text(&citation.text, MAX_CUE_BYTES)
                .ok_or(INVALID_VIDEO_ANSWER)?
                .to_owned();
            if !seen.insert((citation.start_ms, citation.end_ms, citation.text.as_str())) {
                return Err(INVALID_VIDEO_ANSWER.into());
            }
        }
        reply.answer = Some(answer);
        reply.citations.sort_by_key(|citation| citation.start_ms);
        Ok(reply)
    }
}

impl TutorInput {
    pub(crate) fn has_evidence(&self) -> bool {
        !self.cues.is_empty()
    }

    pub(crate) fn validate_reply(self, body: &[u8]) -> Result<TutorReply> {
        let WireReply {
            answer,
            evidence_ids,
        } = serde_json::from_slice(body).map_err(|_| INVALID_ANSWER)?;
        if evidence_ids.is_empty() && answer.is_empty() {
            return Ok(TutorReply::default());
        }
        let answer = evidence_text(&answer, MAX_ANSWER_BYTES).ok_or(INVALID_ANSWER)?;
        if !(1..=self.cues.len()).contains(&evidence_ids.len()) {
            return Err(INVALID_ANSWER.into());
        }
        let requested: HashSet<_> = evidence_ids.iter().map(String::as_str).collect();
        let citations: Vec<_> = self
            .cues
            .into_iter()
            .filter(|cue| requested.contains(cue.id.as_str()))
            .collect();
        if citations.len() != evidence_ids.len() {
            return Err(INVALID_ANSWER.into());
        }
        Ok(TutorReply {
            answer: answer.to_owned(),
            citations,
        })
    }
}

fn search_expression(source_id: &str, question: &str) -> Option<String> {
    let source_id = Uuid::parse_str(source_id).ok()?.simple();
    let mut seen = HashSet::new();
    let tokens: Vec<_> = question
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .filter(|word| {
            !matches!(
                word.as_str(),
                "a" | "an"
                    | "and"
                    | "are"
                    | "can"
                    | "did"
                    | "do"
                    | "does"
                    | "for"
                    | "how"
                    | "i"
                    | "in"
                    | "is"
                    | "it"
                    | "me"
                    | "of"
                    | "on"
                    | "or"
                    | "please"
                    | "the"
                    | "this"
                    | "to"
                    | "was"
                    | "what"
                    | "when"
                    | "where"
                    | "which"
                    | "who"
                    | "why"
                    | "with"
                    | "you"
            )
        })
        .filter(|word| seen.insert(word.clone()))
        .take(MAX_SEARCH_TERMS)
        .map(|word| format!("\"{word}\""))
        .collect();
    if tokens.is_empty() {
        return None;
    }
    Some(format!(
        "source_key : \"v{source_id}\" AND cue_text : ({})",
        tokens.join(" OR ")
    ))
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, Write};

    use serde_json::json;

    use super::*;
    use crate::{
        library::{CaptionFile, CourseInput},
        transcript::Format,
    };

    fn imported_course(library: &Library, captions: &str) -> (String, String, String) {
        let input: CourseInput = serde_json::from_value(json!({
            "title": "Tutor fixture",
            "creator": "Fixture maker",
            "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
            "chapters": [
                {"title": "First chapter", "startSeconds": 0, "endSeconds": 10},
                {"title": "Second chapter", "startSeconds": 10, "endSeconds": 20}
            ]
        }))
        .unwrap();
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(captions.as_bytes()).unwrap();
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

    #[test]
    fn video_tutor_uses_saved_link_and_bounds_requests_and_citations() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::initialize(directory.path().join("library.sqlite3")).unwrap();
        let course = library.create_course(serde_json::from_value(json!({
            "title": "Link tutor fixture", "creator": "Fixture maker",
            "youtubeUrl": "https://youtu.be/KKuYKc4x5xc",
            "chapters": [{"title": "Selected chapter", "startSeconds": 60, "endSeconds": 350}]
        })).unwrap(), None).unwrap();
        let course_id = &course.summary.id;
        let lesson_id = &course.lessons[0].id;
        let initial = library
            .video_tutor_input(course_id, lesson_id, "  What happens? ", None)
            .unwrap();
        assert_eq!(
            serde_json::to_value(initial).unwrap(),
            json!({
                "videoId":"KKuYKc4x5xc", "question":"What happens?", "startMs":60_000, "endMs":180_000
            })
        );
        assert!(library
            .video_tutor_input(course_id, lesson_id, "What happens?", Some(350_000))
            .is_err());
        assert!(library
            .video_tutor_input("other", lesson_id, "What happens?", None)
            .is_err());
        let (caption_course, chapter, _) = imported_course(
            &library,
            "1\n00:00:01,000 --> 00:00:08,000\nCaption lesson.\n",
        );
        assert!(library
            .video_tutor_input(&caption_course, &chapter, "What happens?", None)
            .is_err());

        let selected = library
            .video_tutor_input(course_id, lesson_id, "What happens?", Some(290_000))
            .unwrap();
        assert_eq!((selected.start_ms, selected.end_ms), (290_000, 350_000));
        let reply = selected.validate_reply(br#"{"answer":"The signal arrives.","citations":[{"startMs":291000,"endMs":305000,"text":"A signal appears."}]}"#).unwrap();
        assert_eq!(reply.citations[0].start_ms, 291_000);
        assert!(selected.validate_reply(br#"{"answer":"Invalid","citations":[{"startMs":289000,"endMs":300000,"text":"Outside the window."}]}"#).is_err());
        assert!(selected
            .validate_reply(br#"{"answer":null,"citations":[]}"#)
            .unwrap()
            .answer
            .is_none());
    }

    #[test]
    fn tutor_searches_only_the_selected_chapter_and_validates_citations() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::initialize(directory.path().join("library.sqlite3")).unwrap();
        let (course, first, second) = imported_course(
            &library,
            concat!(
                "1\n00:00:08,000 --> 00:00:11,000\nThe leaf uses sunlight.\n\n",
                "2\n00:00:11,000 --> 00:00:15,000\nThe leaf supports transpiration.\n",
            ),
        );
        let (other, _, _) = imported_course(
            &library,
            "1\n00:00:01,000 --> 00:00:08,000\nUnrelated leaf information.\n",
        );
        let first_input = || {
            library
                .lesson_tutor_input(&course, &first, "What does the \"leaf\" do?")
                .unwrap()
        };
        let input = first_input();
        assert_eq!(input.cues.len(), 1);
        assert_eq!(input.cues[0].text, "The leaf uses sunlight.");
        assert_eq!(
            (input.cues[0].start_ms, input.cues[0].end_ms),
            (8_000, 10_000)
        );
        let evidence_id = input.cues[0].id.clone();
        assert_eq!(
            serde_json::to_value(&input).unwrap(),
            json!({
                "question": "What does the \"leaf\" do?",
                "cues":[{"id": evidence_id, "startMs": 8_000, "endMs": 10_000,
                         "text":"The leaf uses sunlight."}]
            }),
        );
        let reply = input
            .validate_reply(
                &serde_json::to_vec(&json!({
                    "answer": "The leaf uses sunlight.", "evidenceIds": [&evidence_id],
                }))
                .unwrap(),
            )
            .unwrap();
        assert_eq!(reply.citations[0].id, evidence_id);

        let later = library
            .lesson_tutor_input(&course, &second, "leaf")
            .unwrap();
        assert_eq!(later.cues.len(), 2);
        assert_eq!(later.cues[0].start_ms, 10_000);
        let later_id = &later.cues[1].id;
        for ids in [vec![later_id], vec![&evidence_id, &evidence_id], vec![]] {
            let invalid =
                serde_json::to_vec(&json!({"answer":"Invented answer","evidenceIds": ids}))
                    .unwrap();
            assert!(first_input().validate_reply(&invalid).is_err());
        }
        assert!(library.lesson_tutor_input(&other, &first, "leaf").is_err());
        assert!(!library
            .lesson_tutor_input(&course, &first, "[NEAR(what *)] : OR")
            .unwrap()
            .has_evidence());
        assert!(library
            .lesson_tutor_input(&course, &first, &"🌿".repeat(126))
            .is_err());
        library.delete_course(&course).unwrap();
        let count: i64 = library
            .connect()
            .unwrap()
            .query_row("SELECT count(*) FROM tutor_evidence_fts", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn tutor_index_backfills_v6_and_uses_updated_captions() {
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
            include_str!("../../migrations/006_lesson_quizzes.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 6).unwrap();
        let (course, lesson, _) = imported_course(
            &library,
            "1\n00:00:01,000 --> 00:00:08,000\nThe sun gives light.\n",
        );
        drop(connection);
        let reopened = Library::initialize(path).unwrap();
        let old = reopened
            .lesson_tutor_input(&course, &lesson, "sun")
            .unwrap();
        assert!(old.has_evidence());
        reopened
            .connect()
            .unwrap()
            .execute("UPDATE evidence_cues SET text = 'La lune se lève.'", [])
            .unwrap();
        assert!(!reopened
            .lesson_tutor_input(&course, &lesson, "sun")
            .unwrap()
            .has_evidence());
        let current = reopened
            .lesson_tutor_input(&course, &lesson, "lève")
            .unwrap();
        assert_eq!(current.cues[0].id, old.cues[0].id);
        assert_eq!(current.cues[0].text, "La lune se lève.");
    }
}
