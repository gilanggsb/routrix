#[path = "provider_execution/helpers.rs"]
mod helpers;

use std::fs;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use serde_json::json;
use tower::ServiceExt;

use helpers::{
    ORIGIN_VALUE, build_provider_test_harness, login_and_provision_restricted_key,
    seed_internal_dns_connection, unique_dir,
};

#[tokio::test]
async fn public_v1_auth_restrictions_ssrf_and_management_routes_fail_closed() {
    let root = unique_dir("v1-gates");
    fs::create_dir_all(&root).unwrap();
    let (db, keys, router) = build_provider_test_harness(&root).await;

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

    let (cookie, csrf) = login_and_provision_restricted_key(&router).await;

    // 2. API key alone cannot invoke /api/dashboard/chat/completions (401).
    let dash_with_api_key = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/dashboard/chat/completions")
                .header(
                    header::AUTHORIZATION,
                    "Bearer sk-p4-restricted-padded-for-min-length-32",
                )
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
                .header(
                    header::AUTHORIZATION,
                    "Bearer sk-p4-restricted-padded-for-min-length-32",
                )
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
    seed_internal_dns_connection(&db, &keys).await;
    let ssrf_blocked = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(
                    header::AUTHORIZATION,
                    "Bearer sk-p4-restricted-padded-for-min-length-32",
                )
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
