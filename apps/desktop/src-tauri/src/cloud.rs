use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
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

use crate::library::{
    tutor::{TutorReply, VideoTutorReply},
    video_study::StudyWindow,
    CourseGenerationProgress, Library, LibraryError, MAX_EVIDENCE_BYTES,
};

pub mod account;
pub mod chapter_chunks;
mod managed_auth;
pub mod recovery;
pub mod sync;

const JOBS_PATH: &str = "/functions/v1/generation/jobs";
const CAPABILITIES_PATH: &str = "/functions/v1/generation/capabilities";
const TUTOR_PATH: &str = "/functions/v1/generation/tutor";
const VIDEO_TUTOR_PATH: &str = "/functions/v1/generation/tutor/video";
const VIDEO_EVIDENCE_PATH: &str = "/functions/v1/generation/video-evidence";
const QUIZ_FLAG_BYTES: usize = ",\"includeQuiz\":true".len();
const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_RESPONSE_BYTES: usize = 288 * 1024;
const MAX_AUTH_RESPONSE_BYTES: usize = 32 * 1024;
const SIGN_IN_AGAIN: &str = "Sign in to the cloud again to continue.";
const INVALID_RESPONSE: &str = "The cloud returned an unexpected response.";
const LOCAL_ERROR: &str = "The local library could not complete the operation.";

pub struct CloudState {
    client: Client,
    session: Mutex<SessionState>,
    course_step_running: AtomicBool,
    sync_running: AtomicBool,
}

