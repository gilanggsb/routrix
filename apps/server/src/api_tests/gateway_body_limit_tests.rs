use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{
    api::{ManualClock, production_router_with_persistence_and_mock_peer},
    auth::CookieTransport,
    db::Database,
    keys::InMemoryKeyProvider,
    shared::http::{MAX_BODY_BYTES, MAX_GATEWAY_BODY_BYTES},
};

use super::helpers::{auth_config, temp_test_dir};

const API_KEY: &str = "sk-body-limit-key";

async fn gateway_router(prefix: &str) -> Router {
    let root = temp_test_dir(prefix);
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    let keys = Arc::new(InMemoryKeyProvider::single(1, [17u8; 32]).unwrap());
    db.insert_api_key(
        keys.as_ref(),
        "k-body",
        API_KEY,
        "body limit",
        "2026-12-15T00:00:00Z",
    )
    .await
    .unwrap();
    production_router_with_persistence_and_mock_peer(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db),
        Some(keys),
        Arc::new(ManualClock::new(1_765_800_000)),
        "127.0.0.1:3420".parse().unwrap(),
    )
}

fn post(uri: &str, api_key: Option<&str>, body: Vec<u8>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(CONTENT_TYPE, "application/json");
    if let Some(key) = api_key {
        builder = builder.header(AUTHORIZATION, format!("Bearer {key}"));
    }
    builder.body(Body::from(body)).unwrap()
}

/// A valid chat request whose single message makes the body about `size` bytes.
fn chat_body(size: usize) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "model": "openai/gpt-4o-mini",
        "messages": [{ "role": "user", "content": "x".repeat(size) }],
    }))
    .unwrap()
}

/// A body of exactly `len` bytes that is cheap to build. It is not valid JSON, so
/// use it only where the size check runs before parsing.
fn blank_body(len: usize) -> Vec<u8> {
    vec![b' '; len]
}

async fn json_body(response: axum::response::Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 64 * 1024).await.unwrap())
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn gateway_accepts_bodies_far_above_the_management_limit() {
    let router = gateway_router("api-body-large").await;
    let body = chat_body(4 * MAX_BODY_BYTES);
    let expected_tokens = body.len().div_ceil(4);
    let response = router
        .clone()
        .oneshot(post("/v1/messages/count_tokens", Some(API_KEY), body))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["input_tokens"], expected_tokens);

    // The chat route gets past body parsing: whatever it answers without a
    // provider, it is not a size or JSON rejection.
    let response = router
        .clone()
        .oneshot(post(
            "/v1/chat/completions",
            Some(API_KEY),
            chat_body(4 * MAX_BODY_BYTES),
        ))
        .await
        .unwrap();
    let status = response.status();
    let body = json_body(response).await;
    assert_ne!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_ne!(body["error"], "invalid request", "{status} {body}");
}

#[tokio::test]
async fn gateway_accepts_a_body_exactly_at_the_gateway_limit() {
    let router = gateway_router("api-body-at-limit").await;
    let body = chat_body(MAX_GATEWAY_BODY_BYTES - chat_body(0).len());
    assert_eq!(body.len(), MAX_GATEWAY_BODY_BYTES);
    let response = router
        .oneshot(post("/v1/messages/count_tokens", Some(API_KEY), body))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn gateway_rejects_bodies_over_the_gateway_limit_with_413() {
    let router = gateway_router("api-body-over").await;
    for uri in [
        "/v1/chat/completions",
        "/v1/messages",
        "/v1/responses",
        "/v1/responses/compact",
        "/v1/messages/count_tokens",
    ] {
        let response = router
            .clone()
            .oneshot(post(
                uri,
                Some(API_KEY),
                blank_body(MAX_GATEWAY_BODY_BYTES + 1),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE, "{uri}");
    }
}

#[tokio::test]
async fn gateway_checks_the_api_key_before_reading_a_large_body() {
    let router = gateway_router("api-body-unauth").await;
    let response = router
        .oneshot(post(
            "/v1/chat/completions",
            None,
            blank_body(MAX_GATEWAY_BODY_BYTES),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
