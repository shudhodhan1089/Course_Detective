use std::fmt;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

use crate::transcript::{self, Format, MAX_TIMESTAMP_MS};

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
const SCHEMA_VERSION: i64 = 1;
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
        match version {
            0 => {
                transaction.execute_batch(include_str!("../migrations/001_local_library.sql"))?;
                transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            SCHEMA_VERSION => {}
            _ => return Err("This library requires a newer version of CousreDetective.".into()),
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
        let chapters = validate_chapters(&input.chapters)?;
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

        if let Some(track) = captions {
            let mut insert = transaction.prepare(
                "INSERT INTO evidence_cues (source_id, position, original_cue_id, start_ms, end_ms, text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            let mut position = 0_i64;
            transcript::parse(BufReader::new(track.file), track.format, |cue| {
                position += 1;
                insert.execute(params![
                    source_id,
                    position,
                    cue.original_id,
                    cue.start_ms,
                    cue.end_ms,
                    cue.text
                ])?;
                Ok::<(), LibraryError>(())
            })?;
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

fn validate_chapters(chapters: &[ChapterInput]) -> Result<Vec<(&str, i64, i64)>> {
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
                valid.push((title, start, end));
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

fn youtube_video_id(input: &str) -> Result<String> {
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
    use std::io::{Seek, Write};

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
