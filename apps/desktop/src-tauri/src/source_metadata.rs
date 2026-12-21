use std::{sync::OnceLock, time::Duration};

use reqwest::{header::ACCEPT, redirect::Policy, Client, StatusCode};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{library::youtube_video_id, transcript::MAX_TIMESTAMP_MS};

const PROJECT_REF: Option<&str> = match option_env!("COUSREDETECTIVE_SUPABASE_PROJECT_REF") {
    Some(reference) => Some(reference),
    None => option_env!("COUSREDETECTIVE_METADATA_PROJECT_REF"),
};
const MAX_RESPONSE_BYTES: usize = 4 * 1024;
const MAX_LABEL_CHARS: usize = 240;
static CLIENT: OnceLock<Option<Client>> = OnceLock::new();

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceMetadata {
    duration_seconds: f64,
    title: String,
    creator: String,
}

#[tauri::command]
pub async fn lookup_source_metadata(youtube_url: String) -> Result<Option<SourceMetadata>, String> {
    let video_id = youtube_video_id(&youtube_url).map_err(|issue| issue.to_string())?;
    let Some(endpoint) = PROJECT_REF.and_then(|project| metadata_url(project, &video_id)) else {
        return Ok(None);
    };
    Ok(fetch_metadata(endpoint).await.map(|(metadata, _)| metadata))
}

pub(crate) async fn allows_embedded_playback(video_id: &str) -> bool {
    let Some(endpoint) = PROJECT_REF.and_then(|project| metadata_url(project, video_id)) else {
        return false;
    };
    fetch_metadata(endpoint)
        .await
        .is_some_and(|(_, embed_allowed)| embed_allowed)
}

fn metadata_url(project_ref: &str, video_id: &str) -> Option<Url> {
    if project_ref.len() != 20
        || !project_ref
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        return None;
    }
    let mut url = Url::parse(&format!(
        "https://{project_ref}.supabase.co/functions/v1/source-metadata"
    ))
    .ok()?;
    url.query_pairs_mut().append_pair("v", video_id);
    Some(url)
}

async fn fetch_metadata(endpoint: Url) -> Option<(SourceMetadata, bool)> {
    let client = CLIENT
        .get_or_init(|| {
            Client::builder()
                .https_only(true)
                .no_proxy()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(2))
                .timeout(Duration::from_secs(5))
                .build()
                .ok()
        })
        .as_ref()?;
    let mut response = client
        .get(endpoint)
        .header(ACCEPT, "application/json")
        .send()
        .await
        .ok()?;
    if response.status() != StatusCode::OK
        || response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return None;
    }
    let embed_allowed = response
        .headers()
        .get("x-coursedetective-embed-allowed")
        .is_some_and(|value| value == "true");
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some((parse_metadata(&body)?, embed_allowed))
}

fn parse_metadata(body: &[u8]) -> Option<SourceMetadata> {
    let mut metadata: SourceMetadata = serde_json::from_slice(body).ok()?;
    let duration_ms = (metadata.duration_seconds * 1_000.0).round();
    if !(1.0..=MAX_TIMESTAMP_MS as f64).contains(&duration_ms) {
        return None;
    }
    metadata.title = valid_label(metadata.title)?;
    metadata.creator = valid_label(metadata.creator)?;
    Some(metadata)
}

fn valid_label(label: String) -> Option<String> {
    let label = label.trim();
    if label.is_empty()
        || label.chars().count() > MAX_LABEL_CHARS
        || label.chars().any(char::is_control)
    {
        return None;
    }
    Some(label.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_lookups_to_the_configured_https_project_and_canonical_video_id() {
        let project = "abcdefghijklmnopqrst";
        let input = "https://youtu.be/M7lc1UVf-VE?si=opaque&t=50";
        let id = youtube_video_id(input).unwrap();
        assert_eq!(
            metadata_url(project, &id).unwrap().as_str(),
            "https://abcdefghijklmnopqrst.supabase.co/functions/v1/source-metadata?v=M7lc1UVf-VE"
        );
        assert!(youtube_video_id("https://example.test/watch?v=M7lc1UVf-VE").is_err());
        for malformed in [
            "",
            "ABCDEFGHIJKLMNOPQRST",
            "example.org:443/path",
            "abcdefghijklmnopqrs.",
        ] {
            assert!(metadata_url(malformed, &id).is_none());
        }
    }

    #[test]
    fn validates_metadata_before_suggesting_chapters() {
        let body = br#"{"durationSeconds":10800,"title":"  Three hours ","creator":"Example"}"#;
        assert_eq!(
            parse_metadata(body),
            Some(SourceMetadata {
                duration_seconds: 10_800.0,
                title: "Three hours".to_owned(),
                creator: "Example".to_owned()
            })
        );

        for invalid in [
            r#"{"durationSeconds":0,"title":"Title","creator":"Example"}"#,
            r#"{"durationSeconds":-20,"title":"Title","creator":"Example"}"#,
            r#"{"durationSeconds":9007199254741,"title":"Title","creator":"Example"}"#,
            r#"{"durationSeconds":"10800","title":"Title","creator":"Example"}"#,
            r#"{"durationSeconds":10800,"title":" ","creator":"Example"}"#,
            r#"{"durationSeconds":10800,"title":"Title","creator":"Invalid\u0000"}"#,
            r#"{"durationSeconds":10800,"title":"Title","creator":"Example","extra":true}"#,
        ] {
            assert!(parse_metadata(invalid.as_bytes()).is_none(), "{invalid}");
        }
    }
}
