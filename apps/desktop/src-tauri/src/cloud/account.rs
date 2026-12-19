use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tauri::State;

use super::{
    endpoint, read_bounded, send_json, CloudState, AUTHORIZATION, INVALID_RESPONSE, SIGN_IN_AGAIN,
};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountActivity {
    status: AccountStatus,
    expires_at: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum AccountStatus {
    Active,
    Expiring,
    Expired,
    DeletionPending,
}

#[tauri::command]
pub async fn cloud_account_activity(
    cloud: State<'_, CloudState>,
    touch: bool,
) -> Result<Option<AccountActivity>, String> {
    let (revision, session) = cloud.current()?;
    let session = session.ok_or(SIGN_IN_AGAIN)?;
    let url = endpoint(&session.project, "/functions/v1/account/activity");
    let request = if touch {
        cloud.client.post(url)
    } else {
        cloud.client.get(url)
    };
    let response = send_json(
        request
            .header("apikey", session.publishable_key.clone())
            .header(AUTHORIZATION, session.authorization.clone()),
        None,
    )
    .await?;
    cloud.confirm_session(revision)?;
    match response.status() {
        StatusCode::NOT_FOUND if !touch => Ok(None),
        StatusCode::FORBIDDEN => Ok(Some(AccountActivity {
            status: AccountStatus::Expired,
            expires_at: None,
        })),
        StatusCode::UNAUTHORIZED => Err(SIGN_IN_AGAIN.to_owned()),
        StatusCode::OK => {
            let bytes = read_bounded(response, 2048).await?;
            cloud.confirm_session(revision)?;
            serde_json::from_slice(&bytes).map_err(|_| INVALID_RESPONSE.to_owned())
        }
        _ => Err("Could not check the cloud account. Try again later.".to_owned()),
    }
}

#[tauri::command]
pub async fn cloud_delete_account(
    cloud: State<'_, CloudState>,
    confirmed: bool,
) -> Result<(), String> {
    if !confirmed {
        return Err("Confirm the cloud account deletion first.".to_owned());
    }
    let (revision, session) = cloud.current()?;
    let session = session.ok_or(SIGN_IN_AGAIN)?;
    let response = send_json(
        cloud
            .client
            .delete(endpoint(&session.project, "/functions/v1/account"))
            .header("apikey", session.publishable_key.clone())
            .header(AUTHORIZATION, session.authorization.clone()),
        None,
    )
    .await?;
    if response.status() == StatusCode::UNAUTHORIZED {
        return Err(SIGN_IN_AGAIN.to_owned());
    }
    if response.status() != StatusCode::ACCEPTED {
        return Err("Could not request cloud deletion. Try again later.".to_owned());
    }
    let bytes = read_bounded(response, 2048).await?;
    let result: AccountActivity =
        serde_json::from_slice(&bytes).map_err(|_| INVALID_RESPONSE.to_owned())?;
    if !matches!(result.status, AccountStatus::DeletionPending) {
        return Err(INVALID_RESPONSE.to_owned());
    }
    let mut session = cloud.lock_session()?;
    if session.revision == revision {
        session.clear();
    }
    Ok(())
}
