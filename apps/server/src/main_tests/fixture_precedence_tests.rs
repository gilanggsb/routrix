use super::*;
use axum::http::header::SET_COOKIE;
use ring::rand::SystemRandom;
use server::auth::{CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS};
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

fn fixture_auth_config_path() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-main-auth-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
}

#[tokio::test]
async fn valid_production_config_wins_over_fixture_in_actual_argument_path() {
    const ORIGIN: &str = "http://localhost:20127";
    const PASSWORD: &str = "main-test-password";
    let path = fixture_auth_config_path();
    AuthConfig::provision(
        &path,
        PASSWORD.as_bytes(),
        b"main-test-cli-token",
        CookieTransport::LoopbackHttp,
        ORIGIN,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    let path_arg = path.to_str().unwrap().to_owned();
    let key_path = fixture_auth_config_path();
    FileExternalKeyProvider::provision(&key_path, &[7u8; 32], 1).unwrap();
    let data_dir = fixture_auth_config_path();
    let router = app_from_args(&[
        "--auth-config".to_owned(),
        path_arg,
        "--data-dir".to_owned(),
        data_dir.to_str().unwrap().to_owned(),
        "--key-file".to_owned(),
        key_path.to_str().unwrap().to_owned(),
    ])
    .await
    .layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:3200".parse::<SocketAddr>().unwrap(),
    ));
    fs::remove_file(&path).unwrap();

    let fixture_only = Request::builder()
        .uri("/api/auth/session")
        .header(
            api::DASHBOARD_AUTH_HEADER,
            "routrix-e2e-synthetic-dashboard",
        )
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(fixture_only).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let login = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header("content-type", "application/json")
        .header("origin", ORIGIN)
        .header("sec-fetch-site", "same-origin")
        .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
        .unwrap();
    let response = router.clone().oneshot(login).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response
        .headers()
        .get(SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .expect("production login must issue a session cookie");
    let session = Request::builder()
        .uri("/api/auth/session")
        .header("cookie", cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.oneshot(session).await.unwrap().status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn production_argument_wins_over_fixture_even_when_invalid() {
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/dashboard/chat/completions")
        .header(
            api::DASHBOARD_AUTH_HEADER,
            "routrix-e2e-synthetic-dashboard",
        )
        .header("content-type", "application/json")
        .body(Body::from(r#"{"requireLogin":true}"#))
        .unwrap();
    let response = app_from_args(&[
        "--auth-config".to_owned(),
        "owned-missing-config".to_owned(),
    ])
    .await
    .oneshot(request)
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}
