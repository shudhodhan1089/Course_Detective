use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use reqwest::{
    header::{HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE},
    redirect::Policy,
    Client, ClientBuilder, Method, RequestBuilder, Response, StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::State;
use url::Url;
use uuid::Uuid;

use crate::library::{Library, LibraryError};

const JOBS_PATH: &str = "/functions/v1/generation/jobs";
const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_RESPONSE_BYTES: usize = 288 * 1024;
const MAX_AUTH_RESPONSE_BYTES: usize = 32 * 1024;
const SIGN_IN_AGAIN: &str = "Sign in to the cloud again to continue.";
const INVALID_RESPONSE: &str = "The cloud returned an unexpected response.";
const LOCAL_ERROR: &str = "The local library could not complete the operation.";

pub struct CloudState {
    client: Client,
    session: Mutex<SessionState>,
}

#[derive(Default)]
struct SessionState {
    revision: u64,
    active: Option<Arc<Session>>,
}

struct Session {
    project: Url,
    project_origin: String,
    user_id: String,
    email: String,
    publishable_key: HeaderValue,
    authorization: HeaderValue,
    expires_at: Instant,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    project_url: String,
    email: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignInInput {
    project_url: String,
    publishable_key: String,
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct AuthReply {
    access_token: String,
    expires_in: u64,
    user: AuthUser,
}

#[derive(Deserialize)]
struct AuthUser {
    id: String,
    email: String,
    #[serde(default)]
    is_anonymous: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationAction {
    Read,
    Create,
    Step,
    Cancel,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum JobStatus {
    Queued,
    Generating,
    PausedQuota,
    Ready,
    Failed,
    Cancelled,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerationJob {
    id: String,
    status: JobStatus,
    result: Option<Value>,
    retry_at: Option<String>,
    attempts: u32,
}

#[derive(Deserialize)]
struct WireReply {
    job: Option<GenerationJob>,
    error: Option<WireError>,
}

#[derive(Deserialize)]
struct WireError {
    code: String,
}

#[derive(Serialize)]
pub struct GenerationReply {
    job: Option<GenerationJob>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl CloudState {
    pub fn new() -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: transport_builder().https_only(true).build()?,
            session: Mutex::new(SessionState::default()),
        })
    }

    fn lock_session(&self) -> Result<MutexGuard<'_, SessionState>, String> {
        self.session.lock().map_err(|_| SIGN_IN_AGAIN.to_owned())
    }

    fn current(&self) -> Result<(u64, Option<Arc<Session>>), String> {
        let mut state = self.lock_session()?;
        if state
            .active
            .as_ref()
            .is_some_and(|session| session.expires_at <= Instant::now())
        {
            state.clear();
        }
        Ok((state.revision, state.active.clone()))
    }

    fn confirm_session(&self, revision: u64) -> Result<(), String> {
        let (current, session) = self.current()?;
        if current != revision || session.is_none() {
            return Err(SIGN_IN_AGAIN.to_owned());
        }
        Ok(())
    }
}

fn transport_builder() -> ClientBuilder {
    Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        .redirect(Policy::none())
        .no_proxy()
}

impl SessionState {
    fn clear(&mut self) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        self.active = None;
        self.revision
    }
}

impl Session {
    fn view(&self) -> SessionView {
        SessionView {
            project_url: self.project_origin.clone(),
            email: self.email.clone(),
        }
    }
}

#[tauri::command]
pub fn cloud_session_status(cloud: State<'_, CloudState>) -> Result<Option<SessionView>, String> {
    Ok(cloud.current()?.1.map(|session| session.view()))
}

#[tauri::command]
pub async fn cloud_sign_in(
    cloud: State<'_, CloudState>,
    input: SignInInput,
) -> Result<SessionView, String> {
    let project = project_url(&input.project_url)?;
    let key = publishable_key(&input.publishable_key)?;
    let email = input.email.trim();
    if !valid_email(email) || input.password.is_empty() || input.password.len() > 1024 {
        return Err("Enter the email and password for your cloud account.".to_owned());
    }

    let credentials = json!({ "email": email, "password": input.password });
    let mut endpoint = endpoint(&project, "/auth/v1/token");
    endpoint.set_query(Some("grant_type=password"));
    let revision = cloud.lock_session()?.clear();
    let response = send_json(
        cloud
            .client
            .post(endpoint)
            .header("apikey", key.clone())
            .timeout(Duration::from_secs(15)),
        Some(&credentials),
    )
    .await?;

    if response.status().is_redirection() {
        return Err("The cloud tried to redirect sign-in. Check the project URL.".to_owned());
    }
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        return Err("Cloud sign-in is rate limited. Try again later.".to_owned());
    }
    if [400, 401, 403, 422].contains(&response.status().as_u16()) {
        return Err("Cloud sign-in failed. Check the project and account details.".to_owned());
    }
    if !response.status().is_success() {
        return Err("Cloud sign-in is unavailable. Try again later.".to_owned());
    }

    let body = read_bounded(response, MAX_AUTH_RESPONSE_BYTES).await?;
    let auth: AuthReply = serde_json::from_slice(&body).map_err(|_| INVALID_RESPONSE.to_owned())?;
    let session = session_from_auth(project, key, auth)?;
    let view = session.view();
    let mut state = cloud.lock_session()?;
    if state.revision != revision {
        return Err("This sign-in was replaced by a more recent action.".to_owned());
    }
    state.active = Some(Arc::new(session));
    Ok(view)
}

#[tauri::command]
pub fn cloud_sign_out(cloud: State<'_, CloudState>) -> Result<(), String> {
    cloud.lock_session()?.clear();
    Ok(())
}

#[tauri::command]
pub async fn cloud_generation(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    action: GenerationAction,
    consent: Option<bool>,
) -> Result<GenerationReply, String> {
    generation(
        &cloud,
        library.inner().clone(),
        course_id,
        lesson_id,
        action,
        consent.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub async fn local_generation_draft(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
) -> Result<Option<Value>, String> {
    let library = library.inner().clone();
    on_database(move || library.latest_generation_draft(&course_id, &lesson_id)).await
}

#[tauri::command]
pub async fn local_draft_citations(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    evidence_ids: Vec<String>,
) -> Result<Vec<Value>, String> {
    let library = library.inner().clone();
    on_database(move || library.draft_citations(&course_id, &lesson_id, &evidence_ids)).await
}

async fn generation(
    cloud: &CloudState,
    library: Library,
    course_id: String,
    lesson_id: String,
    action: GenerationAction,
    consent: bool,
) -> Result<GenerationReply, String> {
    if matches!(action, GenerationAction::Create) && !consent {
        return Err("Confirm consent before sending lesson captions to cloud AI.".to_owned());
    }
    let (revision, session) = cloud.current()?;
    let Some(session) = session else {
        return Err(SIGN_IN_AGAIN.to_owned());
    };

    let database = library.clone();
    let local_course = course_id.clone();
    let local_lesson = lesson_id.clone();
    let local_session = Arc::clone(&session);
    let (checkpoint, source) = on_database(move || {
        let project = &local_session.project_origin;
        let user = &local_session.user_id;
        if matches!(action, GenerationAction::Create) {
            let source = database.generation_input(&local_course, &local_lesson)?;
            let checkpoint = database.prepare_generation_checkpoint(
                &local_course,
                &local_lesson,
                project,
                user,
            )?;
            return Ok((Some(checkpoint), Some(source)));
        }
        let checkpoint =
            database.load_generation_checkpoint(&local_course, &local_lesson, project, user)?;
        Ok((checkpoint, None))
    })
    .await?;

    let Some(checkpoint) = checkpoint else {
        return missing_checkpoint(action);
    };
    let (method, path, body) = match (checkpoint.job_id.as_deref(), action, source) {
        (Some(job_id), action, _) => {
            let id = canonical_uuid(job_id).ok_or_else(|| LOCAL_ERROR.to_owned())?;
            let path = format!("{JOBS_PATH}/{id}");
            match action {
                GenerationAction::Read | GenerationAction::Create => (Method::GET, path, None),
                GenerationAction::Step => (Method::POST, format!("{path}/step"), None),
                GenerationAction::Cancel => (Method::POST, format!("{path}/cancel"), None),
            }
        }
        (None, GenerationAction::Create, Some(input)) => (
            Method::POST,
            JOBS_PATH.to_owned(),
            Some(json!({ "idempotencyKey": checkpoint.idempotency_key, "input": input })),
        ),
        _ => return missing_checkpoint(action),
    };

    cloud.confirm_session(revision)?;
    let response = send_json(
        cloud
            .client
            .request(method, endpoint(&session.project, &path))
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
        return Err(SIGN_IN_AGAIN.to_owned());
    }
    if status.is_redirection() {
        return Err("The cloud refused the request with a redirect.".to_owned());
    }
    let bytes = read_bounded(response, MAX_RESPONSE_BYTES).await?;
    let reply = decode_generation_reply(status, &bytes, checkpoint.job_id.as_deref())?;
    cloud.confirm_session(revision)?;
    if let Some(job) = &reply.job {
        let snapshot = serde_json::to_value(job).map_err(|_| INVALID_RESPONSE.to_owned())?;
        on_database(move || {
            library.save_generation_checkpoint(
                &course_id,
                &lesson_id,
                &session.project_origin,
                &session.user_id,
                &checkpoint.idempotency_key,
                &snapshot,
            )
        })
        .await?;
        cloud.confirm_session(revision)?;
    }
    Ok(reply)
}

fn missing_checkpoint(action: GenerationAction) -> Result<GenerationReply, String> {
    if matches!(action, GenerationAction::Read) {
        Ok(GenerationReply {
            job: None,
            error: None,
        })
    } else {
        Err("Start a cloud drafting job for this lesson first.".to_owned())
    }
}

fn decode_generation_reply(
    status: StatusCode,
    bytes: &[u8],
    expected_id: Option<&str>,
) -> Result<GenerationReply, String> {
    let parsed = serde_json::from_slice::<WireReply>(bytes);
    if status.is_success() {
        let wire = parsed.map_err(|_| INVALID_RESPONSE.to_owned())?;
        return Ok(GenerationReply {
            job: Some(checked_job(
                wire.job.ok_or_else(|| INVALID_RESPONSE.to_owned())?,
                expected_id,
            )?),
            error: None,
        });
    }

    // These statuses can carry a committed provider job snapshot alongside the error.
    let accepts_snapshot = matches!(status.as_u16(), 422 | 429 | 502);
    let (job, code) = match parsed {
        Ok(wire) => (
            if accepts_snapshot {
                wire.job
                    .map(|job| checked_job(job, expected_id))
                    .transpose()?
            } else {
                None
            },
            wire.error.map(|error| error.code),
        ),
        Err(_) => (None, None),
    };
    Ok(GenerationReply {
        job,
        error: Some(generation_error(status, code.as_deref()).to_owned()),
    })
}

fn checked_job(mut job: GenerationJob, expected_id: Option<&str>) -> Result<GenerationJob, String> {
    let id = canonical_uuid(&job.id).ok_or_else(|| INVALID_RESPONSE.to_owned())?;
    if expected_id.is_some_and(|expected| canonical_uuid(expected).as_deref() != Some(id.as_str()))
        || job.attempts > 3
        || (job.status == JobStatus::Ready && job.result.is_none())
        || job
            .result
            .as_ref()
            .is_some_and(|result| !result.is_object())
        || job.retry_at.as_ref().is_some_and(|time| time.len() > 64)
    {
        return Err(INVALID_RESPONSE.to_owned());
    }
    job.id = id;
    Ok(job)
}

fn generation_error(status: StatusCode, code: Option<&str>) -> &'static str {
    match (status.as_u16(), code) {
        (401, _) => SIGN_IN_AGAIN,
        (403, Some("EXPIRED")) => {
            "The cloud account expired. Your local learning material is still available."
        }
        (403, _) => "The cloud refused access. Check the project and account.",
        (404, Some("NOT_FOUND")) => {
            "This cloud job is unavailable. A saved local draft remains available."
        }
        (404, _) => "The cloud generation service is unavailable in this project.",
        (409, _) => {
            "The cloud job changed or another job is active. Refresh its status and try again."
        }
        (400 | 422, _) => "The cloud could not validate this lesson input or output.",
        (429, _) => "Generation is paused because the free quota is exhausted.",
        (507, _) => "The free cloud storage budget has been reached.",
        (503, Some("GENERATION_DISABLED")) => "Cloud generation is disabled for this project.",
        _ => "The cloud could not complete the request. Try again later.",
    }
}

fn project_url(raw: &str) -> Result<Url, String> {
    let raw = raw.trim();
    let raw = raw.strip_suffix('/').unwrap_or(raw);
    let example = "Enter a hosted project URL like https://your-project-ref.supabase.co.";
    let project_ref = raw
        .strip_prefix("https://")
        .and_then(|host| host.strip_suffix(".supabase.co"))
        .ok_or_else(|| example.to_owned())?;
    if project_ref.len() != 20
        || !project_ref
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        return Err(example.to_owned());
    }
    Url::parse(raw).map_err(|_| example.to_owned())
}

fn publishable_key(raw: &str) -> Result<HeaderValue, String> {
    let raw = raw.trim();
    let valid = raw
        .strip_prefix("sb_publishable_")
        .is_some_and(|key| !key.is_empty() && key.len() <= 240 && key.bytes().all(is_url_safe));
    if !valid {
        return Err("Enter the project's Supabase publishable key.".to_owned());
    }
    sensitive_header(raw)
}

fn valid_email(value: &str) -> bool {
    value.len() <= 254 && value.contains('@') && !value.chars().any(char::is_whitespace)
}

fn is_url_safe(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}

fn sensitive_header(raw: &str) -> Result<HeaderValue, String> {
    let mut value = HeaderValue::from_str(raw).map_err(|_| INVALID_RESPONSE.to_owned())?;
    value.set_sensitive(true);
    Ok(value)
}

fn session_from_auth(project: Url, key: HeaderValue, auth: AuthReply) -> Result<Session, String> {
    if auth.user.is_anonymous || !valid_email(&auth.user.email) || auth.expires_in == 0 {
        return Err(INVALID_RESPONSE.to_owned());
    }
    let token = &auth.access_token;
    if token.len() > 8192
        || token.split('.').count() != 3
        || !token
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(is_url_safe))
    {
        return Err(INVALID_RESPONSE.to_owned());
    }
    let expires_at = Instant::now()
        .checked_add(Duration::from_secs(auth.expires_in))
        .ok_or_else(|| INVALID_RESPONSE.to_owned())?;
    Ok(Session {
        project_origin: project.origin().ascii_serialization(),
        project,
        user_id: canonical_uuid(&auth.user.id).ok_or_else(|| INVALID_RESPONSE.to_owned())?,
        email: auth.user.email,
        publishable_key: key,
        authorization: sensitive_header(&format!("Bearer {token}"))?,
        expires_at,
    })
}

