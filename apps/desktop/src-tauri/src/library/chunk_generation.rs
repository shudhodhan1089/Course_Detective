use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::transcript::Cue;

use super::{
    chapters::ChapterPlanner,
    generation::{
        build_input, evidence_text, generation_scope, publish_chunk_draft, verify_draft,
        MAX_CUE_BYTES, MAX_CUE_COUNT, MAX_EVIDENCE_BYTES, MAX_SEGMENT_MS,
    },
    Library, Result,
};

const VIDEO_WINDOW_MS: i64 = 120_000;
const MAX_CHUNKS: i64 = 4_096;
const MAX_VIDEO_EVIDENCE: usize = 8;
const INVALID_CHECKPOINT: &str = "The cloud returned an invalid chapter checkpoint.";
const INVALID_EVIDENCE: &str = "The video evidence could not be verified against this section.";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChunkProgress {
    pub total: usize,
    pub completed: usize,
    pub skipped: usize,
    pub source: &'static str,
    pub status: &'static str,
    pub retry_at: Option<String>,
    pub message: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChunkVideoWindow {
    pub video_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

pub(crate) struct ChunkTask {
    pub run_id: String,
    pub position: usize,
    pub idempotency_key: String,
    pub job_id: Option<String>,
    pub input: Option<Value>,
    pub video_window: Option<ChunkVideoWindow>,
    pub is_video: bool,
}

struct Source {
    id: String,
    video_id: String,
    title: String,
    creator: String,
    start_ms: i64,
    end_ms: i64,
    is_video: bool,
}

struct Run {
    id: String,
    lesson: String,
    project: String,
    user: String,
    source: Source,
}

struct ChunkPlan {
    source: Source,
    spans: Vec<(i64, i64)>,
}

struct SavedAttempt {
    job_id: Option<String>,
    attempts: u8,
    active_retry: Option<f64>,
    input: Option<String>,
}

#[derive(Deserialize)]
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
    pub(crate) fn chunk_status(
        &self,
        course: &str,
        lesson: &str,
        project: &str,
        user: &str,
    ) -> Result<Option<ChunkProgress>> {
        let (project, user) = generation_scope(project, user)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let run = load_run(&transaction, course, lesson, &project, &user)?;
        if let Some(run) = run {
            return progress(&transaction, &run.id).map(Some);
        }
        Ok(
            plan(&transaction, course, lesson, &project, &user)?.map(|plan| ChunkProgress {
                total: plan.spans.len(),
                completed: 0,
                skipped: 0,
                source: source_kind(plan.source.is_video),
                status: "idle",
                retry_at: None,
                message: None,
            }),
        )
    }

    pub(crate) fn prepare_chunk(
        &self,
        course: &str,
        lesson: &str,
        project: &str,
        user: &str,
    ) -> Result<(ChunkProgress, Option<ChunkTask>)> {
        let (project, user) = generation_scope(project, user)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let run = match load_run(&transaction, course, lesson, &project, &user)? {
            Some(run) => run,
            None => {
                let plan = plan(&transaction, course, lesson, &project, &user)?
                    .ok_or("This chapter uses the standard draft workflow.")?;
                let run = Run {
                    id: Uuid::new_v4().to_string(),
                    lesson: lesson.to_owned(),
                    project,
                    user,
                    source: plan.source,
                };
                create_run(&transaction, &run, &plan.spans)?;
                run
            }
        };
        let mut status = progress(&transaction, &run.id)?;
        if status.status == "blocked" && restart_failed_chunk(&transaction, &run.id)? {
            status = progress(&transaction, &run.id)?;
        }
        if status.status != "running" {
            transaction.commit()?;
            return Ok((status, None));
        }
        let (position, start_ms, end_ms, key, job_id, saved_input): (
            usize,
            i64,
            i64,
            String,
            Option<String>,
            Option<String>,
        ) = transaction.query_row(
            "SELECT position, start_ms, end_ms, idempotency_key, job_id, input FROM chapter_chunks
             WHERE run_id = ?1 AND status NOT IN ('ready', 'skipped') ORDER BY position LIMIT 1",
            [&run.id],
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
        )?;
        let mut input = saved_input
            .map(|raw| serde_json::from_str(&raw).map_err(|_| INVALID_CHECKPOINT))
            .transpose()?;
        if input.is_none() && !run.source.is_video {
            let request = caption_payload(&transaction, &run.source, start_ms, end_ms, &key)?;
            transaction.execute(
                "UPDATE chapter_chunks SET input = ?3 WHERE run_id = ?1 AND position = ?2",
                params![run.id, position, request.to_string()],
            )?;
            input = Some(request);
        }
        let task = ChunkTask {
            run_id: run.id,
            position,
            idempotency_key: key,
            job_id,
            input,
            video_window: run.source.is_video.then_some(ChunkVideoWindow {
                video_id: run.source.video_id,
                start_ms,
                end_ms,
            }),
            is_video: run.source.is_video,
        };
        transaction.commit()?;
        Ok((status, Some(task)))
    }

    pub(crate) fn save_chunk_evidence(&self, task: &ChunkTask, body: &[u8]) -> Result<()> {
        let window = task.video_window.as_ref().ok_or(INVALID_EVIDENCE)?;
        let reply: EvidenceReply = serde_json::from_slice(body).map_err(|_| INVALID_EVIDENCE)?;
        if reply.evidence.len() > MAX_VIDEO_EVIDENCE {
            return Err(INVALID_EVIDENCE.into());
        }
        let mut observations = reply.evidence;
        observations.sort_by_key(|item| item.start_ms);
        let mut seen = HashSet::new();
        let mut cues = Vec::with_capacity(observations.len());
        for (index, item) in observations.iter().enumerate() {
            let text = evidence_text(&item.text, 700).ok_or(INVALID_EVIDENCE)?;
            if item.start_ms < window.start_ms
                || item.end_ms > window.end_ms
                || item.end_ms <= item.start_ms
                || !seen.insert((item.start_ms, item.end_ms, text))
            {
                return Err(INVALID_EVIDENCE.into());
            }
            cues.push(json!({
                "id": cue_id(&task.idempotency_key, index),
                "startMs": item.start_ms,
                "endMs": item.end_ms,
                "text": text,
            }));
        }

        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(run) = load_run_id(&transaction, &task.run_id)? else {
            return Ok(());
        };
        if !run.source.is_video || run.source.video_id != window.video_id {
            return Err(INVALID_EVIDENCE.into());
        }
        let input = (!cues.is_empty()).then(|| {
            let mut payload = envelope(&run.source, window.start_ms, window.end_ms);
            payload["cues"] = json!(cues);
            payload.to_string()
        });
        let updated = transaction.execute(
            "UPDATE chapter_chunks
             SET input = ?4, status = CASE WHEN ?4 IS NULL THEN 'skipped' ELSE 'queued' END,
                 retry_at = NULL, message = NULL
             WHERE run_id = ?1 AND position = ?2 AND idempotency_key = ?3
                 AND input IS NULL AND job_id IS NULL AND status IN ('queued', 'paused_quota')",
            params![task.run_id, task.position, task.idempotency_key, input],
        )?;
        if updated == 1 && input.is_none() {
            publish_if_finished(&transaction, &run)?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn save_chunk_snapshot(&self, task: &ChunkTask, value: &Value) -> Result<()> {
        let snapshot = Snapshot::deserialize(value).map_err(|_| INVALID_CHECKPOINT)?;
        let job_id = Uuid::parse_str(&snapshot.id)
            .map_err(|_| INVALID_CHECKPOINT)?
            .to_string();
        let terminal = matches!(snapshot.status.as_str(), "ready" | "failed" | "cancelled");
        if snapshot.attempts > 3
            || !matches!(
                snapshot.status.as_str(),
                "queued" | "generating" | "paused_quota" | "ready" | "failed" | "cancelled"
            )
            || (snapshot.status == "ready" && !snapshot.result.is_object())
            || (snapshot.status != "ready" && !snapshot.result.is_null())
            || (snapshot.status == "paused_quota" && snapshot.retry_at.is_none())
            || (terminal && snapshot.retry_at.is_some())
        {
            return Err(INVALID_CHECKPOINT.into());
        }
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(run) = load_run_id(&transaction, &task.run_id)? else {
            return Ok(());
        };
        let previous = transaction
            .query_row(
                "SELECT job_id, attempts,
                        CASE WHEN julianday(retry_at) > julianday('now') THEN julianday(retry_at) END,
                        input FROM chapter_chunks
                 WHERE run_id = ?1 AND position = ?2 AND idempotency_key = ?3
                    AND status NOT IN ('ready', 'skipped', 'failed', 'cancelled')",
                params![task.run_id, task.position, task.idempotency_key],
                |row| Ok(SavedAttempt {
                    job_id: row.get(0)?,
                    attempts: row.get(1)?,
                    active_retry: row.get(2)?,
                    input: row.get(3)?,
                }),
            )
            .optional()?;
        let Some(previous) = previous else {
            return Ok(());
        };
        if previous.job_id.is_some_and(|previous| previous != job_id) {
            return Err(INVALID_CHECKPOINT.into());
        }
        let retry_day = snapshot
            .retry_at
            .as_deref()
            .map(|retry| retry_day(&transaction, retry))
            .transpose()?;
        if snapshot.attempts < previous.attempts
            || (snapshot.attempts == previous.attempts
                && !terminal
                && previous
                    .active_retry
                    .is_some_and(|previous| retry_day.is_none_or(|retry| retry < previous)))
        {
            return Ok(());
        }
        let result = if snapshot.status == "ready" {
            let input: Value = serde_json::from_str(&previous.input.ok_or(INVALID_CHECKPOINT)?)
                .map_err(|_| INVALID_CHECKPOINT)?;
            verify_draft(&snapshot.result, &input, true)?;
            Some(snapshot.result.to_string())
        } else {
            None
        };
        transaction.execute(
            "UPDATE chapter_chunks
             SET job_id = ?4, attempts = ?5, status = ?6, retry_at = ?7, result = ?8, message = NULL
             WHERE run_id = ?1 AND position = ?2 AND idempotency_key = ?3",
            params![
                task.run_id,
                task.position,
                task.idempotency_key,
                job_id,
                snapshot.attempts,
                snapshot.status,
                snapshot.retry_at,
                result,
            ],
        )?;
        if result.is_some() {
            publish_if_finished(&transaction, &run)?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn save_chunk_recovery(
        &self,
        project: &str,
        user: &str,
        job_id: &str,
        snapshot: &Value,
    ) -> Result<bool> {
        let (project, user) = generation_scope(project, user)?;
        let job_id = Uuid::parse_str(job_id)
            .map_err(|_| INVALID_CHECKPOINT)?
            .to_string();
        let task = self
            .connect()?
            .query_row(
                "SELECT c.run_id, c.position, c.idempotency_key, r.is_video FROM chapter_chunks c
             JOIN chapter_chunk_runs r ON r.id = c.run_id
             WHERE r.project = ?1 AND r.user_id = ?2 AND c.job_id = ?3",
                params![project, user, job_id],
                |row| {
                    Ok(ChunkTask {
                        run_id: row.get(0)?,
                        position: row.get(1)?,
                        idempotency_key: row.get(2)?,
                        job_id: Some(job_id.clone()),
                        input: None,
                        video_window: None,
                        is_video: row.get(3)?,
                    })
                },
            )
            .optional()?;
        if let Some(task) = task {
            self.save_chunk_snapshot(&task, snapshot)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn pending_chunk_ack(
        &self,
        course: &str,
        lesson: &str,
        project: &str,
        user: &str,
    ) -> Result<Option<(String, String)>> {
        let (project, user) = generation_scope(project, user)?;
        Ok(self
            .connect()?
            .query_row(
                "SELECT c.job_id, c.idempotency_key FROM chapter_chunks c
                 JOIN chapter_chunk_runs r ON r.id = c.run_id JOIN lessons l ON l.id = r.lesson_id
                 WHERE l.course_id = ?1 AND l.id = ?2 AND r.project = ?3 AND r.user_id = ?4
                     AND c.status = 'ready' AND c.reclaim_after_save = 1 AND c.acknowledged = 0
                 ORDER BY c.position LIMIT 1",
                params![course, lesson, project, user],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub(crate) fn set_chunk_reclamation(&self, task: &ChunkTask) -> Result<()> {
        self.connect()?.execute(
            "UPDATE chapter_chunks SET reclaim_after_save = 1
             WHERE run_id = ?1 AND position = ?2 AND idempotency_key = ?3
                 AND status = 'queued' AND job_id IS NULL",
            params![task.run_id, task.position, task.idempotency_key],
        )?;
        Ok(())
    }

    pub(crate) fn mark_chunk_acknowledged(
        &self,
        project: &str,
        user: &str,
        key: &str,
    ) -> Result<()> {
        let (project, user) = generation_scope(project, user)?;
        self.connect()?.execute(
            "UPDATE chapter_chunks SET acknowledged = 1
             WHERE idempotency_key = ?1 AND status = 'ready' AND reclaim_after_save = 1
                 AND EXISTS (SELECT 1 FROM chapter_chunk_runs r
                     WHERE r.id = run_id AND r.project = ?2 AND r.user_id = ?3)",
            params![key, project, user],
        )?;
        Ok(())
    }

    pub(crate) fn pause_chunk(
        &self,
        task: &ChunkTask,
        delay_seconds: u64,
        message: &str,
    ) -> Result<()> {
        let delay = format!("+{} seconds", delay_seconds.max(1));
        self.connect()?.execute(
            "UPDATE chapter_chunks
             SET retry_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?4), message = ?5
             WHERE run_id = ?1 AND position = ?2 AND idempotency_key = ?3
                AND status NOT IN ('ready', 'skipped', 'failed', 'cancelled')
                AND (retry_at IS NULL OR julianday(retry_at) < julianday('now', ?4))",
            params![
                task.run_id,
                task.position,
                task.idempotency_key,
                delay,
                message
            ],
        )?;
        Ok(())
    }
}

fn retry_day(connection: &Connection, value: &str) -> Result<f64> {
    if !value.is_ascii() || !(20..=40).contains(&value.len()) || &value[10..11] != "T" {
        return Err(INVALID_CHECKPOINT.into());
    }
    let timestamp: Option<f64> =
        connection.query_row("SELECT julianday(?1)", [value], |r| r.get(0))?;
    timestamp.ok_or_else(|| INVALID_CHECKPOINT.into())
}

fn restart_failed_chunk(connection: &Connection, run_id: &str) -> Result<bool> {
    let failed: Option<(usize, String, Option<String>)> = connection
        .query_row(
            "SELECT position, idempotency_key, input FROM chapter_chunks
             WHERE run_id = ?1 AND status IN ('failed', 'cancelled') ORDER BY position LIMIT 1",
            [run_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((position, old_key, input)) = failed else {
        return Ok(false);
    };
    let key = Uuid::new_v4().to_string();
    let input = input
        .map(|value| {
            let mut input: Value = serde_json::from_str(&value).map_err(|_| INVALID_CHECKPOINT)?;
            for cue in input["cues"].as_array_mut().ok_or(INVALID_CHECKPOINT)? {
                let id = cue["id"].as_str().ok_or(INVALID_CHECKPOINT)?;
                let prefix = format!("chunk:{old_key}:");
                let suffix = id.strip_prefix(&prefix).ok_or(INVALID_CHECKPOINT)?;
                cue["id"] = json!(cue_id(&key, suffix));
            }
            Ok::<String, &str>(input.to_string())
        })
        .transpose()?;
    connection.execute(
        "UPDATE chapter_chunks
         SET idempotency_key = ?3, input = ?4, job_id = NULL, attempts = 0,
             status = 'queued', message = NULL, retry_at = NULL
         WHERE run_id = ?1 AND position = ?2",
        params![run_id, position, key, input],
    )?;
    Ok(true)
}

fn plan(
    connection: &Connection,
    course: &str,
    lesson: &str,
    project: &str,
    user: &str,
) -> Result<Option<ChunkPlan>> {
    let legacy: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM generation_checkpoints g
         JOIN lessons l ON l.id = g.lesson_id
         WHERE l.course_id = ?1 AND l.id = ?2 AND g.project = ?3 AND g.user_id = ?4
             AND g.status NOT IN ('failed', 'cancelled')
             AND NOT EXISTS (SELECT 1 FROM chapter_chunk_runs r WHERE r.id = g.idempotency_key))",
        params![course, lesson, project, user],
        |r| r.get(0),
    )?;
    if legacy {
        return Ok(None);
    }
    let source = connection
        .query_row(
            "SELECT s.id, s.video_id, c.title, s.creator, l.start_ms, l.end_ms, s.caption_format IS NULL
             FROM lessons l JOIN courses c ON c.id = l.course_id JOIN source_videos s ON s.course_id = c.id
             WHERE c.id = ?1 AND l.id = ?2",
            params![course, lesson],
            |r| Ok(Source {
                id: r.get(0)?,
                video_id: r.get(1)?,
                title: r.get(2)?,
                creator: r.get(3)?,
                start_ms: r.get(4)?,
                end_ms: r.get(5)?,
                is_video: r.get(6)?,
            }),
        )
        .optional()?
        .ok_or("That chapter is no longer in this course.")?;
    let spans = if source.is_video {
        if source.end_ms - source.start_ms <= VIDEO_WINDOW_MS {
            return Ok(None);
        }
        let count = (source.end_ms - source.start_ms - 1) / VIDEO_WINDOW_MS + 1;
        if count > MAX_CHUNKS {
            return Err(
                "This chapter needs more than 4,096 video sections. Shorten the chapter.".into(),
            );
        }
        (0..count)
            .map(|index| {
                let start = source.start_ms + index * VIDEO_WINDOW_MS;
                (start, (start + VIDEO_WINDOW_MS).min(source.end_ms))
            })
            .collect()
    } else {
        if source.end_ms - source.start_ms <= MAX_SEGMENT_MS {
            match build_input(connection, course, lesson, false) {
                Ok(mut input) => {
                    input["includeQuiz"] = true.into();
                    if input.to_string().len() <= MAX_EVIDENCE_BYTES {
                        return Ok(None);
                    }
                }
                Err(error)
                    if !matches!(
                        error.to_string().as_str(),
                        "This segment exceeds 1,000 caption cues. Select a shorter segment."
                            | "This segment exceeds 48 KiB of caption evidence. Select a shorter segment."
                    ) => return Ok(None),
                Err(_) => {}
            }
        }
        caption_spans(connection, &source)?
    };
    if spans.is_empty() {
        return Ok(None);
    }
    Ok(Some(ChunkPlan { source, spans }))
}

fn caption_spans(connection: &Connection, source: &Source) -> Result<Vec<(i64, i64)>> {
    let mut statement = connection.prepare(
        "SELECT start_ms, end_ms, text FROM evidence_cues WHERE source_id = ?1 AND start_ms < ?2
           AND end_ms > ?3 ORDER BY start_ms, position",
    )?;
    let mut rows = statement.query(params![source.id, source.end_ms, source.start_ms])?;
    let mut planner = ChapterPlanner::default();
    while let Some(row) = rows.next()? {
        let start: i64 = row.get(0)?;
        let end: i64 = row.get(1)?;
        planner.push(&Cue {
            original_id: None,
            start_ms: start.max(source.start_ms),
            end_ms: end.min(source.end_ms),
            text: row.get(2)?,
        })?;
    }
    planner.finish()
}

fn envelope(source: &Source, start_ms: i64, end_ms: i64) -> Value {
    let mut input = json!({
        "consent": true,
        "includeQuiz": true,
        "source": {
            "videoId": source.video_id,
            "title": source.title,
            "creator": source.creator,
            "startMs": start_ms,
            "endMs": end_ms,
        },
        "cues": [],
    });
    if source.is_video {
        input["evidenceOrigin"] = json!("video");
    }
    input
}

fn caption_payload(
    connection: &Connection,
    source: &Source,
    start_ms: i64,
    end_ms: i64,
    key: &str,
) -> Result<Value> {
    let mut input = envelope(source, start_ms, end_ms);
    let mut bytes = input.to_string().len();
    let mut statement = connection.prepare(
        "SELECT start_ms, end_ms, text FROM evidence_cues WHERE source_id = ?1
         AND start_ms < ?2 AND end_ms > ?3 ORDER BY start_ms, position LIMIT ?4",
    )?;
    let mut rows = statement.query(params![source.id, end_ms, start_ms, MAX_CUE_COUNT + 1])?;
    let mut cues = Vec::new();
    while let Some(row) = rows.next()? {
        let cue_start: i64 = row.get(0)?;
        let cue_end: i64 = row.get(1)?;
        let text: String = row.get(2)?;
        let text = evidence_text(&text, MAX_CUE_BYTES)
            .ok_or("A caption is too large to generate a draft.")?;
        let cue = json!({
            "id": cue_id(key, cues.len()),
            "startMs": cue_start.max(start_ms),
            "endMs": cue_end.min(end_ms),
            "text": text,
        });
        bytes += cue.to_string().len() + usize::from(!cues.is_empty());
        if cues.len() == MAX_CUE_COUNT || bytes > MAX_EVIDENCE_BYTES {
            return Err("This caption section exceeds the draft request budget.".into());
        }
        cues.push(cue);
    }
    if cues.is_empty() {
        return Err("No captions overlap this draft section.".into());
    }
    input["cues"] = Value::Array(cues);
    Ok(input)
}

fn cue_id(key: &str, position: impl std::fmt::Display) -> String {
    format!("chunk:{key}:{position}")
}

fn create_run(connection: &Connection, run: &Run, spans: &[(i64, i64)]) -> Result<()> {
    if evidence_text(&run.source.title, 240).is_none()
        || evidence_text(&run.source.creator, 240).is_none()
    {
        return Err("The course title or creator exceeds the generation text limits.".into());
    }
    connection.execute(
        "INSERT INTO chapter_chunk_runs (id, lesson_id, project, user_id, source_id, video_id,
                title, creator, lesson_start_ms, lesson_end_ms, is_video)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            run.id,
            run.lesson,
            run.project,
            run.user,
            run.source.id,
            run.source.video_id,
            run.source.title,
            run.source.creator,
            run.source.start_ms,
            run.source.end_ms,
            run.source.is_video,
        ],
    )?;
    let mut insert = connection.prepare(
        "INSERT INTO chapter_chunks (run_id, position, start_ms, end_ms, idempotency_key)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (position, (start, end)) in spans.iter().enumerate() {
        insert.execute(params![
            run.id,
            position,
            start,
            end,
            Uuid::new_v4().to_string()
        ])?;
    }
    Ok(())
}

fn load_run(
    connection: &Connection,
    course: &str,
    lesson: &str,
    project: &str,
    user: &str,
) -> Result<Option<Run>> {
    let id: Option<String> = connection
        .query_row(
            "SELECT r.id FROM chapter_chunk_runs r JOIN lessons l ON l.id = r.lesson_id
             WHERE l.course_id = ?1 AND l.id = ?2 AND r.project = ?3 AND r.user_id = ?4",
            params![course, lesson, project, user],
            |row| row.get(0),
        )
        .optional()?;
    match id {
        Some(id) => load_run_id(connection, &id),
        None => Ok(None),
    }
}

fn load_run_id(connection: &Connection, id: &str) -> Result<Option<Run>> {
    Ok(connection
        .query_row(
            "SELECT id, lesson_id, project, user_id, source_id, video_id, title, creator,
                    lesson_start_ms, lesson_end_ms, is_video FROM chapter_chunk_runs WHERE id = ?1",
            [id],
            |row| {
                Ok(Run {
                    id: row.get(0)?,
                    lesson: row.get(1)?,
                    project: row.get(2)?,
                    user: row.get(3)?,
                    source: Source {
                        id: row.get(4)?,
                        video_id: row.get(5)?,
                        title: row.get(6)?,
                        creator: row.get(7)?,
                        start_ms: row.get(8)?,
                        end_ms: row.get(9)?,
                        is_video: row.get(10)?,
                    },
                })
            },
        )
        .optional()?)
}

fn progress(connection: &Connection, run: &str) -> Result<ChunkProgress> {
    let (total, completed, skipped, is_video): (usize, usize, usize, bool) = connection.query_row(
        "SELECT count(*), count(*) FILTER (WHERE status IN ('ready', 'skipped')),
                count(*) FILTER (WHERE status = 'skipped'),
                (SELECT is_video FROM chapter_chunk_runs WHERE id = ?1)
         FROM chapter_chunks WHERE run_id = ?1",
        [run],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let current: Option<(String, Option<String>, Option<String>)> = connection
        .query_row(
            "SELECT status, CASE WHEN julianday(retry_at) > julianday('now') THEN retry_at END, message
             FROM chapter_chunks WHERE run_id = ?1 AND status NOT IN ('ready', 'skipped')
             ORDER BY position LIMIT 1",
            [run],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (status, retry_at, message) = match current {
        Some((_, Some(retry_at), message)) => ("paused", Some(retry_at), message),
        Some((status, _, _)) if matches!(status.as_str(), "failed" | "cancelled") => (
            "blocked",
            None,
            Some("The cloud could not generate a verified draft for the next section. Earlier sections are saved.".to_owned()),
        ),
        Some(_) => ("running", None, None),
        None if completed == skipped => ("blocked", None, Some("Gemini found no usable evidence in this chapter.".to_owned())),
        None if skipped > 0 => ("ready", None, Some(format!("{skipped} video sections had no usable evidence."))),
        None => ("ready", None, None),
    };
    Ok(ChunkProgress {
        total,
        completed,
        skipped,
        source: source_kind(is_video),
        status,
        retry_at,
        message,
    })
}

fn source_kind(is_video: bool) -> &'static str {
    if is_video {
        "video"
    } else {
        "captions"
    }
}

fn publish_if_finished(connection: &Connection, run: &Run) -> Result<()> {
    if progress(connection, &run.id)?.status == "ready" {
        publish_chunk_draft(connection, &run.id, &run.lesson, &run.project, &run.user)?;
    }
    Ok(())
}

pub(super) fn chunk_drafts(connection: &Connection, run_id: &str) -> Result<Vec<(Value, Value)>> {
    let mut statement = connection.prepare(
        "SELECT input, result FROM chapter_chunks WHERE run_id = ?1 AND status = 'ready' ORDER BY position",
    )?;
    let mut rows = statement.query([run_id])?;
    let mut drafts = Vec::new();
    while let Some(row) = rows.next()? {
        let input: String = row.get(0)?;
        let result: String = row.get(1)?;
        drafts.push((
            serde_json::from_str(&input).map_err(|_| INVALID_CHECKPOINT)?,
            serde_json::from_str(&result).map_err(|_| INVALID_CHECKPOINT)?,
        ));
    }
    Ok(drafts)
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, Write};

    use super::*;
    use crate::{
        library::{CaptionFile, ChapterInput, CourseInput},
        transcript::Format,
    };

    const PROJECT: &str = "https://abcdefghijklmnopqrst.supabase.co";
    const USER: &str = "00000000-0000-4000-a000-000000000001";
    const OTHER_USER: &str = "00000000-0000-4000-a000-000000000002";

    fn course(library: &Library, duration: f64, captions: Option<CaptionFile>) -> (String, String) {
        let detail = library
            .create_course(
                CourseInput {
                    title: "Long course".into(),
                    creator: "Video creator".into(),
                    youtube_url: "https://youtu.be/M7lc1UVf-VE".into(),
                    chapters: vec![ChapterInput {
                        title: "Saved chapter".into(),
                        start_seconds: 0.0,
                        end_seconds: duration,
                    }],
                    plan_from_captions: false,
                    caption_path: None,
                },
                captions,
            )
            .unwrap();
        (detail.summary.id, detail.lessons[0].id.clone())
    }

    fn clock(seconds: u64) -> String {
        format!(
            "{:02}:{:02}:{:02},000",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    }

    fn captions(count: u64, every_seconds: u64, text_size: usize) -> CaptionFile {
        let mut file = tempfile::tempfile().unwrap();
        for i in 0..count {
            let second = i * every_seconds;
            writeln!(
                file,
                "{}\n{} --> {}\n{}\n",
                i + 1,
                clock(second),
                clock(second + 1),
                "Caption. ".repeat(text_size)
            )
            .unwrap();
        }
        file.rewind().unwrap();
        CaptionFile {
            file,
            format: Format::Srt,
        }
    }

    fn ready(task: &ChunkTask, job_id: &str) -> Value {
        let evidence = task.input.as_ref().unwrap()["cues"][0]["id"].clone();
        json!({
            "id": job_id,
            "status": "ready",
            "attempts": 1,
            "retryAt": null,
            "result": {
                "title": "Lesson title",
                "summary": "Source-grounded summary",
                "objectives": ["Describe the source"],
                "sections": [{
                    "heading": "Source",
                    "body": "Source-grounded body",
                    "evidenceIds": [evidence],
                }],
                "quiz": [],
            },
        })
    }

    #[test]
    fn caption_chunks_resume_from_quota_checkpoint_without_replacing_chapter() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        let library = Library::initialize(path.clone()).unwrap();
        let (course, lesson) = course(&library, 2_917.0, Some(captions(729, 4, 9)));
        let note = library.create_lesson_note(&course, &lesson).unwrap();
        library
            .set_lesson_completed(&course, &lesson, true)
            .unwrap();

        let (progress, first) = library
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        let first = first.unwrap();
        assert!(progress.total >= 5);
        assert_eq!(progress.source, "captions");
        assert!(first.input.as_ref().unwrap().to_string().len() <= MAX_EVIDENCE_BYTES);
        let first_end = first.input.as_ref().unwrap()["source"]["endMs"]
            .as_i64()
            .unwrap();
        let first_job = Uuid::new_v4().to_string();
        library.set_chunk_reclamation(&first).unwrap();
        library
            .pause_chunk(&first, 600, "Free quota reached.")
            .unwrap();
        let (paused, work) = library
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        assert_eq!(paused.status, "paused");
        assert!(work.is_none());
        library.connect().unwrap().execute(
            "UPDATE chapter_chunks SET retry_at = '2000-01-01T00:00:00.000Z' WHERE idempotency_key = ?1",
            [&first.idempotency_key],
        ).unwrap();
        library.save_chunk_snapshot(&first, &json!({
            "id": first_job, "status": "queued", "attempts": 0, "retryAt": null, "result": null,
        })).unwrap();
        let (_, work) = library
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        assert_eq!(work.unwrap().job_id.as_deref(), Some(first_job.as_str()));
        library
            .save_chunk_snapshot(&first, &ready(&first, &first_job))
            .unwrap();
        let ack = Some((first_job.clone(), first.idempotency_key.clone()));
        assert_eq!(
            library
                .pending_chunk_ack(&course, &lesson, PROJECT, USER)
                .unwrap(),
            ack
        );
        assert!(library
            .pending_chunk_ack(&course, &lesson, PROJECT, OTHER_USER)
            .unwrap()
            .is_none());
        library
            .mark_chunk_acknowledged(PROJECT, OTHER_USER, &first.idempotency_key)
            .unwrap();
        assert_eq!(
            library
                .pending_chunk_ack(&course, &lesson, PROJECT, USER)
                .unwrap(),
            ack
        );
        library
            .mark_chunk_acknowledged(PROJECT, USER, &first.idempotency_key)
            .unwrap();
        assert!(library
            .pending_chunk_ack(&course, &lesson, PROJECT, USER)
            .unwrap()
            .is_none());

        let (progress, next) = library
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        let next = next.unwrap();
        assert_eq!(progress.completed, 1);
        assert!(
            next.input.as_ref().unwrap()["source"]["startMs"]
                .as_i64()
                .unwrap()
                >= first_end
        );
        let key = next.idempotency_key.clone();
        let job_id = Uuid::new_v4().to_string();
        library
            .save_chunk_snapshot(
                &next,
                &json!({
                    "id": job_id,
                    "status": "paused_quota",
                    "attempts": 0,
                    "retryAt": "2099-01-01T00:00:00.000Z",
                    "result": null,
                }),
            )
            .unwrap();
        drop(library);

        let reopened = Library::initialize(path).unwrap();
        let (paused, work) = reopened
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        assert_eq!(paused.status, "paused");
        assert_eq!(paused.completed, 1);
        assert_eq!(paused.retry_at.as_deref(), Some("2099-01-01T00:00:00.000Z"));
        assert!(work.is_none());
        let other = reopened
            .chunk_status(&course, &lesson, PROJECT, OTHER_USER)
            .unwrap()
            .unwrap();
        assert_eq!(other.status, "idle");
        assert_eq!(other.completed, 0);

        reopened.connect().unwrap().execute(
            "UPDATE chapter_chunks SET retry_at = '2000-01-01T00:00:00.000Z' WHERE idempotency_key = ?1",
            [&key],
        ).unwrap();
        let (_, pending) = reopened
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        let pending = pending.unwrap();
        assert_eq!(pending.idempotency_key, key);
        assert_eq!(pending.job_id.as_deref(), Some(job_id.as_str()));

        while let (state, Some(task)) = reopened
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap()
        {
            assert_eq!(state.status, "running");
            let id = task
                .job_id
                .clone()
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            reopened
                .save_chunk_snapshot(&task, &ready(&task, &id))
                .unwrap();
        }
        let complete = reopened
            .chunk_status(&course, &lesson, PROJECT, USER)
            .unwrap()
            .unwrap();
        assert_eq!(complete.status, "ready");
        assert_eq!(complete.completed, complete.total);
        let draft = reopened
            .latest_generation_draft(&course, &lesson)
            .unwrap()
            .unwrap();
        let sections = draft["sections"].as_array().unwrap();
        let reference = sections.last().unwrap()["evidenceIds"][0].as_str().unwrap();
        let citation = reopened
            .draft_citations(&course, &lesson, &[reference.to_owned()])
            .unwrap();
        assert_eq!(citation.len(), 1);
        assert!(citation[0]["startMs"].as_i64().unwrap() >= first_end);
        let saved = reopened.get_course(&course).unwrap();
        assert_eq!(saved.lessons.len(), 1);
        assert_eq!(saved.lessons[0].id, lesson);
        assert!(saved.lessons[0].completed);
        assert_eq!(
            reopened.list_lesson_notes(&course, &lesson).unwrap(),
            [note]
        );
    }

    #[test]
    fn dense_short_chapters_use_caption_budget_splits() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite")).unwrap();
        let (course, lesson) = course(&library, 330.0, Some(captions(330, 1, 55)));
        let (progress, work) = library
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        assert!(progress.total > 1);
        assert!(work.unwrap().input.unwrap().to_string().len() <= MAX_EVIDENCE_BYTES);
    }

    #[test]
    fn ten_hour_video_plans_contiguous_bounded_windows_and_pins_its_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        let library = Library::initialize(path.clone()).unwrap();
        let duration = 36_000.25;
        let (course, lesson) = course(&library, duration, None);
        let (view, first) = library
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        let first = first.unwrap();
        assert_eq!(view.total, 301);
        assert_eq!(view.source, "video");
        assert!(first.input.is_none());
        let run_id = first.run_id.clone();
        let connection = library.connect().unwrap();
        let mut statement = connection
            .prepare(
                "SELECT start_ms, end_ms FROM chapter_chunks WHERE run_id = ?1 ORDER BY position",
            )
            .unwrap();
        let rows = statement
            .query_map([&run_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })
            .unwrap();
        let mut previous = 0;
        for row in rows {
            let (start, end) = row.unwrap();
            assert_eq!(start, previous);
            assert!((1..=VIDEO_WINDOW_MS).contains(&(end - start)));
            previous = end;
        }
        assert_eq!(previous, 36_000_250);
        let invalid = br#"{"evidence":[{"startMs":45,"endMs":120001,"text":"Outside"}]}"#;
        assert!(library.save_chunk_evidence(&first, invalid).is_err());
        let evidence = br#"{"evidence":[{"startMs":45,"endMs":500,"text":"Verified material"}]}"#;
        library.save_chunk_evidence(&first, evidence).unwrap();
        library
            .attach_course_captions(&course, captions(2, 1, 4))
            .unwrap();
        let (_, task) = Library::initialize(path)
            .unwrap()
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        let task = task.unwrap();
        assert_eq!(task.idempotency_key, first.idempotency_key);
        assert!(task.is_video);
        assert_eq!(task.input.unwrap()["evidenceOrigin"], "video");
    }

    #[test]
    fn video_with_no_evidence_reports_skipped_windows_and_blocks_empty_draft() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::initialize(dir.path().join("library.sqlite")).unwrap();
        let (course, lesson) = course(&library, 121.0, None);
        for _ in 0..2 {
            let (_, work) = library
                .prepare_chunk(&course, &lesson, PROJECT, USER)
                .unwrap();
            library
                .save_chunk_evidence(&work.unwrap(), br#"{"evidence":[]}"#)
                .unwrap();
        }
        let (blocked, work) = library
            .prepare_chunk(&course, &lesson, PROJECT, USER)
            .unwrap();
        assert_eq!(blocked.status, "blocked");
        assert_eq!(blocked.skipped, 2);
        assert!(work.is_none());
        assert!(library
            .latest_generation_draft(&course, &lesson)
            .unwrap()
            .is_none());
    }
}
