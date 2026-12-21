use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;
use uuid::Uuid;

use super::quizzes::{validate_quiz, QuizQuestion};
use super::video_study::video_generation_input;
use super::{youtube_video_id, GenerationCheckpoint, Library, Result, NOW};
use crate::transcript::MAX_TIMESTAMP_MS;

// Match the bounded Phase 2 input contract in the Gemini adapter.
pub(super) const MAX_SEGMENT_MS: i64 = 20 * 60_000;
pub(super) const MAX_CUE_COUNT: usize = 1_000;
pub(super) const MAX_CUE_BYTES: usize = 4_096;
pub(crate) const MAX_EVIDENCE_BYTES: usize = 48 * 1_024;
const MAX_CONTEXT_MS: i64 = 30_000;
const MAX_CONTEXT_CUES_PER_SIDE: usize = 3;
const MAX_CONTEXT_ROWS_PER_SIDE: usize = 32;
const MAX_CONTEXT_BYTES: usize = 3_072;
const MISSING_LESSON: &str = "That lesson is no longer in this course.";
const INVALID_SNAPSHOT: &str = "The cloud returned an invalid generation checkpoint.";
const INVALID_DRAFT: &str =
    "The cloud draft could not be verified against the local source evidence.";

struct Scope<'a> {
    course: &'a str,
    lesson: &'a str,
    project: String,
    user: String,
}

impl<'a> Scope<'a> {
    fn new(course: &'a str, lesson: &'a str, project: &str, user: &str) -> Result<Self> {
        let (project, user) = generation_scope(project, user)?;
        Ok(Self {
            course,
            lesson,
            project,
            user,
        })
    }
}