#[derive(Default)]
struct SessionState {
    revision: u64,
    active: Option<Arc<Session>>,
    generation_capabilities: Option<GenerationCapabilities>,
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

struct GenerationOptions {
    consent: bool,
    // Only the course-run command accepts consent for neighboring chapters.
    course_session_revision: Option<u64>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GenerationCapabilities {
    chapter_context_v1: bool,
    chapter_quiz_v1: bool,
    tutor_v1: bool,
    video_tutor_v1: bool,
    video_evidence_v1: bool,
    chunk_result_ack_v1: bool,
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseGenerationView {
    session_revision: u64,
    progress: CourseGenerationProgress,
    advanced: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

struct CourseStepGuard<'a>(&'a AtomicBool);

impl Drop for CourseStepGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl CloudState {
    pub fn new() -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: transport_builder().https_only(true).build()?,
            session: Mutex::new(SessionState::default()),
            course_step_running: AtomicBool::new(false),
            sync_running: AtomicBool::new(false),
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

    async fn generation_capabilities(
        &self,
        revision: u64,
        session: &Session,
    ) -> Result<GenerationCapabilities, String> {
        self.confirm_session(revision)?;
        {
            let state = self.lock_session()?;
            if state.revision != revision {
                return Err(SIGN_IN_AGAIN.to_owned());
            }
            if let Some(supported) = state.generation_capabilities {
                return Ok(supported);
            }
        }
        let response = send_json(
            self.client
                .get(endpoint(&session.project, CAPABILITIES_PATH))
                .header("apikey", session.publishable_key.clone())
                .header(AUTHORIZATION, session.authorization.clone()),
            None,
        )
        .await?;
        let supported = match response.status() {
            StatusCode::NOT_FOUND => GenerationCapabilities::default(),
            StatusCode::UNAUTHORIZED => {
                let mut state = self.lock_session()?;
                if state.revision == revision {
                    state.clear();
                }
                return Err(SIGN_IN_AGAIN.to_owned());
            }
            StatusCode::OK => {
                let body = read_bounded(response, 1024).await?;
                serde_json::from_slice::<GenerationCapabilities>(&body)
                    .map_err(|_| INVALID_RESPONSE.to_owned())?
            }
            _ => {
                return Err(
                    "Could not check the cloud project's generation capabilities.".to_owned(),
                )
            }
        };
        self.confirm_session(revision)?;
        let mut state = self.lock_session()?;
        if state.revision != revision {
            return Err(SIGN_IN_AGAIN.to_owned());
        }
        state.generation_capabilities = Some(supported);
        Ok(supported)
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
        self.generation_capabilities = None;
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
    if cloud_connection_mode() != "developer" {
        return Err("Use your CourseDetective account to sign in.".to_owned());
    }
    let project = project_url(&input.project_url)?;
    let key = publishable_key(&input.publishable_key)?;
    managed_auth::sign_in(&cloud, project, key, &input.email, &input.password).await
}

#[tauri::command]
pub fn cloud_connection_mode() -> &'static str {
    if managed_auth::configured().is_ok() {
        "managed"
    } else if cfg!(debug_assertions) {
        "developer"
    } else {
        "unavailable"
    }
}

#[tauri::command]
pub async fn cloud_sign_in_managed(
    cloud: State<'_, CloudState>,
    email: String,
    password: String,
) -> Result<SessionView, String> {
    let (project, key) = managed_auth::configured()?;
    managed_auth::sign_in(&cloud, project, key, &email, &password).await
}

#[tauri::command]
pub async fn cloud_sign_up_managed(
    cloud: State<'_, CloudState>,
    email: String,
    password: String,
) -> Result<(), String> {
    let (project, key) = managed_auth::configured()?;
    managed_auth::sign_up(&cloud, &project, &key, &email, &password).await
}

#[tauri::command]
pub fn cloud_sign_out(cloud: State<'_, CloudState>) -> Result<(), String> {
    cloud.lock_session()?.clear();
    Ok(())
}

#[tauri::command]
pub async fn lesson_tutor_available(cloud: State<'_, CloudState>) -> Result<bool, String> {
    let (revision, session) = cloud.current()?;
    let Some(session) = session else {
        return Ok(false);
    };
    Ok(cloud
        .generation_capabilities(revision, &session)
        .await?
        .tutor_v1)
}

#[tauri::command]
pub async fn video_tutor_available(cloud: State<'_, CloudState>) -> Result<bool, String> {
    let (revision, session) = cloud.current()?;
    let Some(session) = session else {
        return Ok(false);
    };
    Ok(cloud
        .generation_capabilities(revision, &session)
        .await?
        .video_tutor_v1)
}

#[tauri::command]
pub async fn video_study_available(cloud: State<'_, CloudState>) -> Result<bool, String> {
    let (revision, session) = cloud.current()?;
    let Some(session) = session else {
        return Ok(false);
    };
    Ok(cloud
        .generation_capabilities(revision, &session)
        .await?
        .video_evidence_v1)
}

#[tauri::command]
pub async fn local_video_study_window(
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
) -> Result<Option<StudyWindow>, String> {
    let library = library.inner().clone();
    on_database(move || library.saved_video_study_window(&course_id, &lesson_id)).await
}

#[tauri::command]
pub async fn analyze_video_study_window(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    start_ms: Option<i64>,
    consent: bool,
) -> Result<StudyWindow, String> {
    if !consent {
        return Err("Confirm consent before sending a video window to Gemini.".to_owned());
    }
    let (revision, session) = cloud.current()?;
    let session = session.ok_or_else(|| SIGN_IN_AGAIN.to_owned())?;
    let library = library.inner().clone();
    let read = library.clone();
    let course = course_id.clone();
    let lesson = lesson_id.clone();
    if let Some(saved) =
        on_database(move || read.saved_video_study_window(&course, &lesson)).await?
    {
        return Ok(saved);
    }
    if !cloud
        .generation_capabilities(revision, &session)
        .await?
        .video_evidence_v1
    {
        return Err("Video study previews are unavailable for this account.".to_owned());
    }
    let read = library.clone();
    let course = course_id.clone();
    let lesson = lesson_id.clone();
    let window = on_database(move || read.video_study_window(&course, &lesson, start_ms)).await?;
    let mut input = serde_json::to_value(&window).map_err(|_| LOCAL_ERROR.to_owned())?;
    input["consent"] = Value::Bool(true);
    cloud.confirm_session(revision)?;
    let evidence = request_study(&cloud, &session, revision, VIDEO_EVIDENCE_PATH, &input).await?;
    cloud.confirm_session(revision)?;
    on_database(move || {
        library.save_video_study_evidence(&course_id, &lesson_id, &window, &evidence)?;
        library
            .saved_video_study_window(&course_id, &lesson_id)?
            .ok_or_else(|| "Could not reopen the video evidence.".into())
    })
    .await
}

#[tauri::command]
pub async fn ask_lesson_tutor(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    question: String,
    consent: bool,
) -> Result<TutorReply, String> {
    if !consent {
        return Err(
            "Confirm consent before sharing your question and selected captions.".to_owned(),
        );
    }
    let (revision, session) = cloud.current()?;
    let session = session.ok_or_else(|| SIGN_IN_AGAIN.to_owned())?;
    let library = library.inner().clone();
    let input =
        on_database(move || library.lesson_tutor_input(&course_id, &lesson_id, &question)).await?;
    cloud.confirm_session(revision)?;
    if !input.has_evidence() {
        return Ok(TutorReply::default());
    }
    if !cloud
        .generation_capabilities(revision, &session)
        .await?
        .tutor_v1
    {
        return Err("The tutor is unavailable in this cloud project.".to_owned());
    }
    cloud.confirm_session(revision)?;
    let bytes = request_study(&cloud, &session, revision, TUTOR_PATH, &input).await;
    cloud.confirm_session(revision)?;
    input
        .validate_reply(&bytes?)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn ask_video_tutor(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    course_id: String,
    lesson_id: String,
    question: String,
    start_ms: Option<i64>,
    consent: bool,
) -> Result<VideoTutorReply, String> {
    if !consent {
        return Err("Confirm consent before sharing the video link and your question.".to_owned());
    }
    let (revision, session) = cloud.current()?;
    let session = session.ok_or_else(|| SIGN_IN_AGAIN.to_owned())?;
    let library = library.inner().clone();
    let input =
        on_database(move || library.video_tutor_input(&course_id, &lesson_id, &question, start_ms))
            .await?;
    if !cloud
        .generation_capabilities(revision, &session)
        .await?
        .video_tutor_v1
    {
        return Err("Link-only Ask Tutor is unavailable for this account.".to_owned());
    }
    cloud.confirm_session(revision)?;
    let bytes = request_study(&cloud, &session, revision, VIDEO_TUTOR_PATH, &input).await;
    cloud.confirm_session(revision)?;
    input
        .validate_reply(&bytes?)
        .map_err(|error| error.to_string())
}

async fn request_study(
    cloud: &CloudState,
    session: &Session,
    revision: u64,
    path: &str,
    input: &impl Serialize,
) -> Result<Vec<u8>, String> {
    let analysis = path == VIDEO_EVIDENCE_PATH;
    let body = serde_json::to_value(input)
        .map_err(|_| "The cloud study request could not be prepared.".to_owned())?;
    let response = send_json(
        cloud
            .client
            .post(endpoint(&session.project, path))
            .header("apikey", session.publishable_key.clone())
            .header(AUTHORIZATION, session.authorization.clone()),
        Some(&body),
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
    if status == StatusCode::TOO_MANY_REQUESTS {
        let seconds = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|seconds| (1..=90_000).contains(seconds));
        let stage = if analysis {
            "Video analysis"
        } else {
            "The tutor"
        };
        return Err(match seconds {
            Some(seconds) if seconds < 60 => {
                format!("{stage} reached its free limit. Try again in {seconds} seconds.")
            }
            Some(seconds) => format!(
                "{stage} reached its free limit. Try again in {} minutes.",
                seconds.div_ceil(60)
            ),
            None => format!("{stage} reached its free limit. Try again later."),
        });
    }
    if status == StatusCode::FORBIDDEN {
        let bytes = read_bounded(response, 16 * 1024).await?;
        let wire = serde_json::from_slice::<WireReply>(&bytes).ok();
        let code = wire.and_then(|reply| reply.error).map(|error| error.code);
        return Err(generation_error(status, code.as_deref()).to_owned());
    }
    if matches!(path, VIDEO_TUTOR_PATH | VIDEO_EVIDENCE_PATH)
        && status == StatusCode::UNPROCESSABLE_ENTITY
    {
        let bytes = read_bounded(response, 16 * 1024).await?;
        let error = serde_json::from_slice::<WireReply>(&bytes)
            .ok()
            .and_then(|reply| reply.error);
        return Err(if error.as_ref().is_some_and(|error| error.code == "VIDEO_UNAVAILABLE") {
            "Gemini could not access this video window. Check that the video is public, or try another window."
        } else {
            "The tutor could not verify the video evidence. Try a more specific question."
        }.to_owned());
    }
    if matches!(
        status,
        StatusCode::NOT_FOUND | StatusCode::SERVICE_UNAVAILABLE
    ) {
        return Err("The tutor is unavailable in this cloud project.".to_owned());
    }
    if !status.is_success() {
        return Err(if analysis {
            "The cloud could not verify evidence for this video window."
        } else {
            "The tutor could not answer this question. Try again later."
        }
        .to_owned());
    }
    read_bounded(response, 16 * 1024).await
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
        GenerationOptions {
            consent: consent.unwrap_or(false),
            course_session_revision: None,
        },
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

#[tauri::command]
pub async fn course_generation_status(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    course_id: String,
) -> Result<CourseGenerationView, String> {
    let (revision, session) = cloud.current()?;
    let session = session.ok_or_else(|| SIGN_IN_AGAIN.to_owned())?;
    let progress = course_progress(library.inner(), &course_id, &session).await?;
    cloud.confirm_session(revision)?;
    Ok(CourseGenerationView {
        session_revision: revision,
        progress,
        advanced: false,
        error: None,
    })
}

#[tauri::command]
pub async fn course_generation_step(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    course_id: String,
    session_revision: u64,
    consent: bool,
) -> Result<CourseGenerationView, String> {
    if !consent {
        return Err(
            "Confirm consent before sharing the course captions for generation.".to_owned(),
        );
    }
    run_course_step(&cloud, library.inner(), course_id, session_revision).await
}

async fn course_progress(
    library: &Library,
    course_id: &str,
    session: &Session,
) -> Result<CourseGenerationProgress, String> {
    let library = library.clone();
    let course_id = course_id.to_owned();
    let project = session.project_origin.clone();
    let user = session.user_id.clone();
    on_database(move || library.course_generation_progress(&course_id, &project, &user)).await
}

async fn run_course_step(
    cloud: &CloudState,
    library: &Library,
    course_id: String,
    session_revision: u64,
) -> Result<CourseGenerationView, String> {
    cloud
        .course_step_running
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .map_err(|_| "A course generation step is already running.".to_owned())?;
    let _guard = CourseStepGuard(&cloud.course_step_running);
    let (revision, session) = cloud.current()?;
    let session = session
        .filter(|_| revision == session_revision)
        .ok_or_else(|| SIGN_IN_AGAIN.to_owned())?;
    let progress = course_progress(library, &course_id, &session).await?;
    cloud.confirm_session(revision)?;
    let mut view = CourseGenerationView {
        session_revision: revision,
        progress,
        advanced: false,
        error: None,
    };
    let Some(next) = view.progress.next.as_ref().filter(|next| !next.waiting) else {
        return Ok(view);
    };
    let lesson_id = next.lesson_id.clone();
    if chapter_chunks::progress(library, &course_id, &lesson_id, &session)
        .await?
        .is_some()
    {
        let progress = chapter_chunks::step(
            cloud, library, &course_id, &lesson_id, revision, &session, false,
        )
        .await?;
        view.advanced = matches!(progress.status, "running" | "ready");
        if matches!(progress.status, "paused" | "blocked") {
            view.error = progress.message;
        }
        view.progress = course_progress(library, &course_id, &session).await?;
        cloud.confirm_session(revision)?;
        return Ok(view);
    }
    let step = |action| {
        generation(
            cloud,
            library.clone(),
            course_id.clone(),
            lesson_id.clone(),
            action,
            GenerationOptions {
                consent: true,
                course_session_revision: Some(revision),
            },
        )
    };
    let needs_create =
        !next.has_job || matches!(next.status.as_deref(), Some("failed" | "cancelled"));
    let reply = if needs_create {
        let created = step(GenerationAction::Create).await?;
        if created.error.is_none()
            && created
                .job
                .as_ref()
                .is_some_and(|job| job.status == JobStatus::Queued && job.retry_at.is_none())
        {
            step(GenerationAction::Step).await?
        } else {
            created
        }
    } else {
        step(GenerationAction::Step).await?
    };
    view.error = reply.error;
    view.progress = course_progress(library, &course_id, &session).await?;
    cloud.confirm_session(revision)?;
    Ok(view)
}

async fn generation(
    cloud: &CloudState,
    library: Library,
    course_id: String,
    lesson_id: String,
    action: GenerationAction,
    options: GenerationOptions,
) -> Result<GenerationReply, String> {
    if matches!(action, GenerationAction::Create) && !options.consent {
        return Err("Confirm consent before sending lesson evidence to cloud AI.".to_owned());
    }
    let (revision, session) = cloud.current()?;
    let Some(session) = session.filter(|_| {
        options
            .course_session_revision
            .is_none_or(|expected| expected == revision)
    }) else {
        return Err(SIGN_IN_AGAIN.to_owned());
    };

    let is_create = matches!(action, GenerationAction::Create);
    let course_consent = options.course_session_revision.is_some();
    let mut source = if is_create {
        let database = library.clone();
        let local_course = course_id.clone();
        let local_lesson = lesson_id.clone();
        Some(
            on_database(move || {
                if course_consent {
                    database.contextual_generation_input(&local_course, &local_lesson)
                } else {
                    database.preferred_generation_input(&local_course, &local_lesson)
                }
            })
            .await?,
        )
    } else {
        None
    };
    let capabilities = if source.is_some() {
        cloud.generation_capabilities(revision, &session).await?
    } else {
        GenerationCapabilities::default()
    };
    if !capabilities.chapter_context_v1 {
        if let Some(input) = source.as_mut().and_then(Value::as_object_mut) {
            input.remove("context");
        }
    }
    let include_context = source
        .as_ref()
        .is_some_and(|input| input.get("context").is_some());
    let video_evidence = source
        .as_ref()
        .is_some_and(|input| input["evidenceOrigin"] == "video");
    let include_quiz = capabilities.chapter_quiz_v1
        && source
            .as_ref()
            .is_some_and(|input| input.to_string().len() + QUIZ_FLAG_BYTES <= MAX_EVIDENCE_BYTES);
    let database = library.clone();
    let local_course = course_id.clone();
    let local_lesson = lesson_id.clone();
    let local_session = Arc::clone(&session);
    let checkpoint = on_database(move || {
        let project = &local_session.project_origin;
        let user = &local_session.user_id;
        if is_create {
            let checkpoint = if video_evidence {
                database.prepare_generation_checkpoint_for_input(
                    &local_course,
                    &local_lesson,
                    project,
                    user,
                    (false, include_quiz, true),
                )
            } else if include_quiz {
                database.prepare_generation_checkpoint_with_features(
                    &local_course,
                    &local_lesson,
                    project,
                    user,
                    include_context,
                    true,
                )
            } else if include_context {
                database.prepare_generation_checkpoint_with_context(
                    &local_course,
                    &local_lesson,
                    project,
                    user,
                    true,
                )
            } else {
                database.prepare_generation_checkpoint(&local_course, &local_lesson, project, user)
            }?;
            return Ok(Some(checkpoint));
        }
        database.load_generation_checkpoint(&local_course, &local_lesson, project, user)
    })
    .await?;

    let Some(checkpoint) = checkpoint else {
        return missing_checkpoint(action);
    };
    if is_create && checkpoint.job_id.is_none() && checkpoint.video_evidence {
        if !capabilities.video_evidence_v1 {
            return Err("Video study previews are unavailable for this account.".to_owned());
        }
        if !video_evidence {
            let database = library.clone();
            let course = course_id.clone();
            let lesson = lesson_id.clone();
            source =
                Some(on_database(move || database.video_generation_input(&course, &lesson)).await?);
        }
    }
    if let Some(input) = source.as_mut().and_then(Value::as_object_mut) {
        if !checkpoint.include_context {
            input.remove("context");
        } else if checkpoint.job_id.is_none() && !course_consent {
            return Err(
                "Use Generate course drafts to resume this chapter with its saved context."
                    .to_owned(),
            );
        } else if checkpoint.job_id.is_none() && !include_context {
            return Err(
                "This saved chapter requires the cloud project's chapter context support."
                    .to_owned(),
            );
        }
        if checkpoint.job_id.is_none() && checkpoint.include_quiz {
            if !capabilities.chapter_quiz_v1 {
                return Err(
                    "This saved chapter requires the cloud project's quiz support.".to_owned(),
                );
            }
            input.insert("includeQuiz".to_owned(), Value::Bool(true));
        }
    }
    if source
        .as_ref()
        .is_some_and(|input| input.to_string().len() > MAX_EVIDENCE_BYTES)
    {
        return Err("The saved captions and quiz request exceed the cloud input limit.".to_owned());
    }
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
        (403, Some("AI_APPROVAL_REQUIRED")) => {
            "Ask the CourseDetective maintainer to approve your confirmed email for cloud AI."
        }
        (403, Some("EXPIRED")) => {
            "The cloud account expired. Your local learning material is still available."
        }
        (403, _) => "The cloud refused access. Check the project and account.",
        (404, Some("NOT_FOUND")) => {
            "This cloud job is unavailable. A saved local draft remains available."
        }
        (404, _) => "The cloud generation service is unavailable in this project.",
        (409, _) => "CONFLICT",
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
        io::{BufRead, BufReader, Read, Seek, Write},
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

    #[test]
    fn course_step_creates_one_job_then_preserves_its_quota_pause_on_reopen() {
        tauri::async_runtime::block_on(async {
            assert_course_pause(true, true, false).await;
            assert_course_pause(true, false, false).await;
            assert_course_pause(false, false, false).await;
            assert_course_pause(true, true, true).await;
        });
    }

    async fn assert_course_pause(
        supports_context: bool,
        supports_quiz: bool,
        pending_legacy: bool,
    ) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("library.sqlite3");
        let library = Library::initialize(path.clone()).unwrap();
        let mut captions = tempfile::tempfile().unwrap();
        write!(
            captions,
            "WEBVTT\n\n00:00.000 --> 00:10.000\nOne\n\n00:10.000 --> 00:20.000\nTwo\n"
        )
        .unwrap();
        captions.rewind().unwrap();
        let course = library
            .create_course(
                serde_json::from_value(json!({
                    "title": "Course", "creator": "Creator",
                    "youtubeUrl": "https://www.youtube.com/watch?v=M7lc1UVf-VE",
                    "chapters": [
                        { "title": "One", "startSeconds": 0, "endSeconds": 10 },
                        { "title": "Two", "startSeconds": 10, "endSeconds": 20 }
                    ]
                }))
                .unwrap(),
                Some(crate::library::CaptionFile {
                    file: captions,
                    format: crate::transcript::Format::Vtt,
                }),
            )
            .unwrap();
        let course_id = course.summary.id;
        let mut legacy_key = None;
        if pending_legacy {
            legacy_key = Some(
                library
                    .prepare_generation_checkpoint(
                        &course_id,
                        &course.lessons[0].id,
                        PROJECT,
                        JOB_ID,
                    )
                    .unwrap()
                    .idempotency_key,
            );
        }
        let job = |status, attempts, retry_at| {
            json!({
                "id": JOB_ID, "status": status, "attempts": attempts, "retryAt": retry_at, "result": null,
            })
        };
        let responses = [
            if supports_quiz {
                (
                    "200 OK",
                    json!({ "chapterContextV1": supports_context, "chapterQuizV1": true }),
                )
            } else if supports_context {
                ("200 OK", json!({ "chapterContextV1": true }))
            } else {
                ("404 Not Found", json!({ "error": { "code": "NOT_FOUND" } }))
            },
            ("200 OK", json!({ "job": job("queued", 0, None) })),
            (
                "429 Too Many Requests",
                json!({
                    "job": job("paused_quota", 1, Some("9999-01-01T00:00:00.000Z")),
                    "error": { "code": "QUOTA_EXHAUSTED" },
                }),
            ),
        ];
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut cloud = CloudState::new().unwrap();
        cloud.client = transport_builder().build().unwrap();
        cloud.lock_session().unwrap().active = Some(Arc::new(Session {
            project: Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap(),
            project_origin: PROJECT.to_owned(),
            user_id: JOB_ID.to_owned(),
            email: "learner@example.test".to_owned(),
            publishable_key: publishable_key("sb_publishable_test").unwrap(),
            authorization: HeaderValue::from_static("Bearer auth.test.token"),
            expires_at: Instant::now() + Duration::from_secs(30),
        }));
        let server = thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, body) in responses {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                let mut content_length = 0;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                        break;
                    }
                    if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        content_length = value.trim().parse().unwrap();
                    }
                }
                let mut payload = vec![0; content_length];
                reader.read_exact(&mut payload).unwrap();
                requests.push((request, payload));
                let json = body.to_string();
                write!(
                    socket,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                    json.len()
                )
                .unwrap();
            }
            requests
        });
        let outcome = run_course_step(&cloud, &library, course_id.clone(), 0)
            .await
            .unwrap();
        assert!(outcome.error.is_some());
        assert_eq!(outcome.progress.ready, 0);
        assert!(outcome.progress.next.as_ref().unwrap().waiting);
        let requests = server.join().unwrap();
        assert!(requests[0]
            .0
            .starts_with(&format!("GET {CAPABILITIES_PATH} ")));
        assert!(requests[0].1.is_empty());
        assert!(requests[1].0.starts_with(&format!("POST {JOBS_PATH} ")));
        let create: Value = serde_json::from_slice(&requests[1].1).unwrap();
        assert_eq!(create["input"]["source"]["endMs"], 10_000);
        if supports_context && !pending_legacy {
            assert_eq!(create["input"]["cues"][0]["text"], "One");
            assert_eq!(create["input"]["context"]["after"][0]["text"], "Two");
        } else {
            assert!(create["input"].get("context").is_none());
        }
        if let Some(key) = legacy_key {
            assert_eq!(create["idempotencyKey"], key);
        }
        assert!(requests[2]
            .0
            .starts_with(&format!("POST {JOBS_PATH}/{JOB_ID}/step ")));
        drop(library);

        let reopened = Library::initialize(path).unwrap();
        let checkpoint = reopened
            .load_generation_checkpoint(&course_id, &course.lessons[0].id, PROJECT, JOB_ID)
            .unwrap()
            .unwrap();
        assert_eq!(create["idempotencyKey"], checkpoint.idempotency_key);
        assert_eq!(checkpoint.job_id.as_deref(), Some(JOB_ID));
        assert_eq!(
            checkpoint.include_context,
            supports_context && !pending_legacy
        );
        assert_eq!(checkpoint.include_quiz, supports_quiz && !pending_legacy);
        assert_eq!(
            create["input"].get("includeQuiz").and_then(Value::as_bool),
            (supports_quiz && !pending_legacy).then_some(true)
        );
        let still_paused = run_course_step(&cloud, &reopened, course_id.clone(), 0)
            .await
            .unwrap();
        assert!(still_paused.error.is_none());
        assert_eq!(still_paused.progress, outcome.progress);
        if supports_context && !pending_legacy {
            let second = &course.lessons[1].id;
            reopened
                .prepare_generation_checkpoint_with_context(
                    &course_id, second, PROJECT, JOB_ID, true,
                )
                .unwrap();
            let blocked = generation(
                &cloud,
                reopened.clone(),
                course_id.clone(),
                second.to_owned(),
                GenerationAction::Create,
                GenerationOptions {
                    consent: true,
                    course_session_revision: None,
                },
            )
            .await;
            assert_eq!(
                blocked.err().as_deref(),
                Some("Use Generate course drafts to resume this chapter with its saved context."),
            );
        }
        assert_eq!(
            run_course_step(&cloud, &reopened, course_id, 1)
                .await
                .err()
                .as_deref(),
            Some(SIGN_IN_AGAIN),
        );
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
