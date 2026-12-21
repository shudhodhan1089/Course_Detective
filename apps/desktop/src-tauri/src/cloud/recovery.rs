use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde_json::to_value;
use tauri::State;

use crate::library::Library;

use super::{
    canonical_uuid, checked_job, decode_generation_reply, endpoint, on_database, read_bounded,
    send_json, CloudState, GenerationJob, JobStatus, Session, WireReply, AUTHORIZATION,
    INVALID_RESPONSE, JOBS_PATH, MAX_RESPONSE_BYTES, SIGN_IN_AGAIN,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveDraftView {
    id: String,
    status: JobStatus,
    retry_at: Option<String>,
    location: Option<crate::library::DraftLocation>,
}

#[tauri::command]
pub async fn cloud_active_draft(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
) -> Result<Option<ActiveDraftView>, String> {
    let (revision, active) = cloud.current()?;
    let session = active.ok_or(SIGN_IN_AGAIN)?;
    let Some(job) = read_active(&cloud, revision, &session).await? else {
        return Ok(None);
    };
    let db = library.inner().clone();
    let lookup_id = job.id.clone();
    let location = on_database(move || {
        db.draft_location(&lookup_id, &session.project_origin, &session.user_id)
    })
    .await?;
    cloud.confirm_session(revision)?;
    Ok(Some(ActiveDraftView {
        id: job.id,
        status: job.status,
        retry_at: job.retry_at,
        location,
    }))
}

#[tauri::command]
pub async fn cloud_cancel_active_draft(
    cloud: State<'_, CloudState>,
    library: State<'_, Library>,
    job_id: String,
    confirmed: bool,
) -> Result<(), String> {
    if !confirmed {
        return Err("Confirm which draft to cancel first.".into());
    }
    let job_id = canonical_uuid(&job_id).ok_or(INVALID_RESPONSE)?;
    let (revision, active) = cloud.current()?;
    let session = active.ok_or(SIGN_IN_AGAIN)?;
    let job = read_active(&cloud, revision, &session).await?;
    if job.as_ref().map(|job| job.id.as_str()) != Some(job_id.as_str()) {
        return Err("The active draft changed. Find it again before cancelling.".into());
    }
    cloud.confirm_session(revision)?;
    let response = send_json(
        cloud
            .client
            .request(
                Method::POST,
                endpoint(&session.project, &format!("{JOBS_PATH}/{job_id}/cancel")),
            )
            .header("apikey", session.publishable_key.clone())
            .header(AUTHORIZATION, session.authorization.clone()),
        None,
    )
    .await?;
    let status = response.status();
    let bytes = read_bounded(response, MAX_RESPONSE_BYTES).await?;
    cloud.confirm_session(revision)?;
    let reply = decode_generation_reply(status, &bytes, Some(&job_id))?;
    if reply.error.is_some() {
        return Err(
            "The cloud could not cancel this draft. Refresh its status and try again.".into(),
        );
    }
    let Some(job) = reply.job else {
        return Err(INVALID_RESPONSE.into());
    };
    if !matches!(
        job.status,
        JobStatus::Cancelled | JobStatus::Ready | JobStatus::Failed
    ) {
        return Err(INVALID_RESPONSE.into());
    }
    let db = library.inner().clone();
    let snapshot = to_value(&job).map_err(|_| INVALID_RESPONSE)?;
    on_database(move || {
        if db.save_chunk_recovery(
            &session.project_origin,
            &session.user_id,
            &job_id,
            &snapshot,
        )? {
            return Ok(());
        }
        if let Some(location) =
            db.draft_location(&job_id, &session.project_origin, &session.user_id)?
        {
            db.save_generation_checkpoint(
                &location.course_id,
                &location.lesson_id,
                &session.project_origin,
                &session.user_id,
                &location.idempotency_key,
                &snapshot,
            )?;
        }
        Ok(())
    })
    .await?;
    cloud.confirm_session(revision)
}

async fn read_active(
    cloud: &CloudState,
    revision: u64,
    session: &Session,
) -> Result<Option<GenerationJob>, String> {
    cloud.confirm_session(revision)?;
    let response = send_json(
        cloud
            .client
            .get(endpoint(&session.project, &format!("{JOBS_PATH}/active")))
            .header("apikey", session.publishable_key.clone())
            .header(AUTHORIZATION, session.authorization.clone()),
        None,
    )
    .await?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::NOT_FOUND => return Err("This cloud service needs the active-draft recovery update. Open the earlier course to resume or cancel its draft.".into()),
        StatusCode::UNAUTHORIZED => return Err(SIGN_IN_AGAIN.into()),
        StatusCode::FORBIDDEN => return Err("Cloud access is unavailable for this account.".into()),
        _ => return Err("Could not check the active draft. Try again later.".into()),
    }
    let response = read_bounded(response, 4 * 1024).await?;
    cloud.confirm_session(revision)?;
    decode_active(&response)
}

fn decode_active(response: &[u8]) -> Result<Option<GenerationJob>, String> {
    let body: serde_json::Value = serde_json::from_slice(response).map_err(|_| INVALID_RESPONSE)?;
    if body.get("job").is_none() {
        return Err(INVALID_RESPONSE.into());
    }
    let wire: WireReply = serde_json::from_value(body).map_err(|_| INVALID_RESPONSE)?;
    if wire.error.is_some() {
        return Err(INVALID_RESPONSE.into());
    }
    wire.job
        .map(|job| checked_job(job, None))
        .transpose()
        .and_then(|job| {
            if job.as_ref().is_some_and(|job| {
                !matches!(
                    job.status,
                    JobStatus::Queued | JobStatus::Generating | JobStatus::PausedQuota
                ) || job.result.is_some()
            }) {
                return Err(INVALID_RESPONSE.into());
            }
            Ok(job)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_lookup_accepts_only_an_active_job_or_explicit_null() {
        assert!(decode_active(br#"{"job":null}"#).unwrap().is_none());
        assert!(decode_active(br#"{}"#).is_err());
        let job = br#"{"job":{"id":"99a091ac-e8ac-43b3-955f-245395dede37","status":"queued","result":null,"retryAt":null,"attempts":0}}"#;
        assert!(decode_active(job).unwrap().is_some());
        for status in ["ready", "failed", "cancelled"] {
            let invalid = String::from_utf8(job.to_vec())
                .unwrap()
                .replace("queued", status);
            assert!(decode_active(invalid.as_bytes()).is_err());
        }
    }
}