pub(super) fn generation_scope(project: &str, user: &str) -> Result<(String, String)> {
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
    Ok((url.origin().ascii_serialization(), user))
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftLocation {
    pub course_id: String,
    pub lesson_id: String,
    course_title: String,
    lesson_title: String,
    #[serde(skip)]
    pub idempotency_key: String,
}

impl Library {
    pub fn draft_location(
        &self,
        job_id: &str,
        project: &str,
        user: &str,
    ) -> Result<Option<DraftLocation>> {
        Ok(self
            .connect()?
            .query_row(
                "SELECT c.id, l.id, c.title, l.title, x.idempotency_key
             FROM chapter_chunks x JOIN chapter_chunk_runs r ON r.id = x.run_id
             JOIN lessons l ON l.id = r.lesson_id JOIN courses c ON c.id = l.course_id
             WHERE x.job_id = ?1 AND r.project = ?2 AND r.user_id = ?3
             UNION ALL
             SELECT c.id, l.id, c.title, l.title, g.idempotency_key
             FROM generation_checkpoints g JOIN lessons l ON l.id = g.lesson_id
             JOIN courses c ON c.id = l.course_id
             WHERE g.job_id = ?1 AND g.project = ?2 AND g.user_id = ?3 LIMIT 1",
                params![job_id, project, user],
                |row| {
                    Ok(DraftLocation {
                        course_id: row.get(0)?,
                        lesson_id: row.get(1)?,
                        course_title: row.get(2)?,
                        lesson_title: row.get(3)?,
                        idempotency_key: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn generation_input(&self, course_id: &str, lesson_id: &str) -> Result<Value> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        build_input(&transaction, course_id, lesson_id, false)
    }

    pub fn contextual_generation_input(&self, course_id: &str, lesson_id: &str) -> Result<Value> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        build_input(&transaction, course_id, lesson_id, true)
    }

    pub fn draft_citations(
        &self,
        course_id: &str,
        lesson_id: &str,
        evidence_ids: &[String],
    ) -> Result<Vec<Value>> {
        let chunked = evidence_ids.iter().all(|id| id.starts_with("chunk:"));
        let limit = if chunked { 4_096 * 8 } else { 40 };
        if evidence_ids.len() > limit || evidence_ids.iter().any(|id| id.len() > 80) {
            return Err(INVALID_DRAFT.into());
        }
        if evidence_ids.is_empty() {
            return Ok(Vec::new());
        }
        if chunked {
            let db = self.connect()?;
            let belongs: bool = db.query_row(
                "SELECT EXISTS (SELECT 1 FROM lessons WHERE id = ?1 AND course_id = ?2)",
                params![lesson_id, course_id],
                |row| row.get(0),
            )?;
            if !belongs {
                return Err(MISSING_LESSON.into());
            }
            return evidence_ids
                .iter()
                .map(|id| chunk_citation(&db, lesson_id, id))
                .filter_map(|item| item.transpose())
                .collect();
        }
        let video = evidence_ids.iter().all(|id| id.starts_with("video:"));
        let mut input = if video {
            self.video_generation_input(course_id, lesson_id)?
        } else {
            self.generation_input(course_id, lesson_id)?
        };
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
        self.prepare_generation_checkpoint_with_context(course_id, lesson_id, project, user, false)
    }

    pub fn prepare_generation_checkpoint_with_context(
        &self,
        course_id: &str,
        lesson_id: &str,
        project: &str,
        user: &str,
        include_context: bool,
    ) -> Result<GenerationCheckpoint> {
        self.prepare_generation_checkpoint_with_features(
            course_id,
            lesson_id,
            project,
            user,
            include_context,
            false,
        )
    }

    pub fn prepare_generation_checkpoint_with_features(
        &self,
        course_id: &str,
        lesson_id: &str,
        project: &str,
        user: &str,
        include_context: bool,
        include_quiz: bool,
    ) -> Result<GenerationCheckpoint> {
        self.prepare_generation_checkpoint_for_input(
            course_id,
            lesson_id,
            project,
            user,
            (include_context, include_quiz, false),
        )
    }

    pub(crate) fn prepare_generation_checkpoint_for_input(
        &self,
        course_id: &str,
        lesson_id: &str,
        project: &str,
        user: &str,
        features: (bool, bool, bool),
    ) -> Result<GenerationCheckpoint> {
        let (include_context, include_quiz, video_evidence) = features;
        let scope = Scope::new(course_id, lesson_id, project, user)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Persist the format with the key before any network operation. An
        // ambiguous response must retry the same key with the same payload.
        transaction.execute(
            &format!(
                "INSERT INTO generation_checkpoints
                    (lesson_id, project, user_id, idempotency_key, updated_at, include_context, include_quiz, video_evidence)
                 SELECT id, ?3, ?4, ?5, {NOW}, ?6, ?7, ?8 FROM lessons WHERE id = ?1 AND course_id = ?2
                 ON CONFLICT (lesson_id, project, user_id) DO UPDATE SET
                    idempotency_key = excluded.idempotency_key, updated_at = excluded.updated_at,
                    include_context = excluded.include_context, include_quiz = excluded.include_quiz,
                    video_evidence = excluded.video_evidence,
                    job_id = NULL, status = 'queued', attempts = 0, retry_at = NULL, result = NULL
                 WHERE generation_checkpoints.status IN ('failed', 'cancelled')"
            ),
            params![
                scope.lesson,
                scope.course,
                scope.project,
                scope.user,
                Uuid::new_v4().to_string(),
                include_context,
                include_quiz,
                video_evidence,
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
            let input = if saved.checkpoint.video_evidence {
                video_generation_input(&transaction, course_id, lesson_id)?
            } else {
                build_input(&transaction, course_id, lesson_id, false)?
            };
            verify_draft(&snapshot.result, &input, saved.checkpoint.include_quiz)?;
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
            "SELECT c.idempotency_key, c.job_id, c.status, c.attempts, julianday(c.retry_at),
                    c.include_context, c.include_quiz, c.video_evidence
             FROM generation_checkpoints c JOIN lessons l ON l.id = c.lesson_id
             WHERE l.id = ?1 AND l.course_id = ?2 AND c.project = ?3 AND c.user_id = ?4",
            params![scope.lesson, scope.course, scope.project, scope.user],
            |row| {
                Ok(SavedCheckpoint {
                    checkpoint: GenerationCheckpoint {
                        idempotency_key: row.get(0)?,
                        job_id: row.get(1)?,
                        include_context: row.get(5)?,
                        include_quiz: row.get(6)?,
                        video_evidence: row.get(7)?,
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

pub(super) fn build_input(
    connection: &Connection,
    course_id: &str,
    lesson_id: &str,
    include_context: bool,
) -> Result<Value> {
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
    if include_context {
        let context_budget = MAX_CONTEXT_BYTES
            .min(MAX_EVIDENCE_BYTES.saturating_sub(total_bytes + ",\"context\":".len()));
        if let Some(context) = chapter_context(
            connection,
            course_id,
            lesson_id,
            &source_id,
            source_uuid,
            context_budget,
        )? {
            input["context"] = context;
        }
    }
    Ok(input)
}

fn chapter_context(
    connection: &Connection,
    course_id: &str,
    lesson_id: &str,
    source_id: &str,
    source_uuid: Uuid,
    budget: usize,
) -> Result<Option<Value>> {
    let empty_context_size = json!({"before": [], "after": []}).to_string().len();
    if budget <= empty_context_size {
        return Ok(None);
    }
    let (start, end, previous_start, next_end): (i64, i64, Option<i64>, Option<i64>) = connection
        .query_row(
        "SELECT l.start_ms, l.end_ms, previous.start_ms, following.end_ms
             FROM lessons l
             LEFT JOIN lessons previous ON previous.course_id = l.course_id
                AND previous.position = l.position - 1
                AND previous.end_ms = l.start_ms
             LEFT JOIN lessons following ON following.course_id = l.course_id
                AND following.position = l.position + 1
                AND following.start_ms = l.end_ms
             WHERE l.course_id = ?1 AND l.id = ?2",
        params![course_id, lesson_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let cue_budget = budget - empty_context_size;
    let before = if let Some(previous_start) = previous_start {
        context_candidates(
            connection,
            source_id,
            source_uuid,
            previous_start.max(start - MAX_CONTEXT_MS)..start,
            true,
            cue_budget,
        )?
    } else {
        Vec::new()
    };
    let after = if let Some(next_end) = next_end {
        context_candidates(
            connection,
            source_id,
            source_uuid,
            end..next_end.min(end + MAX_CONTEXT_MS),
            false,
            cue_budget,
        )?
    } else {
        Vec::new()
    };

    let mut before = before.into_iter();
    let mut after = after.into_iter();
    let mut retained_before = Vec::new();
    let mut retained_after = Vec::new();
    let mut remaining = cue_budget;
    // Consider the captions closest to each boundary first. Alternating sides
    // gives both neighbors a chance to supply context within the shared budget.
    for _ in 0..MAX_CONTEXT_CUES_PER_SIDE {
        for (candidate, retained) in [
            (before.next(), &mut retained_before),
            (after.next(), &mut retained_after),
        ] {
            if let Some((cue, bytes)) = candidate {
                let cost = bytes + usize::from(!retained.is_empty());
                if cost <= remaining {
                    retained.push(cue);
                    remaining -= cost;
                }
            }
        }
    }
    if retained_before.is_empty() && retained_after.is_empty() {
        return Ok(None);
    }
    retained_before.reverse();
    Ok(Some(
        json!({ "before": retained_before, "after": retained_after }),
    ))
}

fn context_candidates(
    connection: &Connection,
    source_id: &str,
    source_uuid: Uuid,
    window: std::ops::Range<i64>,
    before: bool,
    cue_budget: usize,
) -> Result<Vec<(Value, usize)>> {
    let side = if before {
        "AND end_ms <= ?3 ORDER BY start_ms DESC, position DESC"
    } else {
        "AND start_ms >= ?2 ORDER BY start_ms, position"
    };
    let mut statement = connection.prepare(&format!(
        "SELECT position, start_ms, end_ms, text FROM evidence_cues
         WHERE source_id = ?1 AND start_ms < ?3 AND end_ms > ?2 {side} LIMIT ?4"
    ))?;
    let mut rows = statement.query(params![
        source_id,
        window.start,
        window.end,
        MAX_CONTEXT_ROWS_PER_SIDE,
    ])?;
    let mut candidates = Vec::new();
    while candidates.len() < MAX_CONTEXT_CUES_PER_SIDE {
        let Some(row) = rows.next()? else { break };
        let raw: String = row.get(3)?;
        let Some(text) = evidence_text(&raw, MAX_CUE_BYTES) else {
            continue;
        };
        let position: i64 = row.get(0)?;
        let cue = json!({
            "id": format!("{source_uuid}:{position}"),
            "startMs": row.get::<_, i64>(1)?.max(window.start),
            "endMs": row.get::<_, i64>(2)?.min(window.end),
            "text": text,
        });
        let bytes = cue.to_string().len();
        if bytes <= cue_budget {
            candidates.push((cue, bytes));
        }
    }
    Ok(candidates)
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
    quiz: Option<Vec<QuizQuestion>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Section {
    heading: String,
    body: String,
    evidence_ids: Vec<String>,
}

pub(super) fn verify_draft(result: &Value, input: &Value, include_quiz: bool) -> Result<()> {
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
    let valid_quiz = if include_quiz {
        draft
            .quiz
            .as_deref()
            .is_some_and(|quiz| validate_quiz(quiz, &evidence))
    } else {
        result.get("quiz").is_none()
    };
    if !valid_quiz {
        return Err(INVALID_DRAFT.into());
    }
    Ok(())
}

pub(super) fn chunk_citation(db: &Connection, lesson: &str, id: &str) -> Result<Option<Value>> {
    let Some((segment, position)) = id.strip_prefix("chunk:").and_then(|id| id.split_once(':'))
    else {
        return Ok(None);
    };
    let Ok(position) = position.parse::<usize>() else {
        return Ok(None);
    };
    if Uuid::parse_str(segment).is_err() || position >= MAX_CUE_COUNT {
        return Ok(None);
    }
    let path = format!("$.cues[{position}]");
    let saved: Option<(String, bool)> = db
        .query_row(
            "SELECT json_extract(c.input, ?3), r.is_video
             FROM chapter_chunks c JOIN chapter_chunk_runs r ON r.id = c.run_id
             WHERE r.lesson_id = ?1 AND c.idempotency_key = ?2 AND c.status = 'ready'
             AND json_extract(c.input, ?3 || '.id') = ?4",
            params![lesson, segment, path, id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    saved
        .map(|(cue, video)| {
            let mut cue: Value = serde_json::from_str(&cue).map_err(|_| INVALID_DRAFT)?;
            if video {
                cue["aiDerived"] = Value::Bool(true);
            }
            Ok(cue)
        })
        .transpose()
}

pub(super) fn publish_chunk_draft(
    db: &Connection,
    run_id: &str,
    lesson_id: &str,
    project: &str,
    user: &str,
) -> Result<()> {
    let drafts = super::chunk_generation::chunk_drafts(db, run_id)?;
    if drafts.is_empty() {
        return Ok(());
    }
    let (title, video, job_id, skipped): (String, bool, String, u32) = db.query_row(
        "SELECT l.title, r.is_video,
                (SELECT job_id FROM chapter_chunks WHERE run_id = r.id AND status = 'ready'
                 ORDER BY position DESC LIMIT 1),
                (SELECT count(*) FROM chapter_chunks WHERE run_id = r.id AND status = 'skipped')
         FROM chapter_chunk_runs r JOIN lessons l ON l.id = r.lesson_id
         WHERE r.id = ?1 AND r.lesson_id = ?2 AND r.project = ?3 AND r.user_id = ?4",
        params![run_id, lesson_id, project, user],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let result = assemble_chunk_draft(&title, &drafts, skipped)?;
    db.execute(
        &format!(
            "INSERT INTO generation_checkpoints
                (lesson_id, project, user_id, idempotency_key, job_id, status,
                 result, updated_at, include_quiz, video_evidence)
             VALUES (?1, ?2, ?3, ?4, ?5, 'ready', ?6, {NOW}, 1, ?7)
             ON CONFLICT (lesson_id, project, user_id) DO UPDATE SET
                idempotency_key = excluded.idempotency_key, job_id = excluded.job_id,
                status = 'ready', attempts = 0, retry_at = NULL, result = excluded.result,
                updated_at = excluded.updated_at, include_context = 0, include_quiz = 1,
                video_evidence = excluded.video_evidence
             WHERE generation_checkpoints.status IN ('failed', 'cancelled')
                OR generation_checkpoints.idempotency_key = excluded.idempotency_key"
        ),
        params![
            lesson_id,
            project,
            user,
            run_id,
            job_id,
            result.to_string(),
            video
        ],
    )?;
    Ok(())
}

fn assemble_chunk_draft(title: &str, drafts: &[(Value, Value)], skipped: u32) -> Result<Value> {
    let summary_points = sample_positions(drafts.len(), 3)
        .map(|index| drafts[index].1["summary"].as_str().ok_or(INVALID_DRAFT))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut summary = summary_points.join("\n\n");
    if skipped > 0 {
        summary.push_str(&format!("\n\nSegments without usable evidence: {skipped}."));
    }
    let mut objectives = Vec::new();
    let mut seen_objectives = HashSet::new();
    for index in sample_positions(drafts.len(), 5) {
        for objective in drafts[index].1["objectives"]
            .as_array()
            .ok_or(INVALID_DRAFT)?
        {
            let text = objective.as_str().ok_or(INVALID_DRAFT)?;
            if objectives.len() < 5 && seen_objectives.insert(text.to_lowercase()) {
                objectives.push(objective);
                break;
            }
        }
    }
    let sections = drafts.iter().map(|(input, draft)| {
        let start = input["source"]["startMs"].as_i64().ok_or(INVALID_DRAFT)?;
        let end = input["source"]["endMs"].as_i64().ok_or(INVALID_DRAFT)?;
        let name = draft["title"].as_str().ok_or(INVALID_DRAFT)?;
        let source_sections = draft["sections"].as_array().ok_or(INVALID_DRAFT)?;
        let mut evidence = Vec::new();
        let mut detail = Vec::new();
        for section in source_sections {
            detail.push(section["body"].as_str().ok_or(INVALID_DRAFT)?);
            for id in section["evidenceIds"].as_array().ok_or(INVALID_DRAFT)? {
                if evidence.len() < 8 && !evidence.contains(&id) {
                    evidence.push(id);
                }
            }
        }
        Ok(json!({
            "heading": format!("{}–{} · {name}", super::course_export::display_time(start), super::course_export::display_time(end)),
            "body": detail.join("\n\n"),
            "evidenceIds": evidence,
        }))
    }).collect::<Result<Vec<_>>>()?;

    let quiz_groups = drafts
        .iter()
        .filter_map(|(_, draft)| draft["quiz"].as_array().filter(|quiz| !quiz.is_empty()))
        .collect::<Vec<_>>();
    let picks = sample_positions(quiz_groups.len(), 5).collect::<Vec<_>>();
    let mut quiz = Vec::new();
    let mut seen_questions = HashSet::new();
    for index in 0..5 {
        for group in &picks {
            if let Some(question) = quiz_groups[*group].get(index) {
                let prompt = question["prompt"].as_str().ok_or(INVALID_DRAFT)?;
                if quiz.len() < 5 && seen_questions.insert(prompt.to_lowercase()) {
                    quiz.push(question);
                }
            }
        }
    }
    if quiz.len() < 3 {
        quiz.clear();
    }
    Ok(
        json!({ "title": title, "summary": summary, "objectives": objectives, "sections": sections, "quiz": quiz }),
    )
}

fn sample_positions(total: usize, maximum: usize) -> impl Iterator<Item = usize> {
    let count = total.min(maximum);
    (0..count).map(move |index| index * total.saturating_sub(1) / count.saturating_sub(1).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_checkpoint_keeps_both_request_flags_until_terminal_reset() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let course = library
            .create_course(
                serde_json::from_value(json!({
                    "title": "Quiz checkpoints",
                    "creator": "Fixture",
                    "youtubeUrl": "https://www.youtube.com/watch?v=abcdefghijk",
                    "chapters": [{"title": "First", "startSeconds": 0, "endSeconds": 60}]
                }))
                .unwrap(),
                None,
            )
            .unwrap();
        let id = &course.summary.id;
        let lesson = &course.lessons[0].id;
        let project = "https://abcdefghijklmnopqrst.supabase.co";
        let user = Uuid::new_v4().to_string();
        let checkpoint = library
            .prepare_generation_checkpoint_with_features(id, lesson, project, &user, true, true)
            .unwrap();
        assert!(checkpoint.include_context && checkpoint.include_quiz);
        drop(library);

        let reopened = Library::initialize(path).unwrap();
        assert_eq!(
            reopened
                .prepare_generation_checkpoint(id, lesson, project, &user)
                .unwrap(),
            checkpoint,
        );
        reopened
            .save_generation_checkpoint(
                id,
                lesson,
                project,
                &user,
                &checkpoint.idempotency_key,
                &json!({
                    "id": Uuid::new_v4().to_string(),
                    "status": "failed", "attempts": 1, "retryAt": null, "result": null
                }),
            )
            .unwrap();
        let restarted = reopened
            .prepare_generation_checkpoint_with_context(id, lesson, project, &user, true)
            .unwrap();
        assert_ne!(restarted.idempotency_key, checkpoint.idempotency_key);
        assert!(restarted.include_context && !restarted.include_quiz);
    }

    #[test]
    fn draft_checks_negotiated_quiz_shape_and_only_chapter_evidence() {
        let input = json!({
            "cues": [{"id": "chapter-cue"}],
            "context": {"before": [{"id": "neighbor-cue"}], "after": []}
        });
        let mut draft = json!({
            "title": "Lesson", "summary": "Summary", "objectives": ["Objective"],
            "sections": [{"heading": "Part", "body": "Text", "evidenceIds": ["chapter-cue"]}]
        });
        assert!(verify_draft(&draft, &input, false).is_ok());
        assert!(verify_draft(&draft, &input, true).is_err());
        draft["quiz"] = Value::Null;
        assert!(verify_draft(&draft, &input, false).is_err());
        assert!(verify_draft(&draft, &input, true).is_err());
        draft["quiz"] = json!([]);
        assert!(verify_draft(&draft, &input, true).is_ok());

        let questions: Vec<_> = (1..=3)
            .map(|ordinal| {
                json!({
                    "prompt": format!("Question {ordinal}"),
                    "options": ["One", "Two", "Three", "Four"],
                    "correctIndex": 0,
                    "explanation": "Supported by the chapter.",
                    "evidenceIds": ["chapter-cue"]
                })
            })
            .collect();
        draft["quiz"] = json!(questions);
        assert!(verify_draft(&draft, &input, true).is_ok());
        assert!(verify_draft(&draft, &input, false).is_err());
        draft["quiz"][0]["evidenceIds"] = json!(["neighbor-cue"]);
        assert!(verify_draft(&draft, &input, true).is_err());
    }
}
