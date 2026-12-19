use reqwest::{header::HeaderValue, Response, StatusCode};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use url::Url;

use super::{
    canonical_uuid, endpoint, project_url, publishable_key, read_bounded, session_from_auth,
    valid_email, AuthReply, CloudState, SessionView, INVALID_RESPONSE, MAX_AUTH_RESPONSE_BYTES,
};

const BACKEND_UNAVAILABLE: &str = "Cloud accounts are unavailable in this build.";
const AUTH_TIMEOUT: Duration = Duration::from_secs(15);

pub(super) fn configured() -> Result<(Url, HeaderValue), String> {
    let project_ref = option_env!("COUSREDETECTIVE_SUPABASE_PROJECT_REF");
    let publishable_key = option_env!("COUSREDETECTIVE_SUPABASE_PUBLISHABLE_KEY");
    public_configuration(project_ref, publishable_key).ok_or_else(|| BACKEND_UNAVAILABLE.to_owned())
}

fn public_configuration(
    project_ref: Option<&str>,
    key: Option<&str>,
) -> Option<(Url, HeaderValue)> {
    let project = project_url(&format!("https://{}.supabase.co", project_ref?)).ok()?;
    Some((project, publishable_key(key?).ok()?))
}

pub(super) async fn sign_in(
    cloud: &CloudState,
    project: Url,
    key: HeaderValue,
    email: &str,
    password: &str,
) -> Result<SessionView, String> {
    let email = validate_credentials(email, password)?;
    let mut url = endpoint(&project, "/auth/v1/token");
    url.set_query(Some("grant_type=password"));
    let revision = cloud.lock_session()?.clear();
    let response = request(cloud, url, &key, email, password).await?;
    let status = response.status();
    if !status.is_success() {
        let code = auth_error_code(response).await;
        return Err(sign_in_error(status, code.as_deref()).to_owned());
    }

    let body = read_bounded(response, MAX_AUTH_RESPONSE_BYTES).await?;
    let auth: AuthReply = serde_json::from_slice(&body).map_err(|_| INVALID_RESPONSE)?;
    let session = session_from_auth(project, key, auth)?;
    let view = session.view();
    let mut state = cloud.lock_session()?;
    if state.revision != revision {
        return Err("This sign-in was replaced by a more recent action.".to_owned());
    }
    state.active = Some(Arc::new(session));
    Ok(view)
}

pub(super) async fn sign_up(
    cloud: &CloudState,
    project: &Url,
    key: &HeaderValue,
    email: &str,
    password: &str,
) -> Result<(), String> {
    let email = validate_credentials(email, password)?;
    if password.chars().count() < 8 {
        return Err("Choose a password with at least eight characters.".to_owned());
    }

    let url = endpoint(project, "/auth/v1/signup");
    let response = request(cloud, url, key, email, password).await?;
    let status = response.status();
    if !status.is_success() {
        let code = auth_error_code(response).await;
        // Preserve the same outcome for an existing and a newly registered
        // email. The response must not disclose whether an account exists.
        if matches!(
            code.as_deref(),
            Some("email_exists" | "user_already_exists")
        ) {
            return Ok(());
        }
        return Err(sign_up_error(status, code.as_deref()).to_owned());
    }

    let body = read_bounded(response, MAX_AUTH_RESPONSE_BYTES).await?;
    let payload: Value = serde_json::from_slice(&body).map_err(|_| INVALID_RESPONSE)?;
    let user = payload.get("user").unwrap_or(&payload);
    if !user
        .get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| canonical_uuid(id).is_some())
        || !user
            .get("email")
            .and_then(Value::as_str)
            .is_some_and(|address| address.eq_ignore_ascii_case(email))
        || user.get("is_anonymous").and_then(Value::as_bool) == Some(true)
    {
        return Err(INVALID_RESPONSE.to_owned());
    }
    // GoTrue can return a session when confirmations are disabled. The app
    // always uses a separate sign-in after signup and discards those tokens.
    Ok(())
}

fn validate_credentials<'a>(email: &'a str, password: &str) -> Result<&'a str, String> {
    let email = email.trim();
    if !valid_email(email) || password.is_empty() || password.len() > 1024 {
        return Err("Enter a valid account email and password.".to_owned());
    }
    Ok(email)
}

async fn request(
    cloud: &CloudState,
    url: Url,
    key: &HeaderValue,
    email: &str,
    password: &str,
) -> Result<Response, String> {
    cloud
        .client
        .post(url)
        .header("apikey", key.clone())
        .header("accept", "application/json")
        .json(&json!({"email": email, "password": password}))
        .timeout(AUTH_TIMEOUT)
        .send()
        .await
        .map_err(|_| {
            "Could not reach the account service. Check your connection and try again.".to_owned()
        })
}