fn canonical_uuid(value: &str) -> Option<String> {
    Uuid::parse_str(value).ok().map(|id| id.to_string())
}

fn endpoint(project: &Url, path: &str) -> Url {
    let mut endpoint = project.clone();
    endpoint.set_path(path);
    endpoint
}

async fn send_json(request: RequestBuilder, body: Option<&Value>) -> Result<Response, String> {
    let request = request.header(ACCEPT, "application/json");
    let request = if let Some(value) = body {
        let bytes = serde_json::to_vec(value)
            .map_err(|_| "The cloud request could not be prepared.".to_owned())?;
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(
                "The selected lesson has too much caption text for a single cloud request."
                    .to_owned(),
            );
        }
        request.header(CONTENT_TYPE, "application/json").body(bytes)
    } else {
        request
    };
    request.send().await.map_err(network_error)
}

async fn read_bounded(mut response: Response, limit: usize) -> Result<Vec<u8>, String> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(INVALID_RESPONSE.to_owned());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if chunk.len() > limit - body.len() {
            return Err(INVALID_RESPONSE.to_owned());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn network_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "The cloud request timed out. Refresh the job status before retrying.".to_owned()
    } else {
        "The cloud service could not be reached. Check your connection and try again.".to_owned()
    }
}

async fn on_database<T: Send + 'static>(
    command: impl FnOnce() -> Result<T, LibraryError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(command)
        .await
        .map_err(|_| LOCAL_ERROR.to_owned())?
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    const PROJECT: &str = "https://abcdefghij0123456789.supabase.co";
    const JOB_ID: &str = "00000000-0000-4000-a000-000000000001";

    #[test]
    fn permits_only_hosted_projects_and_publishable_keys() {
        let origin = project_url(&format!(" {PROJECT}/ ")).unwrap();
        assert_eq!(origin.origin().ascii_serialization(), PROJECT);
        for invalid in [
            "http://abcdefghij0123456789.supabase.co",
            "https://ABCDEfghij0123456789.supabase.co",
            "https://abcdefghij0123456789.supabase.co:443",
            "https://abcdefghij0123456789.supabase.co/prefix",
            "https://abcdefghij0123456789.supabase.co.evil.test",
            "https://evil.test@abcdefghij0123456789.supabase.co",
            "https://abcdefghij0123456789.supabase.co/?next=evil.test",
            "https://127.0.0.1",
        ] {
            assert!(project_url(invalid).is_err(), "accepted {invalid}");
        }
        assert!(publishable_key("sb_publishable_test-key_1")
            .unwrap()
            .is_sensitive());
        assert!(publishable_key("sb_secret_test").is_err());
        assert!(publishable_key("sb_publishable_\r\nextra").is_err());
        assert!(publishable_key("header.payload.signature").is_err());
    }

    #[test]
    fn session_view_keeps_credentials_private_and_drops_expired_tokens() {
        let cloud = CloudState::new().unwrap();
        let session = session_from_auth(
            project_url(PROJECT).unwrap(),
            publishable_key("sb_publishable_test").unwrap(),
            AuthReply {
                access_token: "auth.test.token".to_owned(),
                expires_in: 30,
                user: AuthUser {
                    id: JOB_ID.to_owned(),
                    email: "learner@example.test".to_owned(),
                    is_anonymous: false,
                },
            },
        )
        .unwrap();
        assert!(session.authorization.is_sensitive());
        assert_eq!(
            serde_json::to_value(session.view()).unwrap(),
            json!({ "projectUrl": PROJECT, "email": "learner@example.test" }),
        );
        cloud.lock_session().unwrap().active = Some(Arc::new(Session {
            expires_at: Instant::now(),
            ..session
        }));
        assert!(cloud.current().unwrap().1.is_none());
    }

    fn reply_bytes(status: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "job": { "id": JOB_ID, "status": status, "attempts": 1,
                     "result": null, "retryAt": "2026-12-13T00:05:00Z" },
            "error": { "code": "QUOTA_EXHAUSTED", "message": "private provider details" }
        }))
        .unwrap()
    }

    #[test]
    fn retains_an_error_checkpoint_and_validates_job_identity() {
        let body = reply_bytes("paused_quota");
        let reply =
            decode_generation_reply(StatusCode::TOO_MANY_REQUESTS, &body, Some(JOB_ID)).unwrap();
        assert_eq!(reply.job.unwrap().status, JobStatus::PausedQuota);
        assert!(!reply.error.unwrap().contains("private provider details"));
        assert!(decode_generation_reply(StatusCode::OK, &body, Some("wrong id")).is_err());
        assert!(decode_generation_reply(StatusCode::OK, &reply_bytes("ready"), None).is_err());
        let expired = decode_generation_reply(
            StatusCode::FORBIDDEN,
            br#"{"error":{"code":"EXPIRED"}}"#,
            Some(JOB_ID),
        )
        .unwrap();
        assert!(expired.job.is_none());
        assert!(expired.error.unwrap().contains("expired"));
    }

    #[test]
    fn local_transport_refuses_redirects_and_overlong_chunked_responses() {
        tauri::async_runtime::block_on(async {
            let client = transport_builder().build().unwrap();
            let redirect = b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let (url, server) = serve_once(redirect);
            let response = client.get(url).send().await.unwrap();
            assert_eq!(response.status(), StatusCode::FOUND);
            server.join().unwrap();

            let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n4\r\nabcd\r\n4\r\nefgh\r\n0\r\n\r\n";
            let (url, server) = serve_once(chunked);
            let response = client.get(url).send().await.unwrap();
            assert_eq!(
                read_bounded(response, 7).await.unwrap_err(),
                INVALID_RESPONSE
            );
            server.join().unwrap();
        });
    }

    fn serve_once(response: &'static [u8]) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() != 0 && line != "\r\n" {
                line.clear();
            }
            socket.write_all(response).unwrap();
        });
        (url, server)
    }
}
