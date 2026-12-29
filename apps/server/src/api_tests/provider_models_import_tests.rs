use std::{
    fs,
    net::{IpAddr, Ipv4Addr},
};

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header::COOKIE},
};
use serde_json::json;
use tower::ServiceExt;

use crate::{
    db::{ProviderConnectionInput, ProviderNodeInput},
    shared::http::MAX_BODY_BYTES,
};

use super::helpers::{
    PASSWORD, cookie_from, localhost_entry, login, response_json, setup_outbound_db_router,
    spawn_http_script_server,
};

fn get_authed(uri: &str, cookie: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(COOKIE, cookie)
        .body(Body::empty())
        .unwrap()
}

fn http_json_response(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn provider_models_import_enforces_auth_ssrf_and_parses_upstream_models() {
    let openai_key = "sk-openai-secret-do-not-leak";
    let claude_key = "sk-ant-secret-do-not-leak";

    let (ok_port, captured_reqs, ok_handle) = spawn_http_script_server(vec![
        // 1. OpenAI connection without /models suffix
        http_json_response(
            "200 OK",
            r#"{"data":[{"id":"gpt-4o"},{"id":"gpt-4o-mini"},{"id":"GPT-4O"}]}"#,
        ),
        // 2. OpenAI connection already ending with /models/
        http_json_response(
            "200 OK",
            r#"{"data":[{"id":"gpt-4o"},{"id":"gpt-4o-mini"}]}"#,
        ),
        // 3. Claude/Anthropic-compatible connection inheriting baseUrl from node
        http_json_response(
            "200 OK",
            r#"{"data":[{"id":"claude-sonnet-4-20250514"},{"id":"claude-3-5-haiku-20241022"}]}"#,
        ),
        // 4. Empty list
        http_json_response("200 OK", r#"{"data":[]}"#),
        // 5. Upstream 401 echoing secret
        http_json_response(
            "401 Unauthorized",
            &format!(r#"{{"error":"invalid api key {openai_key}"}}"#),
        ),
        // 6. Upstream 500 echoing secret
        http_json_response(
            "500 Internal Server Error",
            &format!(r#"{{"error":"upstream crash {openai_key}"}}"#),
        ),
        // 7. Upstream 200 with invalid JSON
        http_json_response("200 OK", "not-valid-json"),
    ])
    .await;

    let (trap_port, _trap_captured, trap_handle) = spawn_http_script_server(vec![
        "HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
    ])
    .await;

    let (root, db, keys, router) = setup_outbound_db_router(
        "api-provider-models-import",
        77u8,
        2_000,
        "127.0.0.1:4101",
        vec![
            localhost_entry("wire-ok.example"),
            localhost_entry("wire-trap.example"),
            ("mixed.example", IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))),
        ],
        vec![ok_port, trap_port],
    )
    .await;

    // 1. Unauthenticated request -> 401 Unauthorized
    let unauth = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/providers/any/models")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let cookie = cookie_from(&login(&router, PASSWORD).await);

    // 2. Missing connection ID -> 404 NotFound
    let missing = router
        .clone()
        .oneshot(get_authed("/api/providers/does-not-exist/models", &cookie))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    // 3a. Unsafe/SSRF target URL directly on connection -> 400 BadRequest
    db.insert_raw_provider_connection_for_test(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-ssrf-direct".to_owned(),
            provider: "openai-compatible".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "SSRF Direct".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({
                "baseUrl": "http://169.254.169.254/v1",
                "apiKey": openai_key
            }),
            created_at: "2026-12-18T00:00:00Z".to_owned(),
            updated_at: "2026-12-18T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let ssrf_direct = router
        .clone()
        .oneshot(get_authed(
            "/api/providers/conn-ssrf-direct/models",
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(ssrf_direct.status(), StatusCode::BAD_REQUEST);

    // 3b. Unsafe/SSRF target URL inherited from linked node -> 400 BadRequest
    db.insert_raw_provider_node_for_test(
        "node-ssrf-bad",
        "openai-compatible",
        "Bad Node",
        &json!({ "baseUrl": "http://mixed.example/v1" }),
    )
    .await
    .unwrap();
    db.insert_raw_provider_connection_for_test(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-ssrf-node".to_owned(),
            provider: "node-ssrf-bad".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "SSRF Node".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({
                "nodeId": "node-ssrf-bad",
                "apiKey": openai_key
            }),
            created_at: "2026-12-18T00:00:00Z".to_owned(),
            updated_at: "2026-12-18T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let ssrf_node = router
        .clone()
        .oneshot(get_authed("/api/providers/conn-ssrf-node/models", &cookie))
        .await
        .unwrap();
    assert_eq!(ssrf_node.status(), StatusCode::BAD_REQUEST);

    // 3c. Redirect trap to metadata IP -> 400 BadRequest
    db.upsert_provider_connection(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-ssrf-trap".to_owned(),
            provider: "openai-compatible".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "SSRF Trap".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({
                "baseUrl": format!("http://wire-trap.example:{trap_port}/v1"),
                "apiKey": openai_key
            }),
            created_at: "2026-12-18T00:00:00Z".to_owned(),
            updated_at: "2026-12-18T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let ssrf_trap = router
        .clone()
        .oneshot(get_authed("/api/providers/conn-ssrf-trap/models", &cookie))
        .await
        .unwrap();
    assert_eq!(ssrf_trap.status(), StatusCode::BAD_REQUEST);

    // 4a. OpenAI-compatible connection without /models suffix
    db.upsert_provider_connection(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-openai-base".to_owned(),
            provider: "openai-compatible".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "OpenAI Base".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({
                "baseUrl": format!("http://wire-ok.example:{ok_port}/v1"),
                "apiKey": openai_key
            }),
            created_at: "2026-12-18T00:00:00Z".to_owned(),
            updated_at: "2026-12-18T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let res_openai_base = router
        .clone()
        .oneshot(get_authed(
            "/api/providers/conn-openai-base/models",
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(res_openai_base.status(), StatusCode::OK);
    let body_openai_base = response_json(res_openai_base).await;
    assert_eq!(
        body_openai_base,
        json!({
            "models": [
                { "id": "gpt-4o", "capabilities": ["chat", "vision"], "family": "GPT-4o" },
                { "id": "gpt-4o-mini", "capabilities": ["chat", "vision"], "family": "GPT-4o" }
            ]
        })
    );

    // 4b. OpenAI-compatible connection already ending with /models/
    db.upsert_provider_connection(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-openai-models".to_owned(),
            provider: "openai-compatible".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "OpenAI With Models".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({
                "baseUrl": format!("http://wire-ok.example:{ok_port}/v1/models/"),
                "apiKey": openai_key
            }),
            created_at: "2026-12-18T00:00:00Z".to_owned(),
            updated_at: "2026-12-18T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let res_openai_models = router
        .clone()
        .oneshot(get_authed(
            "/api/providers/conn-openai-models/models",
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(res_openai_models.status(), StatusCode::OK);
    let body_openai_models = response_json(res_openai_models).await;
    assert_eq!(
        body_openai_models,
        json!({
            "models": [
                { "id": "gpt-4o", "capabilities": ["chat", "vision"], "family": "GPT-4o" },
                { "id": "gpt-4o-mini", "capabilities": ["chat", "vision"], "family": "GPT-4o" }
            ]
        })
    );

    // 5. Claude/Anthropic-compatible connection inheriting baseUrl from linked providerNode
    db.upsert_provider_node(
        keys.as_ref(),
        &ProviderNodeInput {
            id: "anthropic-compatible-node".to_owned(),
            node_type: "anthropic-compatible".to_owned(),
            name: "Anthropic Node".to_owned(),
            data: json!({
                "baseUrl": format!("http://wire-ok.example:{ok_port}/v1")
            }),
            created_at: "2026-12-18T00:00:00Z".to_owned(),
            updated_at: "2026-12-18T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    db.upsert_provider_connection(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-claude-node".to_owned(),
            provider: "anthropic-compatible-node".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Claude Node Conn".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({
                "nodeId": "anthropic-compatible-node",
                "apiKey": claude_key
            }),
            created_at: "2026-12-18T00:00:00Z".to_owned(),
            updated_at: "2026-12-18T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let res_claude = router
        .clone()
        .oneshot(get_authed(
            "/api/providers/conn-claude-node/models",
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(res_claude.status(), StatusCode::OK);
    let body_claude = response_json(res_claude).await;
    assert_eq!(
        body_claude,
        json!({
            "models": [
                { "id": "claude-sonnet-4-20250514", "capabilities": ["chat", "vision"], "family": "Claude" },
                { "id": "claude-3-5-haiku-20241022", "capabilities": ["chat", "vision"], "family": "Claude" }
            ]
        })
    );

    // 6. Upstream returns empty list {"data": []} -> 200 OK with {"models": []}
    let res_empty = router
        .clone()
        .oneshot(get_authed(
            "/api/providers/conn-openai-base/models",
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(res_empty.status(), StatusCode::OK);
    assert_eq!(response_json(res_empty).await, json!({ "models": [] }));

    // 7. Upstream 401, 500 echoing secret, and invalid JSON -> 502 BadGateway without leaking secret
    for case in ["upstream-401", "upstream-500", "upstream-invalid-json"] {
        let res_err = router
            .clone()
            .oneshot(get_authed(
                "/api/providers/conn-openai-base/models",
                &cookie,
            ))
            .await
            .unwrap();
        assert_eq!(
            res_err.status(),
            StatusCode::BAD_GATEWAY,
            "expected 502 for {case}"
        );
        let bytes = to_bytes(res_err.into_body(), MAX_BODY_BYTES).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            !text.contains(openai_key),
            "response leaked API key in {case}: {text}"
        );
    }

    // Verify captured wire requests (paths and auth headers)
    let reqs = captured_reqs.lock().unwrap();
    assert_eq!(reqs.len(), 7);
    let r0 = reqs[0].to_ascii_lowercase();
    assert!(r0.starts_with("get /v1/models "));
    assert!(r0.contains(&format!(
        "authorization: bearer {}",
        openai_key.to_ascii_lowercase()
    )));

    let r1 = reqs[1].to_ascii_lowercase();
    assert!(r1.starts_with("get /v1/models "));
    assert!(!r1.contains("/models/models"));
    assert!(r1.contains(&format!(
        "authorization: bearer {}",
        openai_key.to_ascii_lowercase()
    )));

    let r2 = reqs[2].to_ascii_lowercase();
    assert!(r2.starts_with("get /v1/models "));
    assert!(r2.contains(&format!("x-api-key: {}", claude_key.to_ascii_lowercase())));
    assert!(r2.contains("anthropic-version: 2023-06-01"));
    assert!(!r2.contains("authorization:"));

    ok_handle.abort();
    trap_handle.abort();
    let _ = fs::remove_dir_all(&root);
}