async fn auth_error_code(response: Response) -> Option<String> {
    let body = read_bounded(response, MAX_AUTH_RESPONSE_BYTES).await.ok()?;
    let error: Value = serde_json::from_slice(&body).ok()?;
    error.get("error_code")?.as_str().map(str::to_owned)
}

fn sign_in_error(status: StatusCode, code: Option<&str>) -> &'static str {
    match (status.as_u16(), code) {
        (400 | 403, Some("email_not_confirmed")) => "Confirm your email first, then sign in.",
        (400 | 401 | 403 | 422, _) => "Sign-in failed. Check your email and password.",
        (429, _) => "Too many sign-in attempts. Try again later.",
        _ => "Sign-in is temporarily unavailable. Try again later.",
    }
}

fn sign_up_error(status: StatusCode, code: Option<&str>) -> &'static str {
    match (status.as_u16(), code) {
        (400 | 422, Some("weak_password")) => "Choose a stronger password.",
        (400 | 403 | 422, Some("signup_disabled")) => {
            "Account registration is currently unavailable. Sign in if you already have an account."
        }
        (400 | 422, Some("email_address_invalid")) => "Enter a valid email address.",
        (429, _) => "Too many registration attempts. Try again later.",
        _ => "Could not send confirmation instructions. Try sign-in or try again later.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::transport_builder;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    #[test]
    fn public_configuration_rejects_missing_credentials_and_arbitrary_targets() {
        let valid = "abcdefghij0123456789";
        let key = "sb_publishable_fixture";
        let (project, header) = public_configuration(Some(valid), Some(key)).unwrap();
        assert_eq!(
            project.as_str(),
            "https://abcdefghij0123456789.supabase.co/"
        );
        assert!(header.is_sensitive());
        assert!(public_configuration(Some(valid), None).is_none());
        assert!(public_configuration(Some(valid), Some("sb_secret_fixture")).is_none());
        for invalid in [
            "https://abcdefghij0123456789.supabase.co",
            "abcdefghij0123456789@attacker.test",
            "abcdefghij0123456789.supabase.co/attacker",
            "Abcdefghij0123456789",
        ] {
            assert!(public_configuration(Some(invalid), Some(key)).is_none());
        }
    }

    #[test]
    fn signup_and_signin_use_only_auth_routes_and_tokens_stay_native() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let project = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let fixture = thread::spawn(move || {
            for (path, response) in [
                (
                    "/auth/v1/signup",
                    r#"{"id":"00000000-0000-4000-a000-000000000001","email":"learner@example.test"}"#,
                ),
                (
                    "/auth/v1/signup",
                    r#"{"access_token":"signup.test.token","expires_in":30,"user":{"id":"00000000-0000-4000-a000-000000000001","email":"learner@example.test"}}"#,
                ),
                (
                    "/auth/v1/token?grant_type=password",
                    r#"{"access_token":"auth.test.token","expires_in":30,"user":{"id":"00000000-0000-4000-a000-000000000001","email":"learner@example.test"}}"#,
                ),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), format!("POST {path} HTTP/1.1"));
                let mut length = 0;
                let mut public_key = false;
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    let header = line.trim().to_ascii_lowercase();
                    if header.is_empty() {
                        break;
                    }
                    if let Some(value) = header.strip_prefix("content-length: ") {
                        length = value.parse().unwrap();
                    }
                    if header == "apikey: sb_publishable_fixture" {
                        public_key = true;
                    }
                    assert!(!header.starts_with("authorization:"));
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                assert!(public_key);
                assert_eq!(
                    serde_json::from_slice::<Value>(&body).unwrap(),
                    json!({"email":"learner@example.test","password":"fixture-password"})
                );
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                    response.len()
                )
                .unwrap();
            }
        });
        tauri::async_runtime::block_on(async {
            let mut cloud = CloudState::new().unwrap();
            cloud.client = transport_builder().build().unwrap();
            let key = publishable_key("sb_publishable_fixture").unwrap();
            for _ in 0..2 {
                sign_up(
                    &cloud,
                    &project,
                    &key,
                    "learner@example.test",
                    "fixture-password",
                )
                .await
                .unwrap();
                assert!(cloud.current().unwrap().1.is_none());
            }
            let view = sign_in(
                &cloud,
                project,
                key,
                "learner@example.test",
                "fixture-password",
            )
            .await
            .unwrap();
            let public = serde_json::to_value(view).unwrap();
            assert_eq!(public["email"], "learner@example.test");
            assert_eq!(public.as_object().unwrap().len(), 2);
            assert!(cloud.current().unwrap().1.is_some());
        });
        fixture.join().unwrap();
    }
}
