use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::State;

use crate::library::{sync::SyncState, Library};

use super::{
    endpoint, on_database, read_bounded, CloudState, CourseStepGuard, Session, AUTHORIZATION,
    INVALID_RESPONSE, SIGN_IN_AGAIN,
};

const ACCOUNT: &str = "/functions/v1/account/activity";
const ENABLE: &str = "/functions/v1/sync/enable";
const PUSH: &str = "/functions/v1/sync/push";
const PULL: &str = "/functions/v1/sync/pull";
const RPC_PAGE_BYTES: usize = 288 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const OPT_IN: &str = "Enable sync for this account and device first.";
const SYNC_CHANGED: &str = "The cloud sync state changed. Re-enable sync for this account.";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    state: SyncState,
    more_to_download: bool,
}

#[tauri::command]
pub async fn cloud_sync_status(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
) -> Result<Option<SyncState>, String> {
    let (revision, active) = cloud.current()?;
    let Some(session) = active else {
        return Ok(None);
    };
    let state = local_state(library.inner(), &session).await?;
    cloud.confirm_session(revision)?;
    Ok(state)
}

#[tauri::command]
pub async fn cloud_sync_disable(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
) -> Result<(), String> {
    let _guard = acquire_sync(&cloud)?;
    let (revision, active) = cloud.current()?;
    let session = active.ok_or(SIGN_IN_AGAIN)?;
    let library = library.inner().clone();
    cloud.confirm_session(revision)?;
    on_database(move || library.sync_disable(&session.project_origin, &session.user_id)).await
}

#[tauri::command]
pub async fn cloud_sync_run(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    enable: bool,
    consent: bool,
) -> Result<SyncReport, String> {
    if enable && !consent {
        return Err("Confirm that this account can receive your local notes and progress.".into());
    }
    let _guard = acquire_sync(&cloud)?;
    let (revision, active) = cloud.current()?;
    let session = active.ok_or(SIGN_IN_AGAIN)?;
    let library = library.inner();
    let client = SyncClient {
        cloud: &cloud,
        revision,
        session,
    };
    if enable {
        client.enable(library).await?;
    }
    let state = local_state(library, &client.session).await?.ok_or(OPT_IN)?;
    let epoch = state.epoch;
    // Keep each foreground run bounded. Unsent work stays queued for the next run.
    for _ in 0..12 {
        client.confirm()?;
        let (db, session) = (library.clone(), client.session.clone());
        let mutations =
            on_database(move || db.sync_batch(&session.project_origin, &session.user_id, epoch))
                .await?;
        if mutations.is_empty() {
            break;
        }
        let reply = match client
            .request(
                Method::POST,
                PUSH,
                &[],
                Some(&json!({ "epoch": epoch, "mutations": mutations })),
            )
            .await
        {
            Ok(reply) => reply,
            Err(issue) if issue == SYNC_CHANGED => {
                let before = local_state(library, &client.session).await?.ok_or(OPT_IN)?;
                let more_to_download = client.download(library, epoch, before.cursor).await?;
                let state = local_state(library, &client.session).await?.ok_or(OPT_IN)?;
                if state.superseded_resets > before.superseded_resets || more_to_download {
                    return Ok(SyncReport {
                        state,
                        more_to_download,
                    });
                }
                return Err(issue);
            }
            Err(issue) => return Err(issue),
        };
        let (db, session) = (library.clone(), client.session.clone());
        on_database(move || db.sync_ack(&session.project_origin, &session.user_id, epoch, &reply))
            .await?;
    }

    let more_to_download = client.download(library, epoch, state.cursor).await?;
    let state = local_state(library, &client.session).await?.ok_or(OPT_IN)?;
    client.confirm()?;
    Ok(SyncReport {
        state,
        more_to_download,
    })
}

async fn local_state(
    library: &Library,
    session: &Arc<Session>,
) -> Result<Option<SyncState>, String> {
    let (db, session) = (library.clone(), session.clone());
    on_database(move || db.sync_state(&session.project_origin, &session.user_id)).await
}

fn acquire_sync(cloud: &CloudState) -> Result<CourseStepGuard<'_>, String> {
    if cloud.sync_running.swap(true, Ordering::AcqRel) {
        return Err("Sync is already running on this device.".into());
    }
    Ok(CourseStepGuard(&cloud.sync_running))
}

