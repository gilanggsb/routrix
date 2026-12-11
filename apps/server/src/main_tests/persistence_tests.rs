use super::*;
use ring::rand::SystemRandom;
use server::auth::{CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS};
use std::fs;

#[tokio::test]
async fn valid_persistence_flags_persist_settings_and_aliases_across_restarts() {
    const ORIGIN: &str = "http://127.0.0.1:20127";
    const PASSWORD: &str = "main-persistence-password";
    let root = temp_root("persistence");
    let auth_path = root.join("auth.bin");
    let key_path = root.join("external.key");
    let data_dir = root.join("data");

    AuthConfig::provision(
        &auth_path,
        PASSWORD.as_bytes(),
        b"main-persistence-cli",
        CookieTransport::LoopbackHttp,
        ORIGIN,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    FileExternalKeyProvider::provision(&key_path, &[7u8; 32], 1).unwrap();

    let args = vec![
        "--auth-config".to_owned(),
        auth_path.to_str().unwrap().to_owned(),
        "--data-dir".to_owned(),
        data_dir.to_str().unwrap().to_owned(),
        "--key-file".to_owned(),
        key_path.to_str().unwrap().to_owned(),
    ];

    let router1 = app_from_args(&args)
        .await
        .layer(axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:3201".parse::<SocketAddr>().unwrap(),
        ));
    let login = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header("content-type", "application/json")
        .header("origin", ORIGIN)
        .header("sec-fetch-site", "same-origin")
        .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
        .unwrap();
    let login_res = router1.clone().oneshot(login).await.unwrap();
    assert_eq!(login_res.status(), StatusCode::OK);
    let cookie = login_res
        .headers()
        .get(axum::http::header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let csrf_res = router1
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/csrf")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let csrf_body = axum::body::to_bytes(csrf_res.into_body(), 4096)
        .await
        .unwrap();
    let csrf = serde_json::from_slice::<serde_json::Value>(&csrf_body).unwrap()["csrfToken"]
        .as_str()
        .unwrap()
        .to_owned();

    let put_alias = router1
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/models/alias")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("origin", ORIGIN)
                .header("sec-fetch-site", "same-origin")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"alias":"durable","model":"model-v2"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_alias.status(), StatusCode::OK);

    // Rebuild router from same --data-dir and --key-file (simulating restart).
    let router2 = app_from_args(&args)
        .await
        .layer(axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:3202".parse::<SocketAddr>().unwrap(),
        ));
    let login2 = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header("content-type", "application/json")
        .header("origin", ORIGIN)
        .header("sec-fetch-site", "same-origin")
        .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
        .unwrap();
    let login2_res = router2.clone().oneshot(login2).await.unwrap();
    let cookie2 = login2_res
        .headers()
        .get(axum::http::header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let get_alias = router2
        .oneshot(
            Request::builder()
                .uri("/api/models/alias/durable")
                .header("cookie", &cookie2)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_alias.status(), StatusCode::OK);
    let body = axum::body::to_bytes(get_alias.into_body(), 4096)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["model"], "model-v2");

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn invalid_key_file_with_persistence_fails_closed() {
    const ORIGIN: &str = "http://127.0.0.1:20127";
    let root = temp_root("bad-key");
    let auth_path = root.join("auth.bin");
    AuthConfig::provision(
        &auth_path,
        b"password-1234",
        b"cli-token-1234",
        CookieTransport::LoopbackHttp,
        ORIGIN,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    let args = vec![
        "--auth-config".to_owned(),
        auth_path.to_str().unwrap().to_owned(),
        "--data-dir".to_owned(),
        root.join("data").to_str().unwrap().to_owned(),
        "--key-file".to_owned(),
        root.join("missing.key").to_str().unwrap().to_owned(),
    ];
    let res = app_from_args(&args)
        .await
        .oneshot(
            Request::builder()
                .uri("/api/auth/session")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    let _ = fs::remove_dir_all(&root);
}
