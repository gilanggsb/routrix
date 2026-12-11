use axum::{
    Router,
    body::to_bytes,
    http::{Method, StatusCode},
};
use serde_json::json;
use tower::ServiceExt;

use super::helpers::{response_json, session_json_req};

pub(super) async fn verify_providers_nodes_and_pools(router: &Router, cookie: &str, csrf: &str) {
    let bad_provider = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/providers",
            cookie,
            csrf,
            json!({
                "id": "p-bad",
                "provider": "openai",
                "name": "SSRF Probe",
                "data": { "apiKey": "sk-never", "baseUrl": "http://169.254.169.254/latest/meta-data" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(bad_provider.status(), StatusCode::BAD_REQUEST);

    let good_provider = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/providers",
            cookie,
            csrf,
            json!({
                "id": "p-good",
                "provider": "openai",
                "name": "Public OpenAI",
                "data": { "apiKey": "sk-upstream-secret-corpus", "baseUrl": "https://api.example.test/v1" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(good_provider.status(), StatusCode::CREATED);
    let good_provider_txt = String::from_utf8(
        to_bytes(good_provider.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!good_provider_txt.contains("sk-upstream-secret-corpus"));

    let put_provider = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/providers/p-good",
            cookie,
            csrf,
            json!({
                "provider": "openai",
                "name": "Updated OpenAI",
                "data": { "apiKey": "sk-upstream-secret-2", "baseUrl": "https://api.example.test/v1" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(put_provider.status(), StatusCode::OK);
    let put_provider_txt = String::from_utf8(
        to_bytes(put_provider.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!put_provider_txt.contains("sk-upstream-secret-2"));

    let node_ssrf_post = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/provider-nodes",
            cookie,
            csrf,
            json!({
                "id": "n-ssrf",
                "type": "openai-compatible",
                "name": "SSRF Node",
                "data": {
                    "baseUrl": "https://api.example.test/v1",
                    "endpointUrl": "http://169.254.169.254/latest/meta-data"
                }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(node_ssrf_post.status(), StatusCode::BAD_REQUEST);

    let node_post = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/provider-nodes",
            cookie,
            csrf,
            json!({
                "id": "n-good",
                "type": "openai-compatible",
                "name": "Example Node",
                "data": { "baseUrl": "https://api.example.test/v1" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(node_post.status(), StatusCode::CREATED);

    let node_put = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/provider-nodes/n-good",
            cookie,
            csrf,
            json!({
                "type": "openai-compatible",
                "name": "Renamed Node",
                "data": { "baseUrl": "https://api.example.test/v1" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(node_put.status(), StatusCode::OK);
    let node_put_json = response_json(node_put).await;
    assert!(node_put_json["node"]["createdAt"].as_str().is_some());

    let pool_post = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/proxy-pools",
            cookie,
            csrf,
            json!({
                "id": "pool-good",
                "isActive": true,
                "data": { "proxyUrl": "https://api.example.test:8443", "password": "proxy-secret-value" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(pool_post.status(), StatusCode::CREATED);
    let pool_txt = String::from_utf8(
        to_bytes(pool_post.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!pool_txt.contains("proxy-secret-value"));

    let pool_put = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/proxy-pools/pool-good",
            cookie,
            csrf,
            json!({
                "isActive": false,
                "testStatus": "ok",
                "data": { "proxyUrl": "https://api.example.test:8443", "password": "proxy-secret-updated" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(pool_put.status(), StatusCode::OK);
    let pool_put_txt = String::from_utf8(
        to_bytes(pool_put.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!pool_put_txt.contains("proxy-secret-updated"));
}
