use std::fmt::{self, Write};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use url::Url;

use super::{course_detail, milliseconds, youtube_video_id, Library, Result};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CourseExportFormat {
    Markdown,
    Json,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Archive {
    schema_version: u8,
    title: String,
    creator: String,
    source_url: String,
    chapters: Vec<Chapter>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Chapter {
    title: String,
    start_ms: i64,
    end_ms: i64,
    completed: bool,
    source_url: String,
    notes: Vec<Note>,
    flashcards: Vec<Card>,
    draft: Option<Draft>,
    quiz: Vec<Question>,
    quiz_attempts: Vec<Attempt>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    markdown: String,
    timestamp_ms: Option<i64>,
    source_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Card {
    front: String,
    back: String,
    due_at_ms: i64,
    due_at_utc: String,
    interval_days: u32,
    reviews: Vec<Review>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Review {
    reviewed_at_ms: i64,
    rating: String,
}

#[derive(Deserialize, Serialize)]
struct Draft {
    title: String,
    summary: String,
    objectives: Vec<String>,
    sections: Vec<Section>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Section {
    heading: String,
    body: String,
    #[serde(skip_serializing)]
    evidence_ids: Vec<String>,
    #[serde(skip_deserializing)]
    citations: Vec<Citation>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Question {
    prompt: String,
    options: Vec<String>,
    correct_index: u8,
    explanation: String,
    #[serde(skip_serializing)]
    evidence_ids: Vec<String>,
    #[serde(skip_deserializing)]
    citations: Vec<Citation>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Citation {
    start_ms: i64,
    end_ms: i64,
    source_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ai_derived: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Attempt {
    choices: Vec<u8>,
    correct: u32,
    total: u32,
    submitted_at: String,
    uses_current_quiz: bool,
}

impl Library {
    pub fn export_course(&self, course_id: &str, format: CourseExportFormat) -> Result<String> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let course = course_detail(&transaction, course_id)?;
        let source_id: String = transaction.query_row(
            "SELECT id FROM source_videos WHERE course_id = ?1",
            [course_id],
            |row| row.get(0),
        )?;
        let video_id = youtube_video_id(&course.youtube_url)?;
        let source = Source {
            id: source_id,
            url: Url::parse(&format!("https://www.youtube.com/watch?v={video_id}"))
                .map_err(|_| "The source video URL is invalid.")?,
        };
        let chapters = course
            .lessons
            .into_iter()
            .map(|lesson| {
                let start_ms =
                    milliseconds(lesson.start_seconds).ok_or("The chapter start is invalid.")?;
                let end_ms =
                    milliseconds(lesson.end_seconds).ok_or("The chapter end is invalid.")?;
                let (draft, quiz, quiz_attempts) =
                    saved_draft(&transaction, &source, &lesson.id, start_ms, end_ms)?;
                Ok(Chapter {
                    title: lesson.title,
                    start_ms,
                    end_ms,
                    completed: lesson.completed,
                    source_url: source.at(start_ms),
                    notes: notes(&transaction, &source, &lesson.id)?,
                    flashcards: cards(&transaction, &lesson.id)?,
                    draft,
                    quiz,
                    quiz_attempts,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let archive = Archive {
            schema_version: 1,
            title: course.summary.title,
            creator: course.summary.creator,
            source_url: source.url.into(),
            chapters,
        };
        transaction.commit()?;
        match format {
            CourseExportFormat::Markdown => archive
                .markdown()
                .map_err(|_| "Could not format the course export.".into()),
            CourseExportFormat::Json => serde_json::to_string_pretty(&archive)
                .map_err(|_| "Could not format the course export.".into()),
        }
    }
}

struct Source {
    id: String,
    url: Url,
}

impl Source {
    fn at(&self, time_ms: i64) -> String {
        let mut url = self.url.clone();
        url.query_pairs_mut()
            .append_pair("t", &(time_ms / 1000).to_string());
        url.into()
    }
}

fn notes(db: &Connection, source: &Source, lesson_id: &str) -> Result<Vec<Note>> {
    let mut select = db.prepare(
        "SELECT markdown, timestamp_ms FROM lesson_notes WHERE lesson_id = ?1
         ORDER BY created_at, rowid",
    )?;
    let rows = select.query_map([lesson_id], |row| {
        let timestamp_ms = row.get::<_, Option<i64>>(1)?;
        Ok(Note {
            markdown: row.get(0)?,
            source_url: timestamp_ms.map(|ms| source.at(ms)),
            timestamp_ms,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn cards(db: &Connection, lesson_id: &str) -> Result<Vec<Card>> {
    let mut select = db.prepare(
        "SELECT id, front, back, due_at_ms, interval_days,
                strftime('%Y-%m-%dT%H:%M:%fZ', due_at_ms / 1000.0, 'unixepoch')
         FROM flashcards WHERE lesson_id = ?1 ORDER BY rowid",
    )?;
    let mut reviews = db.prepare(
        "SELECT reviewed_at_ms, rating FROM flashcard_reviews WHERE card_id = ?1
         ORDER BY revision",
    )?;
    let rows = select.query_map([lesson_id], |row| {
        let card_id: String = row.get(0)?;
        let events = reviews.query_map([card_id], |row| {
            Ok(Review {
                reviewed_at_ms: row.get(0)?,
                rating: row.get(1)?,
            })
        })?;
        Ok(Card {
            front: row.get(1)?,
            back: row.get(2)?,
            due_at_ms: row.get(3)?,
            interval_days: row.get(4)?,
            due_at_utc: row.get(5)?,
            reviews: events.collect::<rusqlite::Result<_>>()?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

type DraftData = (Option<Draft>, Vec<Question>, Vec<Attempt>);

fn saved_draft(
    db: &Connection,
    source: &Source,
    lesson_id: &str,
    start_ms: i64,
    end_ms: i64,
) -> Result<DraftData> {
    let draft_json: Option<String> = db
        .query_row(
            "SELECT result FROM generation_checkpoints
         WHERE lesson_id = ?1 AND status = 'ready'
         ORDER BY updated_at DESC, rowid DESC LIMIT 1",
            [lesson_id],
            |row| row.get(0),
        )
        .optional()?;
    let quiz_snapshot: Option<(String, String)> = db
        .query_row(
            "SELECT idempotency_key, json_extract(result, '$.quiz')
         FROM generation_checkpoints
         WHERE lesson_id = ?1 AND status = 'ready' AND include_quiz = 1
           AND json_type(result, '$.quiz') = 'array'
           AND json_array_length(result, '$.quiz') > 0
         ORDER BY updated_at DESC, rowid DESC LIMIT 1",
            [lesson_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let mut draft: Option<Draft> = draft_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|_| "A saved draft could not be read for export.")?;
    let mut quiz: Vec<Question> = quiz_snapshot
        .as_ref()
        .map(|(_, payload)| serde_json::from_str(payload))
        .transpose()
        .map_err(|_| "A saved quiz could not be read for export.")?
        .unwrap_or_default();
    if let Some(draft) = &mut draft {
        for section in &mut draft.sections {
            section.citations = citations(
                db,
                source,
                lesson_id,
                start_ms,
                end_ms,
                &section.evidence_ids,
            )?;
        }
    }
    for question in &mut quiz {
        question.citations = citations(
            db,
            source,
            lesson_id,
            start_ms,
            end_ms,
            &question.evidence_ids,
        )?;
    }

    let mut select = db.prepare(
        "SELECT choices, correct, total, submitted_at, quiz_id FROM quiz_attempts
         WHERE lesson_id = ?1 ORDER BY submitted_at, rowid",
    )?;
    let attempts = select
        .query_map([lesson_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get::<_, String>(4)?,
            ))
        })?
        .map(|row| {
            let (choices, correct, total, submitted_at, quiz_id) = row?;
            Ok(Attempt {
                choices: serde_json::from_str(&choices)
                    .map_err(|_| "A saved quiz attempt could not be read for export.")?,
                correct,
                total,
                submitted_at,
                uses_current_quiz: quiz_snapshot.as_ref().is_some_and(|(id, _)| id == &quiz_id),
            })
        })
        .collect::<Result<_>>()?;
    Ok((draft, quiz, attempts))
}

fn citations(
    db: &Connection,
    source: &Source,
    lesson_id: &str,
    start_ms: i64,
    end_ms: i64,
    ids: &[String],
) -> Result<Vec<Citation>> {
    let mut select = db.prepare(
        "SELECT max(start_ms, ?3), min(end_ms, ?4) FROM evidence_cues
         WHERE source_id = ?1 AND position = ?2 AND start_ms < ?4 AND end_ms > ?3",
    )?;
    let mut output = Vec::with_capacity(ids.len());
    for id in ids {
        if id.starts_with("chunk:") {
            if let Some(cue) = super::generation::chunk_citation(db, lesson_id, id)? {
                let start_ms = cue["startMs"]
                    .as_i64()
                    .ok_or("A saved citation has no start time.")?;
                let end_ms = cue["endMs"]
                    .as_i64()
                    .ok_or("A saved citation has no end time.")?;
                output.push(Citation {
                    start_ms,
                    end_ms,
                    source_url: source.at(start_ms),
                    ai_derived: cue["aiDerived"].as_bool(),
                });
            }
            continue;
        }
        if let Some((lesson, position)) =
            id.strip_prefix("video:").and_then(|id| id.split_once(':'))
        {
            if lesson != lesson_id {
                continue;
            }
            let Ok(position) = position.parse::<usize>() else {
                continue;
            };
            if position >= 8 {
                continue;
            }
            let bounds: Option<(i64, i64)> = db.query_row(
                "SELECT json_extract(item.value, '$.startMs'), json_extract(item.value, '$.endMs')
                 FROM video_study_evidence v, json_each(v.evidence) item
                 WHERE v.lesson_id = ?1 AND item.key = ?2",
                params![lesson_id, position], |row| Ok((row.get(0)?, row.get(1)?)),
            ).optional()?;
            if let Some((start_ms, end_ms)) = bounds {
                output.push(Citation {
                    start_ms,
                    end_ms,
                    source_url: source.at(start_ms),
                    ai_derived: Some(true),
                });
            }
            continue;
        }
        let Some((key, position)) = id.split_once(':') else {
            continue;
        };
        if key != source.id {
            continue;
        }
        let Ok(position) = position.parse::<i64>() else {
            continue;
        };
        let bounds: Option<(i64, i64)> = select
            .query_row(params![source.id, position, start_ms, end_ms], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?;
        if let Some((start_ms, end_ms)) = bounds {
            output.push(Citation {
                start_ms,
                end_ms,
                source_url: source.at(start_ms),
                ai_derived: None,
            });
        }
    }
    Ok(output)
}

impl Archive {
    fn markdown(&self) -> std::result::Result<String, fmt::Error> {
        let mut out = String::new();
        writeln!(
            out,
            "# {}\n\nBy {} · [Source video]({})\n",
            literal(&self.title),
            literal(&self.creator),
            self.source_url
        )?;
        for (index, chapter) in self.chapters.iter().enumerate() {
            writeln!(
                out,
                "- [[#Chapter {}]] · {}",
                index + 1,
                literal(&chapter.title)
            )?;
        }
        for (index, chapter) in self.chapters.iter().enumerate() {
            writeln!(
                out,
                "\n## Chapter {}\n\n**{}**\n\n[{}–{}]({}) · {}\n",
                index + 1,
                literal(&chapter.title),
                display_time(chapter.start_ms),
                display_time(chapter.end_ms),
                chapter.source_url,
                if chapter.completed {
                    "Completed"
                } else {
                    "Incomplete"
                },
            )?;
            chapter.write_material(&mut out)?;
        }
        Ok(out)
    }
}

impl Chapter {
    fn write_material(&self, out: &mut String) -> fmt::Result {
        if let Some(draft) = &self.draft {
            writeln!(
                out,
                "### Saved draft\n\n**{}**\n\n{}\n",
                literal(&draft.title),
                literal(&draft.summary)
            )?;
            for objective in &draft.objectives {
                writeln!(out, "- {}", literal(objective))?;
            }
            for section in &draft.sections {
                writeln!(
                    out,
                    "\n#### {}\n\n{}\n",
                    literal(&section.heading),
                    literal(&section.body)
                )?;
                write_citations(out, &section.citations)?;
            }
        }
        if !self.quiz.is_empty() {
            writeln!(out, "\n### Quiz\n")?;
            for question in &self.quiz {
                writeln!(out, "**{}**\n", literal(&question.prompt))?;
                for (index, option) in question.options.iter().enumerate() {
                    let label = if index == usize::from(question.correct_index) {
                        " **(correct)**"
                    } else {
                        ""
                    };
                    writeln!(out, "- {}{label}", literal(option))?;
                }
                writeln!(out, "\n{}\n", literal(&question.explanation))?;
                write_citations(out, &question.citations)?;
            }
        }
        if !self.quiz_attempts.is_empty() {
            writeln!(out, "\n### Quiz attempts\n")?;
            for attempt in &self.quiz_attempts {
                writeln!(
                    out,
                    "- {} of {} correct · {}",
                    attempt.correct,
                    attempt.total,
                    literal(&attempt.submitted_at)
                )?;
            }
        }
        if !self.flashcards.is_empty() {
            writeln!(out, "\n### Flashcards\n")?;
            for card in &self.flashcards {
                writeln!(
                    out,
                    "**{}**\n\n{}\n\nDue {} · Interval {} days · {} reviews\n",
                    literal(&card.front),
                    literal(&card.back),
                    literal(&card.due_at_utc),
                    card.interval_days,
                    card.reviews.len(),
                )?;
            }
        }
        if !self.notes.is_empty() {
            writeln!(out, "\n### Notes\n")?;
            for (index, note) in self.notes.iter().enumerate() {
                write!(out, "#### Note {}", index + 1)?;
                if let (Some(ms), Some(link)) = (note.timestamp_ms, &note.source_url) {
                    write!(out, " · [{}]({link})", display_time(ms))?;
                }
                writeln!(out, "\n\n{}\n", note.markdown)?;
            }
        }
        Ok(())
    }
}

fn write_citations(out: &mut String, items: &[Citation]) -> fmt::Result {
    for item in items {
        let label = if item.ai_derived == Some(true) {
            "AI-derived video evidence"
        } else {
            "Caption"
        };
        writeln!(
            out,
            "- [{label} {}–{}]({})",
            display_time(item.start_ms),
            display_time(item.end_ms),
            item.source_url
        )?;
    }
    if !items.is_empty() {
        writeln!(out)?;
    }
    Ok(())
}

fn literal(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if r#"\`*_{}[]<>#+-.!|~$=():^&"#.contains(ch) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

pub(super) fn display_time(ms: i64) -> String {
    let secs = ms / 1000;
    let mut label = if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    };
    if ms % 1000 != 0 {
        write!(label, ".{:03}", ms % 1000).expect("formatting a string");
    }
    label
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, Write as _};

    use serde_json::{json, Value};
    use uuid::Uuid;

    use super::*;
    use crate::library::{CaptionFile, CourseInput, FlashcardRating};
    use crate::transcript::Format;

    fn course(title: &str) -> CourseInput {
        serde_json::from_value(json!({
            "title": title,
            "creator": "Creator [[link]]",
            "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE&feature=share",
            "chapters": [
                {"title": "Repeated [[title]]", "startSeconds": 0, "endSeconds": 10},
                {"title": "Repeated [[title]]", "startSeconds": 10, "endSeconds": 20}
            ]
        }))
        .unwrap()
    }

    fn export_json(library: &Library, course_id: &str) -> Value {
        let output = library
            .export_course(course_id, CourseExportFormat::Json)
            .unwrap();
        serde_json::from_str(&output).unwrap()
    }

    #[test]
    fn offline_export_orders_chapters_and_links_duplicate_titles() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("export.sqlite3")).unwrap();
        let detail = library
            .create_course(course("An offline course"), None)
            .unwrap();
        let id = &detail.summary.id;
        let archive = export_json(&library, id);
        assert_eq!(archive["schemaVersion"], 1);
        assert_eq!(archive["title"], "An offline course");
        assert_eq!(
            archive["sourceUrl"],
            "https://www.youtube.com/watch?v=M7lc1UVf-VE"
        );
        assert_eq!(archive["chapters"].as_array().unwrap().len(), 2);
        assert_eq!(
            archive["chapters"][0],
            json!({
                "title": "Repeated [[title]]", "startMs": 0, "endMs": 10000,
                "sourceUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE&t=0",
                "completed": false, "notes": [], "flashcards": [],
                "draft": null, "quiz": [], "quizAttempts": []
            })
        );
        assert_eq!(archive["chapters"][1]["startMs"], 10000);
        let markdown = library
            .export_course(id, CourseExportFormat::Markdown)
            .unwrap();
        assert!(markdown.contains("[[#Chapter 1]]"));
        assert!(markdown.contains("[[#Chapter 2]]"));
        assert_eq!(markdown.matches("## Chapter 1\n").count(), 1);
        assert_eq!(markdown.matches("## Chapter 2\n").count(), 1);
        assert!(!markdown.contains("[[title]]"));
        assert!(!markdown.contains("[[link]]"));
        assert!(library
            .export_course("missing", CourseExportFormat::Json)
            .is_err());
    }

    #[test]
    fn export_includes_local_study_material_and_evidence_without_cloud_identifiers() {
        const PROJECT: &str = "https://abcdefghijklmnopqrst.supabase.co";
        const USER: &str = "00000000-0000-4000-8000-000000000001";
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("export.sqlite3")).unwrap();
        let mut file = tempfile::tempfile().unwrap();
        writeln!(
            file,
            "WEBVTT\n\n00:08.000 --> 00:12.000\nPrivate transcript fixture"
        )
        .unwrap();
        file.rewind().unwrap();
        let detail = library
            .create_course(
                course("A studied course"),
                Some(CaptionFile {
                    file,
                    format: Format::Vtt,
                }),
            )
            .unwrap();
        let id = &detail.summary.id;
        let lesson = &detail.lessons[1].id;
        library.set_lesson_completed(id, lesson, true).unwrap();
        let note = serde_json::to_value(library.create_lesson_note(id, lesson).unwrap()).unwrap();
        let note_text = "- Markdown **kept**";
        library
            .save_lesson_note(
                id,
                lesson,
                note["id"].as_str().unwrap(),
                note_text,
                Some(12.5),
            )
            .unwrap();
        let card = serde_json::to_value(
            library
                .create_flashcard(id, lesson, "Front", "Back")
                .unwrap(),
        )
        .unwrap();
        library
            .review_flashcard(
                id,
                lesson,
                card["id"].as_str().unwrap(),
                0,
                FlashcardRating::Remembered,
            )
            .unwrap();

        let outside = library.create_course(course("Out of scope"), None).unwrap();
        let outside_id = &outside.summary.id;
        let outside_lesson = &outside.lessons[0].id;
        let note = serde_json::to_value(
            library
                .create_lesson_note(outside_id, outside_lesson)
                .unwrap(),
        )
        .unwrap();
        library
            .save_lesson_note(
                outside_id,
                outside_lesson,
                note["id"].as_str().unwrap(),
                "Outside protected text",
                None,
            )
            .unwrap();

        let checkpoint = library
            .prepare_generation_checkpoint_with_features(id, lesson, PROJECT, USER, false, true)
            .unwrap();
        let input = library.generation_input(id, lesson).unwrap();
        let citation = &input["cues"][0]["id"];
        let questions: Vec<_> = (0..3).map(|index| json!({
            "prompt": format!("Question {index}"), "options": ["One", "Two", "Three", "Four"],
            "correctIndex": 1, "explanation": "Reason", "evidenceIds": [citation]
        })).collect();
        let job_id = Uuid::new_v4().to_string();
        library.save_generation_checkpoint(id, lesson, PROJECT, USER, &checkpoint.idempotency_key, &json!({
            "id": job_id, "status": "ready", "attempts": 1, "retryAt": null,
            "result": {
                "title": "Draft [[link]]", "summary": "<script>literal</script>", "objectives": ["Objective"],
                "sections": [{"heading": "Evidence", "body": "Body", "evidenceIds": [citation]}],
                "quiz": questions
            }
        })).unwrap();
        library
            .grade_lesson_quiz(
                id,
                lesson,
                &checkpoint.idempotency_key,
                &Uuid::new_v4().to_string(),
                &[1, 0, 1],
            )
            .unwrap();

        let raw_json = library.export_course(id, CourseExportFormat::Json).unwrap();
        assert_eq!(
            raw_json,
            library.export_course(id, CourseExportFormat::Json).unwrap()
        );
        let archive: Value = serde_json::from_str(&raw_json).unwrap();
        let chapter = &archive["chapters"][1];
        assert_eq!(archive["chapters"][0]["notes"], json!([]));
        assert_eq!(chapter["completed"], true);
        assert_eq!(
            chapter["notes"][0],
            json!({
                "markdown": note_text, "timestampMs": 12500,
                "sourceUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE&t=12"
            })
        );
        assert_eq!(chapter["flashcards"][0]["front"], "Front");
        assert_eq!(chapter["flashcards"][0]["intervalDays"], 1);
        assert_eq!(
            chapter["flashcards"][0]["reviews"][0]["rating"],
            "remembered"
        );
        let evidence = json!({
            "startMs": 10000, "endMs": 12000,
            "sourceUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE&t=10"
        });
        assert_eq!(chapter["draft"]["sections"][0]["citations"][0], evidence);
        assert_eq!(chapter["quiz"][0]["citations"][0], evidence);
        assert_eq!(chapter["quizAttempts"][0]["usesCurrentQuiz"], true);
        assert_eq!(chapter["quizAttempts"][0]["correct"], 2);
        assert_eq!(chapter["quizAttempts"][0]["choices"], json!([1, 0, 1]));

        let markdown = library
            .export_course(id, CourseExportFormat::Markdown)
            .unwrap();
        assert!(markdown.contains(note_text));
        assert!(markdown.contains("[0:12.500](https://www.youtube.com/watch?v=M7lc1UVf-VE&t=12)"));
        assert!(markdown
            .contains("[Caption 0:10–0:12](https://www.youtube.com/watch?v=M7lc1UVf-VE&t=10)"));
        assert!(!markdown.contains("<script>"));
        for output in [&raw_json, &markdown] {
            for omitted in [
                "Private transcript fixture",
                "Outside protected text",
                PROJECT,
                USER,
                checkpoint.idempotency_key.as_str(),
                job_id.as_str(),
                citation.as_str().unwrap(),
            ] {
                assert!(!output.contains(omitted));
            }
        }
    }
}
