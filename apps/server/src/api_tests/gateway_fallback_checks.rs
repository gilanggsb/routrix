use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, RETRY_AFTER},
    },
    response::Response,
};
use serde_json::json;
use tower::ServiceExt;

use crate::{
    db::{Database, ProviderConnectionInput},
    keys::ExternalKeyProvider,
};

use super::helpers::{PASSWORD, cookie_from, login, response_json};

pub(super) async fn send_v1_chat(router: &Router, model: &str, message: &str) -> Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, "Bearer sk-live-wire")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "model": model,
                        "messages": [{ "role": "user", "content": message }]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap()
}

pub(super) async fn verify_exhausted_mappings(
    router: &Router,
    rl_hits: &Arc<Mutex<Vec<String>>>,
    cl_captured: &Arc<Mutex<Vec<String>>>,
) {
    let exhausted_401 = send_v1_chat(router, "openai/gpt-primary", "exhaust 401").await;
    assert_eq!(exhausted_401.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(
        response_json(exhausted_401).await["error"],
        "upstream provider rejected credentials (401)"
    );

    let exhausted_403 = send_v1_chat(router, "openai/gpt-primary", "exhaust 403").await;
    assert_eq!(exhausted_403.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(
        response_json(exhausted_403).await["error"],
        "upstream provider rejected credentials (403)"
    );

    let exhausted_402 = send_v1_chat(router, "openai/gpt-primary", "exhaust 402").await;
    assert_eq!(exhausted_402.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(
        response_json(exhausted_402).await["error"],
        "upstream provider returned quota/payment error (402)"
    );

    let exhausted_429 = send_v1_chat(router, "openai/gpt-primary", "exhaust 429").await;
    assert_eq!(exhausted_429.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        exhausted_429
            .headers()
            .get(RETRY_AFTER)
            .unwrap()
            .to_str()
            .unwrap(),
        "60"
    );
    assert_eq!(
        response_json(exhausted_429).await["error"],
        "all provider accounts rate-limited"
    );

    let exhausted_502 = send_v1_chat(router, "openai/gpt-primary", "exhaust 502").await;
    assert_eq!(exhausted_502.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(
        response_json(exhausted_502).await["error"],
        "upstream request failed"
    );

    let cl_hits_before_4xx = cl_captured.lock().unwrap().len();
    for expected_status in [
        StatusCode::BAD_REQUEST,
        StatusCode::NOT_FOUND,
        StatusCode::UNPROCESSABLE_ENTITY,
    ] {
        let preserved = send_v1_chat(router, "smart", "non-fallback 4xx").await;
        assert_eq!(preserved.status(), expected_status);
        assert_eq!(
            response_json(preserved).await["error"],
            "upstream request rejected"
        );
    }
    assert_eq!(cl_captured.lock().unwrap().len(), cl_hits_before_4xx);
    assert_eq!(rl_hits.lock().unwrap().len(), 12);
}

pub(super) async fn verify_usage_and_legacy_ssrf(
    router: &Router,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
) {
    let cookie = cookie_from(&login(router, PASSWORD).await);
    let usage_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/usage")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(usage_res.status(), StatusCode::OK);
    let usage_json = response_json(usage_res).await;
    assert_eq!(usage_json["totalRequests"].as_i64(), Some(15));
    assert_eq!(usage_json["totalPromptTokens"].as_i64(), Some(72));
    assert_eq!(usage_json["totalCompletionTokens"].as_i64(), Some(32));

    let exported = db.export_database(keys).await.unwrap();
    let details = exported["requestDetails"].as_array().unwrap();
    assert_eq!(details.len(), 15);
    for (expected_status, expected_count) in [
        (200_i64, 6_usize),
        (401, 2),
        (402, 2),
        (403, 2),
        (400, 1),
        (404, 1),
        (422, 1),
    ] {
        let matching: Vec<_> = details
            .iter()
            .filter(|d| d["status"].as_i64() == Some(expected_status))
            .collect();
        assert_eq!(
            matching.len(),
            expected_count,
            "unexpected requestDetails count for status {expected_status}"
        );
        if matches!(expected_status, 401 | 402 | 403) {
            for row in &matching {
                assert_eq!(
                    row["data"]["provider"]["response"]["status"].as_i64(),
                    Some(expected_status)
                );
                assert_eq!(
                    row["data"]["request"]["headers"]["authorization"].as_str(),
                    Some("[REDACTED]")
                );
                if expected_status == 401 {
                    assert_eq!(
                        row["data"]["provider"]["response"]["headers"]["set-cookie"].as_str(),
                        Some("[REDACTED]")
                    );
                }
            }
            if expected_status == 401 {
                let first_401_body = &matching[0]["data"]["provider"]["response"]["body"];
                if !first_401_body.is_null() {
                    assert_eq!(first_401_body["error"]["type"], "invalid_api_key");
                    assert_eq!(first_401_body["error"]["api_key"], "[REDACTED]");
                    assert_eq!(
                        first_401_body["error"]["message"],
                        "Incorrect API key provided: [REDACTED]"
                    );
                }
            }
        }
    }
    assert!(details.iter().any(|d| {
        d["status"].as_i64() == Some(401)
            && d["data"]["provider"]["response"]["body"]["error"]["type"] == "invalid_api_key"
    }));
    let details_str = serde_json::to_string(details).unwrap();
    assert!(!details_str.contains("sk-live-wire"));
    assert!(!details_str.contains("sk-upstream-leak-xyz"));
    assert!(!details_str.contains("rl-secret-inline"));
    assert!(!details_str.contains("secret-cookie"));
    assert!(!details_str.contains("rl-secret-cookie"));
    assert!(!details_str.contains("cl-secret"));
    assert!(!details_str.contains("rl-secret"));

    db.insert_raw_provider_connection_for_test(
        keys,
        &ProviderConnectionInput {
            id: "conn-evil-raw".to_owned(),
            provider: "openai-responses".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Evil Raw".to_owned(),
            email: None,
            priority: 99,
            is_active: true,
            data: json!({ "baseUrl": "http://169.254.169.254/v1", "apiKey": "k" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let ssrf_err = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/responses")
                .header(AUTHORIZATION, "Bearer sk-live-wire")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "model": "openai-responses/gpt-4.1",
                        "input": "blocked"
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ssrf_err.status(), StatusCode::BAD_REQUEST);
}
