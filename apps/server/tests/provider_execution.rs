use std::{
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use ring::rand::SystemRandom;
use serde_json::{Value, json};
use server::{
    api::{ManualClock, production_router_with_outbound},
    auth::{AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS},
    db::{Database, ProviderConnectionInput},
    keys::InMemoryKeyProvider,
    outbound::{OutboundClient, StaticDnsResolver},
};
use tower::ServiceExt;

const ORIGIN_VALUE: &str = "http://localhost:20127";
const PASSWORD: &str = "p4-integration-password";
const CLI_TOKEN: &str = "p4-integration-cli-token";

fn unique_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-p4-exec-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn test_auth_config(root: &std::path::Path) -> AuthConfig {
    let path = root.join("auth.json");
    AuthConfig::provision(
        &path,
        PASSWORD.as_bytes(),
        CLI_TOKEN.as_bytes(),
        CookieTransport::LoopbackHttp,
        ORIGIN_VALUE,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    AuthConfig::load(&path).unwrap()
}

async fn response_json(resp: axum::response::Response) -> Value {
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn public_v1_auth_restrictions_ssrf_and_management_routes_fail_closed() {
    let root = unique_dir("v1-gates");
    fs::create_dir_all(&root).unwrap();
    let config = test_auth_config(&root);
    let db = Arc::new(Database::open(&root).await.unwrap());
    db.migrate().await.unwrap();
    let keys = Arc::new(InMemoryKeyProvider::single(1, [66u8; 32]).unwrap());

    let resolver = Arc::new(StaticDnsResolver::new(vec![
        (
            "public-provider.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        ),
        (
            "internal-dns.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::new(10, 0, 0, 8))],
        ),
    ]));
    let outbound = Arc::new(OutboundClient::new(resolver).unwrap());
    let router = production_router_with_outbound(
        Some(config),
        Some(db.clone()),
        Some(keys.clone()),
        outbound,
        Arc::new(ManualClock::new(10_000)),
    )
    .layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4200".parse::<SocketAddr>().unwrap(),
    ));

    // 1. Unauthenticated /v1/* and /api/usage fail 401 before body parsing.
    for (method, uri) in [
        (Method::POST, "/v1/chat/completions"),
        (Method::POST, "/api/v1/chat/completions"),
        (Method::POST, "/v1/messages"),
        (Method::POST, "/v1/responses"),
        (Method::GET, "/v1/models"),
        (Method::GET, "/api/usage"),
        (Method::GET, "/api/api-keys"),
        (Method::GET, "/api/combos"),
    ] {
        let res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::from("{malformed"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "route {uri}");
    }

    // Login to management session and provision a restricted API key + combo via HTTP API.
    let login_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "password": PASSWORD })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login_res.status(), StatusCode::OK);
    let cookie = login_res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let csrf_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/csrf")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let csrf = response_json(csrf_res).await["csrfToken"]
        .as_str()
        .unwrap()
        .to_owned();

    let create_key = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/api-keys")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "id": "k-restricted",
                        "name": "Restricted",
                        "plaintextKey": "sk-p4-restricted",
                        "accessRestricted": true,
                        "accessAllow": ["allowed-*"]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_key.status(), StatusCode::CREATED);
    let create_body = to_bytes(create_key.into_body(), 1024 * 64).await.unwrap();
    assert!(!String::from_utf8_lossy(&create_body).contains("sk-p4-restricted"));

    let list_keys = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/api-keys")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_keys.status(), StatusCode::OK);
    let list_keys_bytes = to_bytes(list_keys.into_body(), 1024 * 64).await.unwrap();
    assert!(!String::from_utf8_lossy(&list_keys_bytes).contains("sk-p4-restricted"));

    // 2. API key alone cannot invoke /api/dashboard/chat/completions (401).
    let dash_with_api_key = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/dashboard/chat/completions")
                .header(header::AUTHORIZATION, "Bearer sk-p4-restricted")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"requireLogin":true,"modelAlias":"fast"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dash_with_api_key.status(), StatusCode::UNAUTHORIZED);

    // 3. Dashboard session chat still fails closed 503 when no active connections exist.
    let dash_unconfigured = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/dashboard/chat/completions")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"requireLogin":true,"modelAlias":"production-local"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dash_unconfigured.status(), StatusCode::SERVICE_UNAVAILABLE);

    // 4. Restricted API key denied 403 for disallowed model.
    let forbidden = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(header::AUTHORIZATION, "Bearer sk-p4-restricted")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "model": "claude-sonnet",
                        "messages": [{"role": "user", "content": "hi"}]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

    // 5. Connection pointing to hostname that resolves to 10.0.0.8 fails closed 400 (SSRF).
    db.upsert_provider_connection(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-internal-dns".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Internal DNS".to_owned(),
            email: None,
            priority: 100,
            is_active: true,
            data: json!({ "baseUrl": "https://internal-dns.example/v1", "apiKey": "provider-tok" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    let ssrf_blocked = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(header::AUTHORIZATION, "Bearer sk-p4-restricted")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "model": "allowed-model",
                        "messages": [{"role": "user", "content": "hi"}]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ssrf_blocked.status(), StatusCode::BAD_REQUEST);

    // 6. GET /api/usage works for session-authenticated operator.
    let usage_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/usage")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(usage_res.status(), StatusCode::OK);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
