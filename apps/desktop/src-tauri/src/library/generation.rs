use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;
use uuid::Uuid;

use super::{youtube_video_id, GenerationCheckpoint, Library, Result, NOW};
use crate::transcript::MAX_TIMESTAMP_MS;

// Match the bounded Phase 2 input contract in the Gemini adapter.
pub(super) const MAX_SEGMENT_MS: i64 = 20 * 60_000;
pub(super) const MAX_CUE_COUNT: usize = 1_000;
pub(super) const MAX_CUE_BYTES: usize = 4_096;
pub(super) const MAX_EVIDENCE_BYTES: usize = 48 * 1_024;
const MISSING_LESSON: &str = "That lesson is no longer in this course.";
const INVALID_SNAPSHOT: &str = "The cloud returned an invalid generation checkpoint.";
const INVALID_DRAFT: &str =
    "The cloud draft could not be verified against the local caption evidence.";

struct Scope<'a> {
    course: &'a str,
    lesson: &'a str,
    project: String,
    user: String,
}

impl<'a> Scope<'a> {
    fn new(course: &'a str, lesson: &'a str, project: &str, user: &str) -> Result<Self> {
        let invalid = "Cloud generation requires a valid Supabase project and user.";
        let url = Url::parse(project).map_err(|_| invalid)?;
        let reference = url
            .host_str()
            .and_then(|host| host.strip_suffix(".supabase.co"));
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || !reference.is_some_and(|id| {
                id.len() == 20
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            })
        {
            return Err(invalid.into());
        }
        let user = Uuid::parse_str(user).map_err(|_| invalid)?.to_string();
        Ok(Self {
            course,
            lesson,
            project: url.origin().ascii_serialization(),
            user,
        })
    }
}

struct SavedCheckpoint {
    checkpoint: GenerationCheckpoint,
    status: String,
    attempts: u8,
    retry_day: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    id: String,
    status: String,
    attempts: u8,
    retry_at: Option<String>,
    result: Value,
}

