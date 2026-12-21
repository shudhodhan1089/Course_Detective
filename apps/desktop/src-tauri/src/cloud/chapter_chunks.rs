use reqwest::{Method, Response, StatusCode};
use serde_json::{json, Value};
use tauri::State;

use crate::library::{
    chunk_generation::{ChunkProgress, ChunkTask},
    Library,
};

use super::{
    canonical_uuid, decode_generation_reply, endpoint, generation_error, on_database, read_bounded,
    send_json, CloudState, CourseStepGuard, JobStatus, Session, WireReply, AUTHORIZATION,
    INVALID_RESPONSE, JOBS_PATH, LOCAL_ERROR, MAX_RESPONSE_BYTES, SIGN_IN_AGAIN,
    VIDEO_EVIDENCE_PATH,
};
use std::sync::atomic::Ordering;

#[tauri::command]
pub async fn chapter_chunk_status(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
) -> Result<Option<ChunkProgress>, String> {
    let (revision, session) = cloud.current()?;
    let Some(session) = session else {
        return Ok(None);
    };
    let status = progress(library.inner(), &course_id, &lesson_id, &session).await?;
    cloud.confirm_session(revision)?;
    Ok(status)
}

#[tauri::command]
pub async fn chapter_chunk_step(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    consent: bool,
) -> Result<ChunkProgress, String> {
    if !consent {
        return Err("Confirm consent before sharing this chapter with cloud AI.".into());
    }
    cloud
        .course_step_running
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .map_err(|_| "A generation step is already running.".to_owned())?;
    let _guard = CourseStepGuard(&cloud.course_step_running);
    let (revision, session) = cloud.current()?;
    let session = session.ok_or_else(|| SIGN_IN_AGAIN.to_owned())?;
    step(
        &cloud,
        library.inner(),
        &course_id,
        &lesson_id,
        revision,
        &session,
        true,
    )
    .await
}

pub(super) async fn progress(
    library: &Library,
    course: &str,
    lesson: &str,
    session: &Session,
) -> Result<Option<ChunkProgress>, String> {
    let (library, course, lesson) = (library.clone(), course.to_owned(), lesson.to_owned());
    let (project, user) = (session.project_origin.clone(), session.user_id.clone());
    on_database(move || library.chunk_status(&course, &lesson, &project, &user)).await
}

pub(super) async fn step(
    cloud: &CloudState,
    library: &Library,
    course: &str,
    lesson: &str,
    revision: u64,
    session: &Session,
    allow_video: bool,
) -> Result<ChunkProgress, String> {
    let capabilities = cloud.generation_capabilities(revision, session).await?;
    if !capabilities.chapter_quiz_v1 {
        return Err("Drafts and quizzes are unavailable for this account or cloud project.".into());
    }
    cloud.confirm_session(revision)?;
    acknowledge_saved_chunk(cloud, library, course, lesson, revision, session).await?;
    let db = library.clone();
    let (local_course, local_lesson) = (course.to_owned(), lesson.to_owned());
    let (project, user) = (session.project_origin.clone(), session.user_id.clone());
    let (current, task) =
        on_database(move || db.prepare_chunk(&local_course, &local_lesson, &project, &user))
            .await?;
    let Some(task) = task else {
        return Ok(current);
    };
    if task.is_video && !allow_video {
        return Err("Open this chapter and resume with consent to send the video link.".into());
    }
    if task.is_video && !capabilities.video_evidence_v1 {
        return Err("Video study previews are unavailable for this account.".into());
    }
    let create = task.job_id.is_none() && task.input.is_some();
    let reclaim = create && capabilities.chunk_result_ack_v1;
    let task = if reclaim {
        let db = library.clone();
        on_database(move || {
            db.set_chunk_reclamation(&task)?;
            Ok(task)
        })
        .await?
    } else {
        task
    };
    cloud.confirm_session(revision)?;
    let change = submit(cloud, session, revision, &task, reclaim).await?;
    cloud.confirm_session(revision)?;
    let db = library.clone();
    let (local_course, local_lesson) = (course.to_owned(), lesson.to_owned());
    let (project, user) = (session.project_origin.clone(), session.user_id.clone());
    let status = on_database(move || {
        match change {
            Change::Evidence(bytes) => db.save_chunk_evidence(&task, &bytes)?,
            Change::Snapshot(snapshot, wait) => {
                db.save_chunk_snapshot(&task, &snapshot)?;
                if wait {
                    db.pause_chunk(&task, 5, "The cloud is still generating this segment.")?;
                }
            }
            Change::Pause(seconds, message) => db.pause_chunk(&task, seconds, &message)?,
        }
        db.chunk_status(&local_course, &local_lesson, &project, &user)?
            .ok_or_else(|| "Could not reopen the chapter checkpoint.".into())
    })
    .await?;
    cloud.confirm_session(revision)?;
    if status.status == "ready" {
        // The draft is already durable. A failed acknowledgement remains queued for retry.
        let _ = acknowledge_saved_chunk(cloud, library, course, lesson, revision, session).await;
    }
    Ok(status)
}

