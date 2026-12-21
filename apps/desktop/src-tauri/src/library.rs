use std::fmt;
use std::fs::File;
use std::path::PathBuf;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

use crate::transcript::{Format, MAX_TIMESTAMP_MS};

mod caption_import;
mod chapters;
pub(crate) mod chunk_generation;
mod course_export;
mod course_generation;
mod flashcards;
mod generation;
mod notes;
mod outline;
mod placement;
mod quizzes;
pub(crate) mod roadmaps;
mod study_activity;
pub(crate) mod sync;
pub(crate) mod sync_layout;
pub(crate) mod tutor;
pub(crate) mod video_study;

pub use course_export::CourseExportFormat;
pub use course_generation::CourseGenerationProgress;
pub use flashcards::{Flashcard, FlashcardRating};
pub(crate) use generation::DraftLocation;
pub(crate) use generation::MAX_EVIDENCE_BYTES;
pub use notes::LessonNote;
pub use outline::CourseOutline;
pub use placement::{PlacementChapter, PlacementQuiz, PlacementResult};
pub use quizzes::{LessonQuiz, QuizGrade};
pub use study_activity::StudyActivity;

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
const SCHEMA_VERSION: i64 = 13;
const MAX_LABEL_LENGTH: usize = 240;

#[derive(Debug)]
pub enum LibraryError {
    Input(String),
    Storage(rusqlite::Error),
}

impl fmt::Display for LibraryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(message) => formatter.write_str(message),
            Self::Storage(error) => match error.sqlite_error_code() {
                Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
                    formatter.write_str("The local library is busy. Try again in a moment.")
                }
                Some(rusqlite::ErrorCode::DiskFull) => {
                    formatter.write_str("The local disk is full. Free up space and try again.")
                }
                _ => formatter.write_str("The local library could not complete the operation."),
            },
        }
    }
}

impl std::error::Error for LibraryError {}

impl From<rusqlite::Error> for LibraryError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error)
    }
}

impl From<String> for LibraryError {
    fn from(message: String) -> Self {
        Self::Input(message)
    }
}

impl From<&str> for LibraryError {
    fn from(message: &str) -> Self {
        Self::Input(message.to_owned())
    }
}