struct SyncClient<'a> {
    cloud: &'a CloudState,
    revision: u64,
    session: Arc<Session>,
}

impl SyncClient<'_> {
    fn confirm(&self) -> Result<(), String> {
        self.cloud.confirm_session(self.revision)
    }

    async fn enable(&self, library: &Library) -> Result<(), String> {
        let mut account = self.request(Method::GET, ACCOUNT, &[], None).await?;
        if account["status"] == "active" && account["epoch"].is_null() {
            // Enroll a new profile only in response to the learner's explicit opt-in.
            account = self.request(Method::POST, ACCOUNT, &[], None).await?;
        }
        if !matches!(account["status"].as_str(), Some("active" | "expiring")) {
            return Err("This cloud account has expired. Sign in to a new account to restore from local data.".into());
        }
        let epoch = account["epoch"]
            .as_i64()
            .filter(|value| *value > 0)
            .ok_or(INVALID_RESPONSE)?;
        let result = self
            .request(Method::POST, ENABLE, &[], Some(&json!({ "epoch": epoch })))
            .await?;
        if result["enabled"].as_bool() != Some(true) || result["epoch"].as_i64() != Some(epoch) {
            return Err(INVALID_RESPONSE.into());
        }
        let (db, session) = (library.clone(), self.session.clone());
        on_database(move || db.sync_enable(&session.project_origin, &session.user_id, epoch)).await
    }

    async fn download(
        &self,
        library: &Library,
        epoch: i64,
        mut cursor: i64,
    ) -> Result<bool, String> {
        for _ in 0..6 {
            let reply = self
                .request(
                    Method::GET,
                    PULL,
                    &[
                        ("epoch", epoch.to_string()),
                        ("cursor", cursor.to_string()),
                        ("limit", "25".into()),
                    ],
                    None,
                )
                .await?;
            let next = reply["nextCursor"].as_i64().ok_or(INVALID_RESPONSE)?;
            let more = reply["hasMore"].as_bool().ok_or(INVALID_RESPONSE)?;
            if next < cursor || (next == cursor && more) {
                return Err(INVALID_RESPONSE.into());
            }
            let (db, session) = (library.clone(), self.session.clone());
            on_database(move || {
                db.sync_pull(
                    &session.project_origin,
                    &session.user_id,
                    epoch,
                    cursor,
                    &reply,
                )
            })
            .await?;
            cursor = next;
            if !more {
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<Value, String> {
        self.confirm()?;
        let mut url = endpoint(&self.session.project, path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let mut request = self
            .cloud
            .client
            .request(method, url)
            .header("apikey", self.session.publishable_key.clone())
            .header(AUTHORIZATION, self.session.authorization.clone())
            .header("accept", "application/json")
            .timeout(REQUEST_TIMEOUT);
        if let Some(body) = body {
            let bytes = serde_json::to_vec(body).map_err(|_| INVALID_RESPONSE)?;
            if bytes.len() > 128 * 1024 {
                return Err("This change is too large to sync. Your local copy is saved.".into());
            }
            request = request
                .header("content-type", "application/json")
                .body(bytes);
        }
        let response = request
            .send()
            .await
            .map_err(|_| "Could not reach cloud sync. Your local changes are saved.")?;
        let message = match response.status() {
            StatusCode::OK => None,
            StatusCode::UNAUTHORIZED => Some(SIGN_IN_AGAIN),
            StatusCode::FORBIDDEN => Some("Cloud sync is unavailable for this account. Sign in to a new account to restore from local data."),
            StatusCode::NOT_FOUND | StatusCode::SERVICE_UNAVAILABLE => Some("Sync is unavailable on this cloud project."),
            StatusCode::INSUFFICIENT_STORAGE => Some("Cloud storage is full. Your unsent changes are still saved on this device."),
            StatusCode::CONFLICT => Some(SYNC_CHANGED),
            _ => Some("Cloud sync could not finish this request. Your local changes are saved."),
        };
        if let Some(message) = message {
            return Err(message.into());
        }
        let response = read_bounded(response, RPC_PAGE_BYTES).await?;
        self.confirm()?;
        serde_json::from_slice(&response).map_err(|_| INVALID_RESPONSE.into())
    }
}