impl Library {
    pub fn generation_input(&self, course_id: &str, lesson_id: &str) -> Result<Value> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        build_input(&transaction, course_id, lesson_id)
    }

    pub fn draft_citations(
        &self,
        course_id: &str,
        lesson_id: &str,
        evidence_ids: &[String],
    ) -> Result<Vec<Value>> {
        // At most five sections with up to eight references each.
        if evidence_ids.len() > 40 || evidence_ids.iter().any(|id| id.len() > 80) {
            return Err(INVALID_DRAFT.into());
        }
        let mut input = self.generation_input(course_id, lesson_id)?;
        let Value::Array(cues) = input["cues"].take() else {
            return Err(INVALID_DRAFT.into());
        };
        let requested: HashSet<_> = evidence_ids.iter().map(String::as_str).collect();
        Ok(cues
            .into_iter()
            .filter(|cue| cue["id"].as_str().is_some_and(|id| requested.contains(id)))
            .collect())
    }

    pub fn load_generation_checkpoint(
        &self,
        course_id: &str,
        lesson_id: &str,
        project: &str,
        user: &str,
    ) -> Result<Option<GenerationCheckpoint>> {
        let scope = Scope::new(course_id, lesson_id, project, user)?;
        Ok(saved_checkpoint(&self.connect()?, &scope)?.map(|saved| saved.checkpoint))
    }

    pub fn prepare_generation_checkpoint(
        &self,
        course_id: &str,
        lesson_id: &str,
        project: &str,
        user: &str,
    ) -> Result<GenerationCheckpoint> {
        let scope = Scope::new(course_id, lesson_id, project, user)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Persist the key before any network operation. Explicit Start alone
        // changes the key after a failure or cancellation.
        transaction.execute(
            &format!(
                "INSERT INTO generation_checkpoints
                    (lesson_id, project, user_id, idempotency_key, updated_at)
                 SELECT id, ?3, ?4, ?5, {NOW} FROM lessons WHERE id = ?1 AND course_id = ?2
                 ON CONFLICT (lesson_id, project, user_id) DO UPDATE SET
                    idempotency_key = excluded.idempotency_key, updated_at = excluded.updated_at,
                    job_id = NULL, status = 'queued', attempts = 0, retry_at = NULL, result = NULL
                 WHERE generation_checkpoints.status IN ('failed', 'cancelled')"
            ),
            params![
                scope.lesson,
                scope.course,
                scope.project,
                scope.user,
                Uuid::new_v4().to_string()
            ],
        )?;
        let saved = saved_checkpoint(&transaction, &scope)?.ok_or(MISSING_LESSON)?;
        transaction.commit()?;
        Ok(saved.checkpoint)
    }

    pub fn save_generation_checkpoint(
        &self,
        course_id: &str,
        lesson_id: &str,
        project: &str,
        user: &str,
        idempotency_key: &str,
        value: &Value,
    ) -> Result<()> {
        let scope = Scope::new(course_id, lesson_id, project, user)?;
        let key = Uuid::parse_str(idempotency_key)
            .map_err(|_| INVALID_SNAPSHOT)?
            .to_string();
        let snapshot = Snapshot::deserialize(value).map_err(|_| INVALID_SNAPSHOT)?;
        let job_id = Uuid::parse_str(&snapshot.id)
            .map_err(|_| INVALID_SNAPSHOT)?
            .to_string();
        if snapshot.attempts > 3
            || !matches!(
                snapshot.status.as_str(),
                "queued" | "generating" | "paused_quota" | "ready" | "failed" | "cancelled"
            )
            || (snapshot.status == "ready") != snapshot.result.is_object()
            || (snapshot.status != "ready" && !snapshot.result.is_null())
            || (snapshot.status == "paused_quota" && snapshot.retry_at.is_none())
            || (is_terminal(&snapshot.status) && snapshot.retry_at.is_some())
        {
            return Err(INVALID_SNAPSHOT.into());
        }

        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(saved) = saved_checkpoint(&transaction, &scope)? else {
            // A response can arrive after the course was removed locally.
            return Ok(());
        };
        if saved.checkpoint.idempotency_key != key
            || is_terminal(&saved.status)
            || snapshot.attempts < saved.attempts
        {
            return Ok(());
        }
        if saved
            .checkpoint
            .job_id
            .is_some_and(|existing| existing != job_id)
        {
            return Err(INVALID_SNAPSHOT.into());
        }

        if let Some(retry) = &snapshot.retry_at {
            if !retry.is_ascii() || !(20..=40).contains(&retry.len()) || &retry[10..11] != "T" {
                return Err(INVALID_SNAPSHOT.into());
            }
            let retry_day: Option<f64> =
                transaction.query_row("SELECT julianday(?1)", [retry], |row| row.get(0))?;
            if retry_day.is_none() {
                return Err(INVALID_SNAPSHOT.into());
            }
            if snapshot.attempts == saved.attempts && retry_day < saved.retry_day {
                return Ok(());
            }
        } else if snapshot.attempts == saved.attempts
            && saved.retry_day.is_some()
            && !is_terminal(&snapshot.status)
        {
            return Ok(());
        }

        let result = if snapshot.status == "ready" {
            let input = build_input(&transaction, course_id, lesson_id)?;
            verify_draft(&snapshot.result, &input)?;
            Some(snapshot.result.to_string())
        } else {
            None
        };
        transaction.execute(
            &format!(
                "UPDATE generation_checkpoints SET
                    job_id = ?4, status = ?5, attempts = ?6, retry_at = ?7,
                    result = ?8, updated_at = {NOW}
                 WHERE lesson_id = ?1 AND project = ?2 AND user_id = ?3"
            ),
            params![
                scope.lesson,
                scope.project,
                scope.user,
                job_id,
                snapshot.status,
                snapshot.attempts,
                snapshot.retry_at,
                result
            ],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn latest_generation_draft(
        &self,
        course_id: &str,
        lesson_id: &str,
    ) -> Result<Option<Value>> {
        let result: Option<String> = self
            .connect()?
            .query_row(
                "SELECT c.result FROM generation_checkpoints c
                 JOIN lessons l ON l.id = c.lesson_id
                 WHERE l.id = ?1 AND l.course_id = ?2 AND c.status = 'ready'
                 ORDER BY c.updated_at DESC, c.rowid DESC LIMIT 1",
                params![lesson_id, course_id],
                |row| row.get(0),
            )
            .optional()?;
        result
            .map(|draft| serde_json::from_str(&draft).map_err(|_| INVALID_DRAFT.into()))
            .transpose()
    }
}

fn saved_checkpoint(connection: &Connection, scope: &Scope<'_>) -> Result<Option<SavedCheckpoint>> {
    Ok(connection
        .query_row(
            "SELECT c.idempotency_key, c.job_id, c.status, c.attempts, julianday(c.retry_at)
             FROM generation_checkpoints c JOIN lessons l ON l.id = c.lesson_id
             WHERE l.id = ?1 AND l.course_id = ?2 AND c.project = ?3 AND c.user_id = ?4",
            params![scope.lesson, scope.course, scope.project, scope.user],
            |row| {
                Ok(SavedCheckpoint {
                    checkpoint: GenerationCheckpoint {
                        idempotency_key: row.get(0)?,
                        job_id: row.get(1)?,
                    },
                    status: row.get(2)?,
                    attempts: row.get(3)?,
                    retry_day: row.get(4)?,
                })
            },
        )
        .optional()?)
}

fn is_terminal(status: &str) -> bool {
    matches!(status, "ready" | "failed" | "cancelled")
}

fn build_input(connection: &Connection, course_id: &str, lesson_id: &str) -> Result<Value> {
    let (source_id, video_url, title, creator, start_ms, end_ms): (
        String,
        String,
        String,
        String,
        i64,
        i64,
    ) = connection
        .query_row(
            "SELECT s.id, s.youtube_url, c.title, s.creator, l.start_ms, l.end_ms
             FROM lessons l JOIN courses c ON c.id = l.course_id
             JOIN source_videos s ON s.course_id = c.id
             WHERE c.id = ?1 AND l.id = ?2",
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
        .ok_or(MISSING_LESSON)?;
    if start_ms < 0
        || end_ms <= start_ms
        || end_ms > MAX_TIMESTAMP_MS
        || end_ms - start_ms > MAX_SEGMENT_MS
    {
        return Err("Cloud generation currently supports lesson segments up to 20 minutes.".into());
    }

    let title =
        evidence_text(&title, 240).ok_or("The course title exceeds the generation text limits.")?;
    let creator = evidence_text(&creator, 240)
        .ok_or("The creator name exceeds the generation text limits.")?;
    let video_id = youtube_video_id(&video_url)?;
    let source_uuid = Uuid::parse_str(&source_id)
        .map_err(|_| "That source has an invalid caption identifier.")?;
    let mut input = json!({
        "consent": true,
        "source": { "videoId": video_id, "title": title, "creator": creator,
                    "startMs": start_ms, "endMs": end_ms },
        "cues": [],
    });
    let mut total_bytes = input.to_string().len();
    let mut statement = connection.prepare(
        "SELECT position, start_ms, end_ms, text FROM evidence_cues
         WHERE source_id = ?1 AND start_ms < ?2 AND end_ms > ?3
         ORDER BY start_ms, position LIMIT ?4",
    )?;
    let mut rows = statement.query(params![source_id, end_ms, start_ms, MAX_CUE_COUNT + 1])?;
    let mut cues = Vec::new();
    while let Some(row) = rows.next()? {
        if cues.len() == MAX_CUE_COUNT {
            return Err(
                "This segment exceeds 1,000 caption cues. Select a shorter segment.".into(),
            );
        }
        let position: i64 = row.get(0)?;
        let cue_start = row.get::<_, i64>(1)?.max(start_ms);
        let cue_end = row.get::<_, i64>(2)?.min(end_ms);
        let cue_text: String = row.get(3)?;
        let text = evidence_text(&cue_text, MAX_CUE_BYTES)
            .ok_or("This segment contains a caption that exceeds the generation text limits.")?;
        let cue = json!({
            "id": format!("{source_uuid}:{position}"),
            "startMs": cue_start,
            "endMs": cue_end,
            "text": text,
        });
        total_bytes += cue.to_string().len() + usize::from(!cues.is_empty());
        if total_bytes > MAX_EVIDENCE_BYTES {
            return Err(
                "This segment exceeds 48 KiB of caption evidence. Select a shorter segment.".into(),
            );
        }
        cues.push(cue);
    }
    if cues.is_empty() {
        return Err("No imported caption cues overlap this lesson.".into());
    }
    input["cues"] = Value::Array(cues);
    Ok(input)
}

pub(super) fn evidence_text(value: &str, max_bytes: usize) -> Option<&str> {
    let text = value.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    (!text.is_empty()
        && text.len() <= max_bytes
        && !text
            .bytes()
            .any(|byte| byte == 0x7f || (byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r'))))
    .then_some(text)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    title: String,
    objectives: Vec<String>,
    summary: String,
    sections: Vec<Section>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Section {
    heading: String,
    body: String,
    evidence_ids: Vec<String>,
}

fn verify_draft(result: &Value, input: &Value) -> Result<()> {
    let draft = Draft::deserialize(result).map_err(|_| INVALID_DRAFT)?;
    let evidence: HashSet<_> = input["cues"]
        .as_array()
        .ok_or(INVALID_DRAFT)?
        .iter()
        .filter_map(|cue| cue["id"].as_str())
        .collect();
    if evidence_text(&draft.title, 240).is_none()
        || evidence_text(&draft.summary, 1_800).is_none()
        || !(1..=5).contains(&draft.objectives.len())
        || !(1..=5).contains(&draft.sections.len())
        || !draft
            .objectives
            .iter()
            .all(|objective| evidence_text(objective, 480).is_some())
    {
        return Err(INVALID_DRAFT.into());
    }
    for section in draft.sections {
        let mut seen = HashSet::new();
        if evidence_text(&section.heading, 240).is_none()
            || evidence_text(&section.body, 3_000).is_none()
            || !(1..=8).contains(&section.evidence_ids.len())
            || !section
                .evidence_ids
                .iter()
                .all(|id| evidence.contains(id.as_str()) && seen.insert(id))
        {
            return Err(INVALID_DRAFT.into());
        }
    }
    Ok(())
}