type Result<T> = std::result::Result<T, LibraryError>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChapterInput {
    title: String,
    start_seconds: f64,
    end_seconds: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CourseInput {
    title: String,
    creator: String,
    youtube_url: String,
    chapters: Vec<ChapterInput>,
    #[serde(default)]
    plan_from_captions: bool,
    pub caption_path: Option<PathBuf>,
}

pub struct CaptionFile {
    pub file: File,
    pub format: Format,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSummary {
    pub id: String,
    title: String,
    creator: String,
    video_id: String,
    course_minutes: f64,
    lesson_count: i64,
    completed_lessons: i64,
    archived: bool,
    pinned: bool,
    updated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub id: String,
    title: String,
    start_seconds: f64,
    end_seconds: f64,
    completed: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseDetail {
    #[serde(flatten)]
    pub summary: CourseSummary,
    youtube_url: String,
    pub lessons: Vec<Lesson>,
    has_captions: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonCue {
    start_seconds: f64,
    end_seconds: f64,
    text: String,
}

#[derive(Clone)]
pub struct Library {
    path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerationCheckpoint {
    pub idempotency_key: String,
    pub job_id: Option<String>,
    pub include_context: bool,
    pub include_quiz: bool,
    pub video_evidence: bool,
}

impl Library {
    pub fn initialize(path: PathBuf) -> Result<Self> {
        let library = Self { path };
        let mut connection = library.connect()?;
        let journal: String =
            connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        if journal != "wal" {
            return Err(
                "The local drive does not support the SQLite journal mode required by the library."
                    .into(),
            );
        }
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 =
            transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !(0..=SCHEMA_VERSION).contains(&version) {
            return Err("This library requires a newer version of CourseDetective.".into());
        }
        if version < 1 {
            transaction.execute_batch(include_str!("../migrations/001_local_library.sql"))?;
        }
        if version < 2 {
            transaction
                .execute_batch(include_str!("../migrations/002_generation_checkpoints.sql"))?;
        }
        if version < 3 {
            transaction.execute_batch(include_str!("../migrations/003_generation_context.sql"))?;
        }
        if version < 4 {
            transaction.execute_batch(include_str!("../migrations/004_lesson_notes.sql"))?;
        }
        if version < 5 {
            transaction.execute_batch(include_str!("../migrations/005_flashcards.sql"))?;
        }
        if version < 6 {
            transaction.execute_batch(include_str!("../migrations/006_lesson_quizzes.sql"))?;
        }
        if version < 7 {
            transaction.execute_batch(include_str!("../migrations/007_tutor_evidence.sql"))?;
        }
        if version < 8 {
            transaction.execute_batch(include_str!("../migrations/008_placement.sql"))?;
        }
        if version < 9 {
            transaction.execute_batch(include_str!("../migrations/009_roadmaps.sql"))?;
        }
        if version < 10 {
            transaction.execute_batch(include_str!("../migrations/010_study_time.sql"))?;
        }
        if version < 11 {
            transaction.execute_batch(include_str!("../migrations/011_sync.sql"))?;
        }
        if version < 12 {
            transaction
                .execute_batch(include_str!("../migrations/012_video_study_evidence.sql"))?;
        }
        if version < 13 {
            transaction.execute_batch(include_str!("../migrations/013_chapter_chunks.sql"))?;
            transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        transaction.commit()?;
        Ok(library)
    }

    fn connect(&self) -> Result<Connection> {
        let connection = Connection::open(&self.path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        Ok(connection)
    }

    pub fn list_courses(&self) -> Result<Vec<CourseSummary>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT id, title, creator, video_id, course_minutes, lesson_count,
                    completed_lessons, archived, pinned, updated_at
             FROM course_summary ORDER BY updated_at DESC, id",
        )?;
        let summaries = statement
            .query_map([], summary_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(summaries)
    }

    pub fn get_course(&self, id: &str) -> Result<CourseDetail> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        course_detail(&transaction, id)
    }

    pub fn create_course(
        &self,
        input: CourseInput,
        captions: Option<CaptionFile>,
    ) -> Result<CourseDetail> {
        let title = label(&input.title, "a course title")?;
        let creator = label(&input.creator, "the creator name")?;
        let video_id = youtube_video_id(&input.youtube_url)?;
        let youtube_url = format!("https://www.youtube.com/watch?v={video_id}");
        let mut planner = input
            .plan_from_captions
            .then(chapters::ChapterPlanner::default);
        let manual_chapters = if planner.is_some() {
            if captions.is_none() || !input.chapters.is_empty() {
                return Err("Choose a caption file and automatic chapter planning, or enter chapters manually.".into());
            }
            if generation::evidence_text(title, MAX_LABEL_LENGTH).is_none()
                || generation::evidence_text(creator, MAX_LABEL_LENGTH).is_none()
            {
                return Err(
                    "Shorten the course title or creator name to plan cloud-ready chapters.".into(),
                );
            }
            Vec::new()
        } else {
            validate_chapters(&input.chapters)?
        };
        let course_id = Uuid::new_v4().to_string();
        let source_id = Uuid::new_v4().to_string();

        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            &format!("INSERT INTO courses (id, title, created_at, updated_at) VALUES (?1, ?2, {NOW}, {NOW})"),
            params![course_id, title],
        )?;
        transaction.execute(
            "INSERT INTO source_videos (id, course_id, video_id, youtube_url, creator, caption_format)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![source_id, course_id, video_id, youtube_url, creator, captions.as_ref().map(|track| track.format.as_str())],
        )?;
        if let Some(track) = captions {
            caption_import::insert_captions(&transaction, &source_id, track, planner.as_mut())?;
        }

        let chapters = match planner {
            Some(planner) => planner
                .finish()?
                .into_iter()
                .enumerate()
                .map(|(position, (start, end))| (format!("Chapter {}", position + 1), start, end))
                .collect(),
            None => manual_chapters,
        };
        {
            let mut insert = transaction.prepare(
                "INSERT INTO lessons (id, course_id, position, title, start_ms, end_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (position, (title, start_ms, end_ms)) in chapters.into_iter().enumerate() {
                insert.execute(params![
                    Uuid::new_v4().to_string(),
                    course_id,
                    position,
                    title,
                    start_ms,
                    end_ms
                ])?;
            }
        }

        let detail = course_detail(&transaction, &course_id)?;
        transaction.commit()?;
        Ok(detail)
    }

    pub fn set_lesson_completed(
        &self,
        course_id: &str,
        lesson_id: &str,
        completed: bool,
    ) -> Result<CourseDetail> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            &format!(
                "INSERT INTO progress (lesson_id, completed, updated_at)
             SELECT id, ?3, {NOW} FROM lessons WHERE course_id = ?1 AND id = ?2
             ON CONFLICT (lesson_id) DO UPDATE SET completed = excluded.completed,
                                                 updated_at = excluded.updated_at"
            ),
            params![course_id, lesson_id, completed],
        )?;
        if changed == 0 {
            return Err("That lesson is no longer in this course.".into());
        }
        transaction.execute(
            &format!("UPDATE courses SET updated_at = {NOW} WHERE id = ?1"),
            [course_id],
        )?;
        let detail = course_detail(&transaction, course_id)?;
        transaction.commit()?;
        Ok(detail)
    }

    pub fn update_course(
        &self,
        id: &str,
        archived: Option<bool>,
        pinned: Option<bool>,
    ) -> Result<CourseDetail> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if archived.is_some() || pinned.is_some() {
            transaction.execute(
                &format!("UPDATE courses SET archived = coalesce(?2, archived), pinned = coalesce(?3, pinned),
                          updated_at = {NOW} WHERE id = ?1"),
                params![id, archived, pinned],
            )?;
        }
        let detail = course_detail(&transaction, id)?;
        transaction.commit()?;
        Ok(detail)
    }

    pub fn delete_course(&self, id: &str) -> Result<()> {
        self.connect()?
            .execute("DELETE FROM courses WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn list_lesson_cues(
        &self,
        course_id: &str,
        lesson_id: &str,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<LessonCue>> {
        if !(1..=100).contains(&limit) {
            return Err("Request between 1 and 100 caption cues per page.".into());
        }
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

        let mut statement = transaction.prepare(
            "SELECT start_ms, end_ms, text FROM evidence_cues
             WHERE source_id = ?1 AND start_ms < ?2 AND end_ms > ?3
             ORDER BY start_ms, position LIMIT ?4 OFFSET ?5",
        )?;
        let cues = statement
            .query_map(params![source_id, end_ms, start_ms, limit, offset], |row| {
                Ok(LessonCue {
                    start_seconds: seconds(row.get(0)?),
                    end_seconds: seconds(row.get(1)?),
                    text: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(cues)
    }
}

fn summary_row(row: &Row<'_>) -> rusqlite::Result<CourseSummary> {
    Ok(CourseSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        creator: row.get(2)?,
        video_id: row.get(3)?,
        course_minutes: row.get(4)?,
        lesson_count: row.get(5)?,
        completed_lessons: row.get(6)?,
        archived: row.get(7)?,
        pinned: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn course_detail(connection: &Connection, id: &str) -> Result<CourseDetail> {
    let (summary, youtube_url, has_captions) = connection
        .query_row(
            "SELECT c.id, c.title, c.creator, c.video_id, c.course_minutes, c.lesson_count,
                c.completed_lessons, c.archived, c.pinned, c.updated_at,
                s.youtube_url, s.caption_format IS NOT NULL
         FROM course_summary c JOIN source_videos s ON s.course_id = c.id WHERE c.id = ?1",
            [id],
            |row| Ok((summary_row(row)?, row.get(10)?, row.get(11)?)),
        )
        .optional()?
        .ok_or("That course is no longer in the local library.")?;
    let mut statement = connection.prepare(
        "SELECT l.id, l.title, l.start_ms, l.end_ms, coalesce(p.completed, 0)
         FROM lessons l LEFT JOIN progress p ON p.lesson_id = l.id
         WHERE l.course_id = ?1 ORDER BY l.position",
    )?;
    let lessons = statement
        .query_map([id], |row| {
            Ok(Lesson {
                id: row.get(0)?,
                title: row.get(1)?,
                start_seconds: seconds(row.get(2)?),
                end_seconds: seconds(row.get(3)?),
                completed: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(CourseDetail {
        summary,
        youtube_url,
        lessons,
        has_captions,
    })
}

fn label<'a>(value: &'a str, name: &str) -> Result<&'a str> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_LABEL_LENGTH
        || trimmed.chars().any(char::is_control)
    {
        return Err(format!("Enter {name} using 1 to {MAX_LABEL_LENGTH} characters.").into());
    }
    Ok(trimmed)
}

fn validate_chapters(chapters: &[ChapterInput]) -> Result<Vec<(String, i64, i64)>> {
    if chapters.is_empty() {
        return Err("Add at least one lesson with start and end times.".into());
    }
    let mut end_of_previous = 0;
    let mut valid = Vec::with_capacity(chapters.len());
    for (index, chapter) in chapters.iter().enumerate() {
        let title = label(&chapter.title, "a lesson title")?;
        let start_ms = milliseconds(chapter.start_seconds);
        let end_ms = milliseconds(chapter.end_seconds);
        match (start_ms, end_ms) {
            (Some(start), Some(end)) if end > start && start >= end_of_previous => {
                valid.push((title.to_owned(), start, end));
                end_of_previous = end;
            }
            _ => {
                return Err(format!(
                    "Check lesson {}. Each lesson must end after it starts. Order lessons without overlaps.",
                    index + 1
                )
                .into());
            }
        }
    }
    Ok(valid)
}

fn milliseconds(seconds: f64) -> Option<i64> {
    let value = (seconds * 1_000.0).round();
    (seconds >= 0.0 && value <= MAX_TIMESTAMP_MS as f64).then_some(value as i64)
}

fn seconds(milliseconds: i64) -> f64 {
    milliseconds as f64 / 1_000.0
}

pub(crate) fn youtube_video_id(input: &str) -> Result<String> {
    let invalid = "Enter a valid YouTube watch or Shorts URL.";
    let playlist = "Open the playlist in YouTube and select a video to import.";
    let url = Url::parse(input.trim()).map_err(|_| invalid)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(invalid.into());
    }
    let path = url.path();
    let valid_host = matches!(
        url.host_str(),
        Some("youtube.com" | "www.youtube.com" | "m.youtube.com")
    );
    let id = if valid_host && path == "/watch" {
        let mut ids = url
            .query_pairs()
            .filter(|(key, _)| key == "v")
            .map(|(_, value)| value);
        let first = ids.next();
        if ids.next().is_some() {
            return Err(invalid.into());
        }
        if first.is_none()
            && url
                .query_pairs()
                .any(|(key, value)| key == "list" && !value.is_empty())
        {
            return Err(playlist.into());
        }
        first.ok_or(invalid)?.into_owned()
    } else if valid_host && path == "/playlist" {
        return Err(playlist.into());
    } else if valid_host && path.starts_with("/shorts/") {
        path.strip_prefix("/shorts/").ok_or(invalid)?.to_owned()
    } else if url.host_str() == Some("youtu.be") {
        path.strip_prefix('/').ok_or(invalid)?.to_owned()
    } else {
        return Err(invalid.into());
    };
    if id.len() != 11
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(invalid.into());
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::io::{Seek, Write};

    const PROJECT: &str = "https://abcdefghijklmnopqrst.supabase.co";
    const USER: &str = "c62387f8-0f20-4c17-abe1-72e6ca677aa6";

    fn course() -> CourseInput {
        CourseInput {
            title: String::from("Captioned course"),
            creator: String::from("The creator"),
            youtube_url: String::from("https://youtu.be/M7lc1UVf-VE?si=example"),
            chapters: vec![
                ChapterInput {
                    title: String::from("First"),
                    start_seconds: 0.0,
                    end_seconds: 1.5,
                },
                ChapterInput {
                    title: String::from("Second"),
                    start_seconds: 1.5,
                    end_seconds: 6.0,
                },
            ],
            plan_from_captions: false,
            caption_path: None,
        }
    }

    fn captions(contents: &str) -> CaptionFile {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(contents.as_bytes()).unwrap();
        file.rewind().unwrap();
        CaptionFile {
            file,
            format: Format::Vtt,
        }
    }

    fn boundary_captions() -> CaptionFile {
        captions(
            "WEBVTT\n\nfirst\n00:00.000 --> 00:00.500\nIntro\n\nboundary\n00:01.000 --> 00:02.000\nBoundary\n\nlast\n00:02.000 --> 00:03.000\nSecond\n",
        )
    }

    fn draft(evidence_id: Value) -> Value {
        json!({
            "title": "Generated lesson",
            "summary": "Introduce the subject.",
            "objectives": ["Describe the subject."],
            "sections": [{"heading": "Introduction", "body": "Lesson text.", "evidenceIds": [evidence_id]}],
        })
    }

    fn snapshot(job_id: &str, status: &str, attempts: u8, result: Value) -> Value {
        json!({
            "id": job_id, "status": status, "attempts": attempts, "retryAt": null, "result": result
        })
    }

    #[test]
    fn planned_chapters_keep_crossing_cue_ids_and_resume_the_first_draft_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let mut input = course();
        input.chapters.clear();
        input.plan_from_captions = true;
        let track = captions(concat!(
            "WEBVTT\n\nfirst\n00:00.000 --> 00:03.000\nOpening\n\n",
            "crossing\n09:59.000 --> 10:03.000\nBoundary\n\n",
            "last\n21:00.000 --> 21:02.000\nClosing\n",
        ));
        let detail = library.create_course(input, Some(track)).unwrap();
        assert_eq!(
            detail
                .lessons
                .iter()
                .map(|lesson| (lesson.start_seconds, lesson.end_seconds))
                .collect::<Vec<_>>(),
            [(0.0, 600.0), (600.0, 603.0), (1260.0, 1262.0)]
        );
        let course_id = &detail.summary.id;
        let first = &detail.lessons[0].id;
        let second = &detail.lessons[1].id;
        let left = library.generation_input(course_id, first).unwrap();
        let right = library.generation_input(course_id, second).unwrap();
        assert_eq!(left["cues"][1]["id"], right["cues"][0]["id"]);
        assert_eq!(left["cues"][1]["endMs"], 600_000);
        assert_eq!(right["cues"][0]["startMs"], 600_000);
        let original_id: String = library
            .connect()
            .unwrap()
            .query_row(
                "SELECT original_cue_id FROM evidence_cues WHERE position = 2",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(original_id, "crossing");

        let checkpoint = library
            .prepare_generation_checkpoint(course_id, first, PROJECT, USER)
            .unwrap();
        let job = Uuid::new_v4().to_string();
        let mut paused = snapshot(&job, "paused_quota", 1, Value::Null);
        paused["retryAt"] = json!("2026-12-15T00:00:00.000Z");
        library
            .save_generation_checkpoint(
                course_id,
                first,
                PROJECT,
                USER,
                &checkpoint.idempotency_key,
                &paused,
            )
            .unwrap();
        drop(library);

        let library = Library::initialize(path.clone()).unwrap();
        assert_eq!(library.get_course(course_id).unwrap().lessons[0].id, *first);
        let resumed = library
            .prepare_generation_checkpoint(course_id, first, PROJECT, USER)
            .unwrap();
        assert_eq!(resumed.idempotency_key, checkpoint.idempotency_key);
        assert_eq!(resumed.job_id.as_deref(), Some(job.as_str()));
        assert!(library
            .load_generation_checkpoint(course_id, second, PROJECT, USER)
            .unwrap()
            .is_none());
        let result = draft(left["cues"][1]["id"].clone());
        library
            .save_generation_checkpoint(
                course_id,
                first,
                PROJECT,
                USER,
                &checkpoint.idempotency_key,
                &snapshot(&job, "ready", 2, result.clone()),
            )
            .unwrap();
        drop(library);
        assert_eq!(
            Library::initialize(path)
                .unwrap()
                .latest_generation_draft(course_id, first)
                .unwrap(),
            Some(result)
        );
    }

    #[test]
    fn automatic_planning_splits_escaped_text_budgets_and_rejects_an_indivisible_overlap() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite3")).unwrap();
        let mut input = course();
        input.chapters.clear();
        input.plan_from_captions = true;
        let text = "\\\"".repeat(2_000);
        let mut dense = String::from("WEBVTT\n\n");
        for i in 0..12 {
            dense.push_str(&format!(
                "00:{i:02}.000 --> 00:{:02}.000\n{text}\n\n",
                i + 1
            ));
        }
        let detail = library
            .create_course(input, Some(captions(&dense)))
            .unwrap();
        assert!(detail.lessons.len() > 1);
        for lesson in detail.lessons {
            assert!(library
                .generation_input(&detail.summary.id, &lesson.id)
                .is_ok());
        }

        let mut input = course();
        input.chapters.clear();
        input.plan_from_captions = true;
        let same_time = format!(
            "WEBVTT\n\n{}",
            format!("00:00.000 --> 00:01.000\n{text}\n\n").repeat(12)
        );
        let error = library
            .create_course(input, Some(captions(&same_time)))
            .unwrap_err();
        assert!(error.to_string().contains("overlap at one timestamp"));
        assert_eq!(library.list_courses().unwrap().len(), 1);
    }

    #[test]
    fn migrates_version_one_without_losing_the_existing_library() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let existing = Library { path: path.clone() };
        let connection = existing.connect().unwrap();
        connection
            .execute_batch(include_str!("../migrations/001_local_library.sql"))
            .unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        drop(connection);
        let course = existing
            .create_course(course(), Some(boundary_captions()))
            .unwrap();
        let id = &course.summary.id;
        let lesson = &course.lessons[0].id;
        existing.set_lesson_completed(id, lesson, true).unwrap();

        let migrated = Library::initialize(path.clone()).unwrap();
        let detail = migrated.get_course(id).unwrap();
        assert!(detail.has_captions && detail.lessons[0].completed);
        assert_eq!(
            migrated.list_lesson_cues(id, lesson, 0, 50).unwrap().len(),
            2
        );
        let checkpoint = migrated
            .prepare_generation_checkpoint(id, lesson, PROJECT, USER)
            .unwrap();
        assert_eq!(
            Library::initialize(path)
                .unwrap()
                .load_generation_checkpoint(id, lesson, PROJECT, USER)
                .unwrap(),
            Some(checkpoint)
        );
    }

    #[test]
    fn migrates_version_two_and_preserves_each_checkpoints_request_format() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let existing = Library { path: path.clone() };
        let connection = existing.connect().unwrap();
        connection
            .execute_batch(include_str!("../migrations/001_local_library.sql"))
            .unwrap();
        connection
            .execute_batch(include_str!("../migrations/002_generation_checkpoints.sql"))
            .unwrap();
        connection.pragma_update(None, "user_version", 2).unwrap();
        let detail = existing
            .create_course(course(), Some(boundary_captions()))
            .unwrap();
        let id = &detail.summary.id;
        let first = &detail.lessons[0].id;
        let second = &detail.lessons[1].id;
        let legacy_key = Uuid::new_v4().to_string();
        connection
            .execute(
                "INSERT INTO generation_checkpoints
                    (lesson_id, project, user_id, idempotency_key, updated_at)
                 VALUES (?1, ?2, ?3, ?4, '2026-01-01T00:00:00Z')",
                params![first, PROJECT, USER, legacy_key],
            )
            .unwrap();
        drop(connection);

        let migrated = Library::initialize(path.clone()).unwrap();
        let legacy = migrated
            .prepare_generation_checkpoint_with_context(id, first, PROJECT, USER, true)
            .unwrap();
        assert_eq!(legacy.idempotency_key, legacy_key);
        assert!(!legacy.include_context);
        let contextual = migrated
            .prepare_generation_checkpoint_with_context(id, second, PROJECT, USER, true)
            .unwrap();
        assert!(contextual.include_context);
        drop(migrated);

        let reopened = Library::initialize(path).unwrap();
        assert_eq!(
            reopened
                .prepare_generation_checkpoint(id, second, PROJECT, USER)
                .unwrap(),
            contextual
        );
        let job = Uuid::new_v4().to_string();
        reopened
            .save_generation_checkpoint(
                id,
                second,
                PROJECT,
                USER,
                &contextual.idempotency_key,
                &snapshot(&job, "cancelled", 0, Value::Null),
            )
            .unwrap();
        let replacement = reopened
            .prepare_generation_checkpoint(id, second, PROJECT, USER)
            .unwrap();
        assert_ne!(replacement.idempotency_key, contextual.idempotency_key);
        assert!(!replacement.include_context);
    }

    #[test]
    fn chapter_context_reads_only_contiguous_neighbors_and_cannot_supply_citations() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite3")).unwrap();
        let mut input = course();
        input.chapters = [(55.0, 100.0), (100.0, 150.0), (150.0, 175.0)]
            .into_iter()
            .map(|(start_seconds, end_seconds)| ChapterInput {
                title: "Chapter".to_owned(),
                start_seconds,
                end_seconds,
            })
            .collect();
        let track = "WEBVTT\n\n00:54.000 --> 00:58.000\nToo early\n\n01:09.000 --> 01:11.000\nClipped before\n\n01:15.000 --> 01:16.000\nEarlier\n\n01:30.000 --> 01:31.000\nRecent\n\n01:39.000 --> 01:41.000\nCrosses the start\n\n01:41.000 --> 01:50.000\nCore\n\n02:29.000 --> 02:31.000\nCrosses the end\n\n02:31.000 --> 02:32.000\nNearby\n\n02:40.000 --> 02:41.000\nLater\n\n02:54.000 --> 02:56.000\nClipped after\n\n02:56.000 --> 02:59.000\nOutside neighbor\n";
        let detail = library.create_course(input, Some(captions(track))).unwrap();
        let course_id = &detail.summary.id;
        let lesson_id = &detail.lessons[1].id;
        let plain = library.generation_input(course_id, lesson_id).unwrap();
        let contextual = library
            .contextual_generation_input(course_id, lesson_id)
            .unwrap();
        assert!(plain.get("context").is_none());
        assert_eq!(plain["cues"], contextual["cues"]);
        let texts = |side: &str| {
            contextual["context"][side]
                .as_array()
                .unwrap()
                .iter()
                .map(|cue| cue["text"].as_str().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(texts("before"), ["Clipped before", "Earlier", "Recent"]);
        assert_eq!(texts("after"), ["Nearby", "Later", "Clipped after"]);
        assert_eq!(contextual["context"]["before"][0]["startMs"], 70_000);
        assert_eq!(contextual["context"]["after"][2]["endMs"], 175_000);

        let checkpoint = library
            .prepare_generation_checkpoint_with_context(course_id, lesson_id, PROJECT, USER, true)
            .unwrap();
        let job = Uuid::new_v4().to_string();
        let context_id = contextual["context"]["before"][0]["id"].clone();
        assert!(library
            .save_generation_checkpoint(
                course_id,
                lesson_id,
                PROJECT,
                USER,
                &checkpoint.idempotency_key,
                &snapshot(&job, "ready", 1, draft(context_id)),
            )
            .is_err());
        library
            .save_generation_checkpoint(
                course_id,
                lesson_id,
                PROJECT,
                USER,
                &checkpoint.idempotency_key,
                &snapshot(&job, "ready", 1, draft(plain["cues"][0]["id"].clone())),
            )
            .unwrap();

        // A chapter that starts after a gap is never shared as context.
        library
            .connect()
            .unwrap()
            .execute(
                "UPDATE lessons SET start_ms = 151000 WHERE id = ?1",
                [&detail.lessons[2].id],
            )
            .unwrap();
        let with_gap = library
            .contextual_generation_input(course_id, lesson_id)
            .unwrap();
        assert_eq!(with_gap["context"]["after"], json!([]));
        assert_eq!(with_gap["cues"], plain["cues"]);
    }

    #[test]
    fn chapter_context_respects_both_byte_caps_without_trimming_evidence() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite3")).unwrap();
        for dense in [false, true] {
            let mut input = course();
            input.chapters = [(0.0, 10.0), (10.0, 20.0), (20.0, 30.0)]
                .into_iter()
                .map(|(start_seconds, end_seconds)| ChapterInput {
                    title: "Chapter".to_owned(),
                    start_seconds,
                    end_seconds,
                })
                .collect();
            let mut track = format!(
                "WEBVTT\n\n00:09.000 --> 00:10.000\n{}\n\n",
                "b".repeat(1_800)
            );
            if dense {
                let cue = format!("00:10.000 --> 00:11.000\n{}\n\n", "\"".repeat(4_000));
                track.push_str(&cue.repeat(6));
            } else {
                track.push_str("00:10.000 --> 00:11.000\nCore\n\n");
            }
            track.push_str(&format!("00:20.000 --> 00:21.000\n{}\n", "a".repeat(1_800)));
            let detail = library
                .create_course(input, Some(captions(&track)))
                .unwrap();
            let id = &detail.summary.id;
            let lesson = &detail.lessons[1].id;
            let plain = library.generation_input(id, lesson).unwrap();
            let contextual = library.contextual_generation_input(id, lesson).unwrap();
            assert_eq!(plain["cues"], contextual["cues"]);
            assert!(contextual.to_string().len() <= generation::MAX_EVIDENCE_BYTES);
            if dense {
                assert_eq!(contextual, plain);
            } else {
                assert!(contextual["context"].to_string().len() <= 3_072);
                assert_eq!(contextual["context"]["before"].as_array().unwrap().len(), 1);
                assert_eq!(contextual["context"]["after"], json!([]));
            }
        }
    }

    #[test]
    fn generation_input_clips_cues_and_rejects_empty_or_oversized_segments() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite3")).unwrap();
        let detail = library
            .create_course(course(), Some(boundary_captions()))
            .unwrap();
        let id = &detail.summary.id;
        let first = library.generation_input(id, &detail.lessons[0].id).unwrap();
        let second = library.generation_input(id, &detail.lessons[1].id).unwrap();
        assert_eq!(
            first["source"],
            json!({"videoId": "M7lc1UVf-VE", "title": "Captioned course", "creator": "The creator",
                   "startMs": 0, "endMs": 1500})
        );
        assert_eq!(first["cues"][1]["id"], second["cues"][0]["id"]);
        assert_eq!(first["cues"][1]["startMs"], 1000);
        assert_eq!(first["cues"][1]["endMs"], 1500);
        assert_eq!(second["cues"][0]["startMs"], 1500);
        assert_eq!(second["cues"][0]["endMs"], 2000);
        assert_eq!(first["cues"][1]["text"], "Boundary");
        let requested = [
            first["cues"][1]["id"].as_str().unwrap().to_owned(),
            first["cues"][0]["id"].as_str().unwrap().to_owned(),
            format!("{}:1", Uuid::new_v4()),
        ];
        assert_eq!(
            library
                .draft_citations(id, &detail.lessons[1].id, &requested)
                .unwrap(),
            vec![second["cues"][0].clone()]
        );
        assert!(library
            .draft_citations("different course", &detail.lessons[0].id, &requested)
            .is_err());
        assert!(library
            .generation_input("different course", &detail.lessons[0].id)
            .is_err());

        let empty = library.create_course(course(), None).unwrap();
        assert!(library
            .generation_input(&empty.summary.id, &empty.lessons[0].id)
            .is_err());
        let mut long_enough = course();
        long_enough.chapters[1].end_seconds = 1202.0;
        let long_enough = library
            .create_course(long_enough, Some(boundary_captions()))
            .unwrap();
        assert!(library
            .generation_input(&long_enough.summary.id, &long_enough.lessons[1].id)
            .is_err());

        let cue = format!("00:00.000 --> 00:01.000\n{}\n\n", "x".repeat(4096));
        let dense = format!("WEBVTT\n\n{}", cue.repeat(13));
        let detail = library
            .create_course(course(), Some(captions(&dense)))
            .unwrap();
        let error = library
            .generation_input(&detail.summary.id, &detail.lessons[0].id)
            .unwrap_err();
        assert!(error.to_string().contains("48 KiB"));
    }

    #[test]
    fn reuses_keys_across_restart_and_keeps_a_validated_draft_after_stale_responses() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let detail = library
            .create_course(course(), Some(boundary_captions()))
            .unwrap();
        let id = &detail.summary.id;
        let lesson = &detail.lessons[0].id;
        let prepared = library
            .prepare_generation_checkpoint(id, lesson, PROJECT, USER)
            .unwrap();
        assert!(prepared.job_id.is_none());
        drop(library);

        let library = Library::initialize(path.clone()).unwrap();
        let project_url = format!("{PROJECT}/");
        assert_eq!(
            library
                .prepare_generation_checkpoint(id, lesson, &project_url, USER)
                .unwrap(),
            prepared
        );
        assert!(library
            .load_generation_checkpoint(id, lesson, PROJECT, &Uuid::new_v4().to_string())
            .unwrap()
            .is_none());
        let job = Uuid::new_v4().to_string();
        let input = library.generation_input(id, lesson).unwrap();
        let result = draft(input["cues"][0]["id"].clone());
        for update in [
            snapshot(&job, "generating", 1, Value::Null),
            snapshot(&job, "ready", 1, result.clone()),
            snapshot(&job, "queued", 0, Value::Null),
            snapshot(&job, "cancelled", 1, Value::Null),
        ] {
            library
                .save_generation_checkpoint(
                    id,
                    lesson,
                    PROJECT,
                    USER,
                    &prepared.idempotency_key,
                    &update,
                )
                .unwrap();
        }
        let ready = library
            .prepare_generation_checkpoint(id, lesson, PROJECT, USER)
            .unwrap();
        assert_eq!(ready.idempotency_key, prepared.idempotency_key);
        assert_eq!(ready.job_id.as_deref(), Some(job.as_str()));
        drop(library);

        let library = Library::initialize(path).unwrap();
        assert_eq!(
            library.latest_generation_draft(id, lesson).unwrap(),
            Some(result)
        );
        library.delete_course(id).unwrap();
        let count: u32 = library
            .connect()
            .unwrap()
            .query_row("SELECT count(*) FROM generation_checkpoints", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn terminal_failure_can_restart_without_reviving_a_cancelled_job() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite3")).unwrap();
        let detail = library
            .create_course(course(), Some(boundary_captions()))
            .unwrap();
        let id = &detail.summary.id;
        let lesson = &detail.lessons[0].id;
        let original = library
            .prepare_generation_checkpoint(id, lesson, PROJECT, USER)
            .unwrap();
        let original_job = Uuid::new_v4().to_string();
        let valid_input = library.generation_input(id, lesson).unwrap();
        let late = snapshot(
            &original_job,
            "ready",
            1,
            draft(valid_input["cues"][0]["id"].clone()),
        );
        library
            .save_generation_checkpoint(
                id,
                lesson,
                PROJECT,
                USER,
                &original.idempotency_key,
                &snapshot(&original_job, "cancelled", 1, Value::Null),
            )
            .unwrap();
        library
            .save_generation_checkpoint(id, lesson, PROJECT, USER, &original.idempotency_key, &late)
            .unwrap();
        let replacement = library
            .prepare_generation_checkpoint(id, lesson, PROJECT, USER)
            .unwrap();
        assert_ne!(replacement.idempotency_key, original.idempotency_key);
        library
            .save_generation_checkpoint(id, lesson, PROJECT, USER, &original.idempotency_key, &late)
            .unwrap();
        assert_eq!(
            library
                .load_generation_checkpoint(id, lesson, PROJECT, USER)
                .unwrap(),
            Some(replacement.clone())
        );

        let next_job = Uuid::new_v4().to_string();
        let invalid = snapshot(&next_job, "ready", 1, draft(json!("invented-cue")));
        assert!(library
            .save_generation_checkpoint(
                id,
                lesson,
                PROJECT,
                USER,
                &replacement.idempotency_key,
                &invalid
            )
            .is_err());
        assert!(library
            .latest_generation_draft(id, lesson)
            .unwrap()
            .is_none());
    }

    #[test]
    fn a_new_library_starts_empty_while_an_existing_library_keeps_its_courses() {
        let existing_profile = tempfile::tempdir().unwrap();
        let existing_path = existing_profile.path().join("library.sqlite3");
        let existing = Library::initialize(existing_path.clone()).unwrap();
        let saved_id = existing.create_course(course(), None).unwrap().summary.id;
        drop(existing);

        let fresh_profile = tempfile::tempdir().unwrap();
        let fresh = Library::initialize(fresh_profile.path().join("library.sqlite3")).unwrap();
        assert!(fresh.list_courses().unwrap().is_empty());

        let reopened = Library::initialize(existing_path).unwrap();
        let courses = reopened.list_courses().unwrap();
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0].id, saved_id);
    }

    #[test]
    fn preserves_library_progress_and_cues_after_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("library.sqlite3");
        let library = Library::initialize(db_path.clone()).unwrap();
        let track = captions("WEBVTT\n\n00:00.000 --> 00:00.500\nIntro\n\n00:01.000 --> 00:02.000\nBoundary\n\n00:02.000 --> 00:03.000\nSecond\n");
        let course = library.create_course(course(), Some(track)).unwrap();
        let course_id = course.summary.id;
        let first = course.lessons[0].id.clone();
        let second = course.lessons[1].id.clone();

        assert_eq!(
            course.youtube_url,
            "https://www.youtube.com/watch?v=M7lc1UVf-VE"
        );
        assert_eq!(course.summary.creator, "The creator");
        assert_eq!(course.summary.course_minutes, 0.1);
        assert!(course.has_captions);
        assert_eq!(
            library.list_lesson_cues(&course_id, &first, 1, 1).unwrap()[0].text,
            "Boundary"
        );
        assert_eq!(
            library
                .list_lesson_cues(&course_id, &second, 0, 50)
                .unwrap()
                .len(),
            2
        );
        assert!(library
            .list_lesson_cues(&course_id, &second, 0, 101)
            .is_err());
        assert!(library
            .set_lesson_completed("different course", &first, true)
            .is_err());
        library
            .set_lesson_completed(&course_id, &first, true)
            .unwrap();
        library
            .update_course(&course_id, Some(true), Some(true))
            .unwrap();
        drop(library);

        let reopened = Library::initialize(db_path).unwrap();
        let summary = reopened.list_courses().unwrap().remove(0);
        assert_eq!(summary.completed_lessons, 1);
        assert!(summary.pinned && summary.archived);
        let detail = reopened.get_course(&course_id).unwrap();
        assert!(detail.lessons[0].completed);
        reopened
            .set_lesson_completed(&course_id, &first, false)
            .unwrap();
        assert_eq!(
            reopened
                .get_course(&course_id)
                .unwrap()
                .summary
                .completed_lessons,
            0
        );
        reopened.delete_course(&course_id).unwrap();
        assert!(reopened.list_courses().unwrap().is_empty());
        let connection = reopened.connect().unwrap();
        for table in ["lessons", "progress", "evidence_cues", "source_videos"] {
            let count: i64 = connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0);
        }
    }

    #[test]
    fn malformed_late_caption_does_not_publish_partial_course() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite3")).unwrap();
        let track = captions(
            "WEBVTT\n\n00:00.000 --> 00:01.000\nValid cue\n\n00:01.000 --> bad\nMalformed cue\n",
        );
        assert!(library.create_course(course(), Some(track)).is_err());
        assert!(library.list_courses().unwrap().is_empty());
        for table in ["courses", "source_videos", "lessons", "evidence_cues"] {
            let count: i64 = library
                .connect()
                .unwrap()
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0);
        }
        let detail = library.create_course(course(), None).unwrap();
        assert!(!detail.has_captions);
        assert!(library
            .list_lesson_cues(&detail.summary.id, &detail.lessons[0].id, 0, 50)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn accepts_canonical_watch_and_shorts_but_rejects_invalid_sources() {
        for url in [
            "https://youtube.com/watch?v=M7lc1UVf-VE&list=PLexample",
            "https://www.youtube.com/shorts/M7lc1UVf-VE",
            "https://youtu.be/M7lc1UVf-VE",
        ] {
            assert_eq!(youtube_video_id(url).unwrap(), "M7lc1UVf-VE");
        }
        for url in [
            "https://youtube.com.invalid/watch?v=M7lc1UVf-VE",
            "https://www.youtube.com@evil.test/watch?v=M7lc1UVf-VE",
            "https://someone@www.youtube.com/watch?v=M7lc1UVf-VE",
            "https://youtu.be/M7lc1UVf-VE/extra",
            "https://www.youtube.com/watch?v=M7lc1UVf-VE&v=DXUAyRRkI6k",
            "https://www.youtube.com:8443/watch?v=M7lc1UVf-VE",
            "http://www.youtube.com/watch?v=M7lc1UVf-VE",
        ] {
            assert!(youtube_video_id(url).is_err(), "accepted {url}");
        }
        let playlist_error = youtube_video_id("https://www.youtube.com/playlist?list=PLexample")
            .unwrap_err()
            .to_string();
        assert!(playlist_error.contains("select a video"));
    }

    #[test]
    fn rejects_invalid_lesson_ranges_and_checks_database_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let mut invalid = course();
        invalid.chapters[1].start_seconds = 1.0;
        assert!(library.create_course(invalid, None).is_err());
        assert!(library.list_courses().unwrap().is_empty());
        let connection = library.connect().unwrap();
        let mode: String = connection
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        connection
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        assert!(Library::initialize(path).is_err());
    }
}
