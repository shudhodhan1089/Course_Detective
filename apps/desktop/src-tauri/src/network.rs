use std::{sync::OnceLock, time::Duration};

static YOUTUBE_CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();

#[tauri::command]
pub async fn youtube_reachable() -> bool {
    let client = YOUTUBE_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok()
    });
    let Some(client) = client else {
        return false;
    };
    client
        .head("https://www.youtube.com/robots.txt")
        .send()
        .await
        .is_ok()
}