enum Change {
    Evidence(Vec<u8>),
    Snapshot(Value, bool),
    Pause(u64, String),
}

async fn submit(
    cloud: &CloudState,
    session: &Session,
    revision: u64,
    task: &ChunkTask,
    reclaim: bool,
) -> Result<Change, String> {
    let analysis = task.video_window.as_ref().filter(|_| task.input.is_none());
    let (path, body) = if let Some(window) = analysis {
        let mut input = serde_json::to_value(window).map_err(|_| LOCAL_ERROR)?;
        input["consent"] = Value::Bool(true);
        (VIDEO_EVIDENCE_PATH.to_owned(), Some(input))
    } else if let Some(job_id) = &task.job_id {
        let job_id = canonical_uuid(job_id).ok_or(LOCAL_ERROR)?;
        (format!("{JOBS_PATH}/{job_id}/step"), None)
    } else {
        let input = task.input.as_ref().ok_or(LOCAL_ERROR)?;
        let mut body = json!({ "idempotencyKey": task.idempotency_key, "input": input });
        if reclaim {
            body["reclaimAfterSave"] = Value::Bool(true);
        }
        (JOBS_PATH.to_owned(), Some(body))
    };
    let response = send_json(
        cloud
            .client
            .request(Method::POST, endpoint(&session.project, &path))
            .header("apikey", session.publishable_key.clone())
            .header(AUTHORIZATION, session.authorization.clone()),
        body.as_ref(),
    )
    .await?;
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED {
        let mut state = cloud.lock_session()?;
        if state.revision == revision {
            state.clear();
        }
        return Err(SIGN_IN_AGAIN.into());
    }
    if status == StatusCode::CONFLICT {
        return Err("CONFLICT".into());
    }
    let retry_after = retry_seconds(&response);
    let bytes = read_bounded(response, MAX_RESPONSE_BYTES).await?;
    if analysis.is_some() && status.is_success() {
        return Ok(Change::Evidence(bytes));
    }
    if analysis.is_none() && !status.is_redirection() {
        let reply = decode_generation_reply(status, &bytes, task.job_id.as_deref())?;
        if let Some(job) = reply.job {
            let wait = job.status == JobStatus::Generating && job.retry_at.is_none();
            let snapshot = serde_json::to_value(job).map_err(|_| INVALID_RESPONSE)?;
            return Ok(Change::Snapshot(snapshot, wait));
        }
    }
    let code = serde_json::from_slice::<WireReply>(&bytes)
        .ok()
        .and_then(|reply| reply.error)
        .map(|error| error.code);
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Ok(Change::Pause(
            retry_after.unwrap_or(60),
            "Free quota reached. Completed segments are saved.".into(),
        ));
    }
    if matches!(status.as_u16(), 502..=504) && code.as_deref() != Some("GENERATION_DISABLED") {
        return Ok(Change::Pause(
            retry_after.unwrap_or(90),
            "Gemini is temporarily unavailable. Completed segments are saved.".into(),
        ));
    }
    if code.as_deref() == Some("VIDEO_UNAVAILABLE") {
        return Err("Gemini could not access this video segment. Check the public link or use authorized captions.".into());
    }
    Err(generation_error(status, code.as_deref()).to_owned())
}

fn retry_seconds(response: &Response) -> Option<u64> {
    response
        .headers()
        .get("retry-after")?
        .to_str()
        .ok()?
        .parse()
        .ok()
        .filter(|seconds| (1..=90_000).contains(seconds))
}

