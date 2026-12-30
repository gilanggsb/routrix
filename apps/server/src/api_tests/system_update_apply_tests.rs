use std::{fs, path::PathBuf, sync::Arc};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::connect_info::MockConnectInfo,
    http::{Method, Request, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{
    api::{ManualClock, REAUTH_PASSWORD_HEADER, production_router_from_state},
    auth::CookieTransport,
    shared::{
        console_log::console_log,
        http::{CSRF_HEADER, production_state},
    },
};

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, production_request,
    temp_test_dir,
};

const URI: &str = "/api/system/update";
const NOW: u64 = 10_000;

/// The folder that `compose.updater.yaml` mounts, plus a router that sees it.
struct Fixture {
    dir: PathBuf,
    router: Router,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Fixture {
    fn new(release: bool) -> Self {
        let dir = temp_test_dir("updater");
        fs::create_dir_all(dir.join("request")).unwrap();
        fs::create_dir_all(dir.join("status")).unwrap();
        let router = router(Some(dir.clone()), release);
        let fixture = Self { dir, router };
        fixture.status("idle", None, 0);
        fixture
    }

    fn raw_status(&self, content: &str) {
        fs::write(self.dir.join("status/status.json"), content).unwrap();
    }

    fn status(&self, state: &str, step: Option<&str>, updated_at: u64) {
        let status = json!({
            "state": state, "step": step, "from": "1.2.0", "to": "1.3.0",
            "message": "Fixed helper text.", "updatedAt": updated_at
        });
        self.raw_status(&status.to_string());
    }

    fn request_file(&self) -> PathBuf {
        self.dir.join("request/request")
    }
}

fn router(dir: Option<PathBuf>, release: bool) -> Router {
    let clock = Arc::new(ManualClock::new(NOW));
    let state = production_state(Some(auth_config(CookieTransport::LoopbackHttp)), clock)
        .with_updater_for_test(dir, release);
    production_router_from_state(state).layer(MockConnectInfo(
        "127.0.0.1:3010".parse::<std::net::SocketAddr>().unwrap(),
    ))
}

async fn session(router: &Router) -> (String, String) {
    let response = login(router, PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = cookie_from(&response);
    let csrf = csrf_for(router, &cookie).await;
    (cookie, csrf)
}

async fn send(router: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn update_request(cookie: &str, csrf: &str, password: Option<&str>) -> Request<Body> {
    let mut request = authed_request(Method::POST, URI, cookie, csrf, r#"{"version":"9.9.9"}"#);
    if let Some(password) = password {
        request
            .headers_mut()
            .insert(REAUTH_PASSWORD_HEADER, password.parse().unwrap());
    }
    request
}

async fn get(router: &Router) -> Value {
    let (cookie, csrf) = session(router).await;
    let request = authed_request(Method::GET, URI, &cookie, &csrf, "");
    let (status, body) = send(router, request).await;
    assert_eq!(status, StatusCode::OK);
    body
}

async fn post(router: &Router) -> (StatusCode, Value) {
    let (cookie, csrf) = session(router).await;
    send(router, update_request(&cookie, &csrf, Some(PASSWORD))).await
}

#[tokio::test]
async fn status_needs_a_session() {
    let fixture = Fixture::new(true);
    let request = production_request(Method::GET, URI, "");
    assert_eq!(
        send(&fixture.router, request).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn status_reports_the_helper_file() {
    let fixture = Fixture::new(true);
    fixture.status("running", Some("download"), NOW - 5);
    assert_eq!(
        get(&fixture.router).await,
        json!({
            "available": true,
            "requested": false,
            "status": {
                "state": "running", "step": "download", "from": "1.2.0", "to": "1.3.0",
                "message": "Fixed helper text.", "updatedAt": NOW - 5
            }
        })
    );
    fixture.status("rolled_back", Some("rollback"), NOW - 1);
    assert_eq!(get(&fixture.router).await["status"]["state"], "rolled_back");
}

#[tokio::test]
async fn an_unusable_status_file_is_reported_as_no_status() {
    let fixture = Fixture::new(true);
    let good = |state: &str, step: &str, from: &str| {
        format!(
            r#"{{"state":"{state}","step":{step},"from":{from},"to":null,"message":"m","updatedAt":1}}"#
        )
    };
    let oversized = format!("{}{}", good("idle", "null", "null"), " ".repeat(64 * 1024));
    for content in [
        String::new(),
        "not json".to_owned(),
        r#"{"state":"idle"}"#.to_owned(),
        good("exploded", "null", "null"),
        good("running", r#""/etc/shadow""#, "null"),
        oversized,
    ] {
        fixture.raw_status(&content);
        let body = get(&fixture.router).await;
        assert_eq!(body["available"], true);
        assert_eq!(body["status"], Value::Null, "{:.80}", content);
    }
    // Version fields that are not versions are dropped.
    fixture.raw_status(&good("idle", "null", r#""/srv/routrix""#));
    assert_eq!(get(&fixture.router).await["status"]["from"], Value::Null);
}

#[tokio::test]
async fn update_is_unavailable_without_a_release_build_or_helper() {
    let local = Fixture::new(false);
    let no_status = Fixture::new(true);
    fs::remove_file(no_status.dir.join("status/status.json")).unwrap();
    let no_request_dir = Fixture::new(true);
    fs::remove_dir(no_request_dir.dir.join("request")).unwrap();
    let no_dir = router(None, true);
    for (router, reason) in [
        (&local.router, "release build"),
        (&no_status.router, "helper"),
        (&no_request_dir.router, "helper"),
        (&no_dir, "helper"),
    ] {
        let body = get(router).await;
        assert_eq!(body["available"], false, "{reason}");
        assert_eq!(body["requested"], false);
        assert_eq!(body["status"], Value::Null);
        assert!(body["reason"].as_str().unwrap().contains(reason), "{body}");

        let (status, body) = post(router).await;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
        assert!(body["error"].as_str().unwrap().contains(reason), "{body}");
    }
    assert!(!local.request_file().exists());
}

#[tokio::test]
async fn update_needs_session_csrf_origin_and_password_before_any_write() {
    let fixture = Fixture::new(true);
    let router = &fixture.router;
    let mut no_session = production_request(Method::POST, URI, "");
    no_session
        .headers_mut()
        .insert(REAUTH_PASSWORD_HEADER, PASSWORD.parse().unwrap());
    assert_eq!(send(router, no_session).await.0, StatusCode::UNAUTHORIZED);

    let (cookie, csrf) = session(router).await;
    let mut no_csrf = update_request(&cookie, &csrf, Some(PASSWORD));
    no_csrf.headers_mut().remove(CSRF_HEADER);
    let mut foreign_origin = update_request(&cookie, &csrf, Some(PASSWORD));
    foreign_origin
        .headers_mut()
        .insert("origin", "http://evil.example".parse().unwrap());
    for request in [
        no_csrf,
        foreign_origin,
        update_request(&cookie, &csrf, None),
        update_request(&cookie, &csrf, Some("wrong-password")),
    ] {
        assert_eq!(send(router, request).await.0, StatusCode::UNAUTHORIZED);
    }
    assert!(!fixture.request_file().exists());
}

#[tokio::test]
async fn update_writes_one_empty_request_and_logs_it() {
    let fixture = Fixture::new(true);
    let (status, _) = post(&fixture.router).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    // Nothing from the client, such as a version, reaches the helper.
    assert_eq!(fs::read(fixture.request_file()).unwrap(), b"");
    assert!(
        console_log()
            .snapshot()
            .iter()
            .any(|entry| entry.message.contains("update requested from Settings"))
    );
    assert_eq!(get(&fixture.router).await["requested"], true);

    let (status, body) = post(&fixture.router).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let error = body["error"].as_str().unwrap();
    assert!(error.contains("journalctl -u routrix-updater"), "{error}");
}

#[tokio::test]
async fn a_running_update_is_a_conflict() {
    let fixture = Fixture::new(true);
    fixture.status("running", Some("backup"), NOW - 3600);
    assert_eq!(post(&fixture.router).await.0, StatusCode::CONFLICT);
    assert!(!fixture.request_file().exists());
}

#[tokio::test]
async fn a_running_status_older_than_an_hour_no_longer_blocks() {
    let fixture = Fixture::new(true);
    fixture.status("running", Some("download"), NOW - 3601);
    let status = get(&fixture.router).await["status"].clone();
    assert_eq!(status["state"], "failed");
    assert!(
        status["message"]
            .as_str()
            .unwrap()
            .contains("journalctl -u routrix-updater"),
        "{status}"
    );
    assert_eq!(post(&fixture.router).await.0, StatusCode::ACCEPTED);
}

#[cfg(unix)]
#[tokio::test]
async fn a_request_that_cannot_be_written_is_a_clear_error() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new(true);
    let requests = fixture.dir.join("request");
    fs::set_permissions(&requests, fs::Permissions::from_mode(0o500)).unwrap();
    let (status, body) = post(&fixture.router).await;
    fs::set_permissions(&requests, fs::Permissions::from_mode(0o700)).unwrap();

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let error = body["error"].as_str().unwrap();
    assert!(
        error.contains("Could not write the update request"),
        "{error}"
    );
    assert!(!error.contains(fixture.dir.to_str().unwrap()), "{error}");
}

#[tokio::test]
async fn the_old_version_update_route_stays_absent() {
    let fixture = Fixture::new(true);
    let (cookie, csrf) = session(&fixture.router).await;
    for method in [Method::GET, Method::POST] {
        let mut request = authed_request(method, "/api/version/update", &cookie, &csrf, "");
        request
            .headers_mut()
            .insert(REAUTH_PASSWORD_HEADER, PASSWORD.parse().unwrap());
        assert_eq!(
            send(&fixture.router, request).await.0,
            StatusCode::NOT_FOUND
        );
    }
    assert!(!fixture.request_file().exists());
}