async fn acknowledge_saved_chunk(
    cloud: &CloudState,
    library: &Library,
    course: &str,
    lesson: &str,
    revision: u64,
    session: &Session,
) -> Result<(), String> {
    let db = library.clone();
    let (course, lesson) = (course.to_owned(), lesson.to_owned());
    let (project, user) = (session.project_origin.clone(), session.user_id.clone());
    let pending =
        on_database(move || db.pending_chunk_ack(&course, &lesson, &project, &user)).await?;
    let Some((job_id, key)) = pending else {
        return Ok(());
    };
    let job_id = canonical_uuid(&job_id).ok_or(INVALID_RESPONSE)?;
    cloud.confirm_session(revision)?;
    let response = send_json(
        cloud
            .client
            .post(endpoint(
                &session.project,
                &format!("{JOBS_PATH}/{job_id}/ack"),
            ))
            .header("apikey", session.publishable_key.clone())
            .header(AUTHORIZATION, session.authorization.clone()),
        Some(&json!({ "idempotencyKey": key })),
    )
    .await?;
    let status = response.status();
    let body = read_bounded(response, 1024).await?;
    cloud.confirm_session(revision)?;
    if !status.is_success()
        || serde_json::from_slice::<Value>(&body)
            .ok()
            .as_ref()
            .and_then(|reply| reply.get("acknowledged"))
            .and_then(Value::as_bool)
            != Some(true)
    {
        return Err("The saved segment could not be confirmed by the cloud. Resume to retry without regenerating it.".into());
    }
    let db = library.clone();
    let (project, user) = (session.project_origin.clone(), session.user_id.clone());
    on_database(move || db.mark_chunk_acknowledged(&project, &user, &key)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::{publishable_key, transport_builder};
    use reqwest::header::HeaderValue;
    use rusqlite::Connection;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };
    use url::Url;
    use uuid::Uuid;

    fn request(socket: &mut TcpStream) -> (String, Value) {
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(socket);
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        let mut length = 0;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                break;
            }
            if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let path = first.split_ascii_whitespace().nth(1).unwrap().to_owned();
        (path, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    fn respond(socket: &mut TcpStream, status: &str, headers: &str, body: Value) {
        let body = body.to_string();
        write!(
            socket,
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    }

    #[test]
    fn two_video_segments_resume_through_quota_and_reclaim_only_committed_drafts() {
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("test.sqlite3");
            let mut library = Library::initialize(path.clone()).unwrap();
            let course = library.create_course(serde_json::from_value(json!({
                "title": "Existing course", "creator": "Fixture",
                "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
                "chapters": [{ "title": "Original chapter", "startSeconds": 0, "endSeconds": 150 }]
            })).unwrap(), None).unwrap();
            let lesson = &course.lessons[0].id;
            let course = &course.summary.id;
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut cloud = CloudState::new().unwrap();
            cloud.client = transport_builder().build().unwrap();
            let session = Arc::new(Session {
                project: Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap(),
                project_origin: "https://abcdefghijklmnopqrst.supabase.co".into(),
                user_id: Uuid::new_v4().to_string(),
                email: "test@example.invalid".into(),
                publishable_key: publishable_key("sb_publishable_test").unwrap(),
                authorization: HeaderValue::from_static("Bearer auth.test.token"),
                expires_at: Instant::now() + Duration::from_secs(30),
            });
            cloud.lock_session().unwrap().active = Some(Arc::clone(&session));
            let test_db = path.clone();
            let server = thread::spawn(move || {
                let job_ids = [Uuid::new_v4().to_string(), Uuid::new_v4().to_string()];
                let mut pending = Vec::new();
                let order = [
                    "caps", "video", "create", "step", "ack", "quota", "video", "create", "step",
                    "ack",
                ];
                for action in order {
                    let (mut socket, _) = listener.accept().unwrap();
                    let (route, input) = request(&mut socket);
                    let response = match action {
                        "caps" => {
                            assert_eq!(route, super::super::CAPABILITIES_PATH);
                            json!({"chapterQuizV1": true, "videoEvidenceV1": true, "chunkResultAckV1": true})
                        }
                        "quota" => {
                            assert_eq!(route, VIDEO_EVIDENCE_PATH);
                            assert_eq!(input["startMs"], 120_000);
                            respond(
                                &mut socket,
                                "429 Too Many Requests",
                                "Retry-After: 120\r\n",
                                json!({"error": {"code": "QUOTA_EXHAUSTED"}}),
                            );
                            continue;
                        }
                        "video" => {
                            assert_eq!(route, VIDEO_EVIDENCE_PATH);
                            let start = pending.len() as i64 * 120_000;
                            assert_eq!(input["startMs"], start);
                            assert_eq!(input["endMs"], (start + 120_000).min(150_000));
                            json!({"evidence": [{"startMs": start+1000, "endMs": start+4000, "text": "Observed fact."}]})
                        }
                        "create" => {
                            assert_eq!(route, JOBS_PATH);
                            assert_eq!(input["reclaimAfterSave"], true);
                            let id = &job_ids[pending.len()];
                            pending.push(input);
                            json!({"job": {"id": id, "status": "queued", "attempts": 0, "result": null, "retryAt": null}})
                        }
                        "step" => {
                            let index = pending.len() - 1;
                            let id = &job_ids[index];
                            assert_eq!(route, format!("{JOBS_PATH}/{id}/step"));
                            let cue = &pending[index]["input"]["cues"][0]["id"];
                            let quiz = (0..3).map(|question| json!({
                                "prompt": format!("Question {question} from segment {index}?"),
                                "options": ["A", "B", "C", "D"], "correctIndex": 0,
                                "explanation": "Observed fact.", "evidenceIds": [cue],
                            })).collect::<Vec<_>>();
                            json!({"job": {"id": id, "status": "ready", "attempts": 1, "retryAt": null,
                                "result": {"title": format!("Part {index}"), "summary": "Overview",
                                    "objectives": ["Recall it"], "sections": [{"heading": "Fact",
                                        "body": "Observed fact.", "evidenceIds": [cue]}], "quiz": quiz}}})
                        }
                        "ack" => {
                            let index = pending.len() - 1;
                            let id = &job_ids[index];
                            assert_eq!(route, format!("{JOBS_PATH}/{id}/ack"));
                            assert_eq!(
                                input,
                                json!({"idempotencyKey": pending[index]["idempotencyKey"]})
                            );
                            let durably_saved: bool = Connection::open(&test_db).unwrap().query_row(
                                "SELECT EXISTS (SELECT 1 FROM chapter_chunks WHERE job_id = ?1 AND status = 'ready' AND result IS NOT NULL)",
                                [id], |row| row.get(0)).unwrap();
                            assert!(durably_saved);
                            json!({"acknowledged": true})
                        }
                        _ => unreachable!(),
                    };
                    respond(&mut socket, "200 OK", "", response);
                }
            });
            for completed in [0, 0, 1] {
                let status = step(&cloud, &library, course, lesson, 0, &session, true)
                    .await
                    .unwrap();
                assert_eq!(status.completed, completed);
            }
            let pause = step(&cloud, &library, course, lesson, 0, &session, true)
                .await
                .unwrap();
            assert_eq!(pause.status, "paused");
            assert!(pause.retry_at.is_some());
            assert_eq!(pause.completed, 1);
            library = Library::initialize(path.clone()).unwrap();
            let wait = step(&cloud, &library, course, lesson, 0, &session, true)
                .await
                .unwrap();
            assert_eq!(wait.status, "paused");
            Connection::open(path).unwrap().execute(
                "UPDATE chapter_chunks SET retry_at = '2000-01-01T00:00:00.000Z' WHERE retry_at IS NOT NULL",
                [],
            ).unwrap();
            for expected in ["running", "running", "ready"] {
                let status = step(&cloud, &library, course, lesson, 0, &session, true)
                    .await
                    .unwrap();
                assert_eq!(status.status, expected);
            }
            server.join().unwrap();
            let draft = library
                .latest_generation_draft(course, lesson)
                .unwrap()
                .unwrap();
            assert_eq!(draft["title"], "Original chapter");
            assert_eq!(draft["sections"].as_array().unwrap().len(), 2);
            let quiz = serde_json::to_value(library.lesson_quiz(course, lesson).unwrap().unwrap())
                .unwrap();
            let score = library
                .grade_lesson_quiz(
                    course,
                    lesson,
                    quiz["quizId"].as_str().unwrap(),
                    &Uuid::new_v4().to_string(),
                    &[0; 5],
                )
                .unwrap();
            assert_eq!(serde_json::to_value(score).unwrap()["correct"], 5);
            let id = draft["sections"][1]["evidenceIds"][0]
                .as_str()
                .unwrap()
                .to_owned();
            let citations = library.draft_citations(course, lesson, &[id]).unwrap();
            assert_eq!(citations[0]["startMs"], 121_000);
            assert_eq!(citations[0]["aiDerived"], true);
        });
    }
}
