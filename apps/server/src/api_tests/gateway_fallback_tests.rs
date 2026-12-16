use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE},
    },
};
use serde_json::json;
use tower::ServiceExt;

use crate::db::{ApiKeyInput, ComboInput, ProviderConnectionInput};

use super::{
    gateway_fallback_checks::{
        send_v1_chat, verify_exhausted_mappings, verify_usage_and_legacy_ssrf,
    },
    helpers::{localhost_entry, response_json, setup_outbound_db_router, spawn_http_script_server},
};

#[tokio::test]
async fn upstream_401_402_triggers_fallback_and_never_emits_local_401() {
    let err_401_body = json!({
        "error": {
            "message": "Incorrect API key provided: sk-upstream-leak-xyz",
            "type": "invalid_api_key",
            "api_key": "rl-secret-inline"
        }
    })
    .to_string();
    let (rl_port, rl_hits, rl_handle) = spawn_http_script_server(vec![
        format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nSet-Cookie: upstream-401=rl-secret-cookie\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            err_401_body.len(),
            err_401_body
        ),
        "HTTP/1.1 402 Payment Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_owned(),
        "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_owned(),
        "HTTP/1.1 401 Unauthorized\r\nSet-Cookie: upstream-401=rl-secret-cookie\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_owned(),
        "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
        "HTTP/1.1 402 Payment Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_owned(),
        "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_owned(),
        "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
        "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
        "HTTP/1.1 422 Unprocessable Entity\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_owned(),
    ])
    .await;

    let claude_json_body = json!({
        "id": "msg_claude_1",
        "type": "message",
        "role": "assistant",
        "model": "claude-sonnet",
        "stop_reason": "end_turn",
        "content": [{ "type": "text", "text": "Hello from Claude fallback!" }],
        "usage": { "input_tokens": 14, "output_tokens": 6 }
    })
    .to_string();
    let claude_sse_body = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_s9\",\"model\":\"claude-sonnet\",\"usage\":{\"input_tokens\":8,\"output_tokens\":0}}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"streamed\"}}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n"
    );
    let claude_json_response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: upstream=secret-cookie\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        claude_json_body.len(),
        claude_json_body
    );
    let claude_sse_response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        claude_sse_body.len(),
        claude_sse_body
    );
    let (cl_port, cl_captured, cl_handle) = spawn_http_script_server(vec![
        claude_json_response.clone(),
        claude_json_response.clone(),
        claude_json_response.clone(),
        claude_json_response,
        claude_sse_response.clone(),
        claude_sse_response,
    ])
    .await;

    let (root, db, keys, router) = setup_outbound_db_router(
        "api-p4-exec",
        88u8,
        1_765_324_800,
        "127.0.0.1:4300",
        vec![localhost_entry("rl.example"), localhost_entry("cl.example")],
        vec![rl_port, cl_port],
    )
    .await;

    seed_fallback_fixture(&db, keys.as_ref(), rl_port, cl_port).await;

    // A. OpenAI JSON combo requests fall back from upstream 401, 402, 403, and 500 to Claude.
    for (idx, prompt) in [
        "Hi Claude after 401",
        "Hi Claude after 402",
        "Hi Claude after 403",
        "Hi Claude after 500",
    ]
    .iter()
    .enumerate()
    {
        let chat_res = send_v1_chat(&router, "smart", prompt).await;
        assert_eq!(chat_res.status(), StatusCode::OK);
        let chat_json = response_json(chat_res).await;
        assert_eq!(
            chat_json["choices"][0]["message"]["content"],
            "Hello from Claude fallback!"
        );
        assert_eq!(chat_json["usage"]["prompt_tokens"], 14);
        assert_eq!(chat_json["usage"]["completion_tokens"], 6);
        assert_eq!(rl_hits.lock().unwrap().len(), idx + 1);
        assert!(
            cl_captured.lock().unwrap()[idx]
                .to_ascii_lowercase()
                .contains("x-api-key: cl-secret")
        );
    }

    // Console log: request cycle lines carry request_id/status and never leak secrets.
    let lines = crate::shared::console_log::console_log().snapshot();
    assert!(
        lines.iter().any(|e| e.request_id.is_some()
            && e.status == Some(401)
            && e.message.contains("mencoba berikutnya")),
        "fallback line for upstream 401"
    );
    assert!(
        lines.iter().any(|e| e.request_id.is_some()
            && e.status == Some(200)
            && e.message.starts_with("200 ")),
        "completion line with request_id and status"
    );
    for entry in &lines {
        for secret in [
            "sk-live-wire",
            "sk-upstream-leak-xyz",
            "rl-secret-inline",
            "cl-secret",
            "rl-secret-cookie",
            "Hi Claude after",
        ] {
            assert!(
                !entry.message.contains(secret),
                "console log leaked {secret}: {}",
                entry.message
            );
        }
    }

    // B & C. Streaming SSE and forced SSE -> JSON aggregation.
    verify_sse_and_forced_json(&router).await;

    // D, E, F. Exhausted status mappings, usage accounting, scrubbed details, legacy URL SSRF.
    verify_exhausted_mappings(&router, &rl_hits, &cl_captured).await;
    verify_usage_and_legacy_ssrf(&router, &db, keys.as_ref()).await;

    rl_handle.abort();
    cl_handle.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

pub(super) async fn seed_fallback_fixture(
    db: &crate::db::Database,
    keys: &dyn crate::keys::ExternalKeyProvider,
    rl_port: u16,
    cl_port: u16,
) {
    db.upsert_api_key(
        keys,
        &ApiKeyInput {
            id: "k-pub".to_owned(),
            plaintext_key: "sk-live-wire".to_owned(),
            name: "Wire Key".to_owned(),
            machine_id: None,
            is_active: true,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            access_restricted: false,
            access_allow: None,
        },
    )
    .await
    .unwrap();
    db.upsert_combo(&ComboInput {
        id: "combo-main".to_owned(),
        name: "smart".to_owned(),
        kind: "fallback".to_owned(),
        models: json!(["openai/gpt-primary", "claude/claude-sonnet"]),
        created_at: "2026-12-10T00:00:00Z".to_owned(),
        updated_at: "2026-12-10T00:00:00Z".to_owned(),
    })
    .await
    .unwrap();
    db.upsert_provider_connection(
        keys,
        &ProviderConnectionInput {
            id: "conn-rl".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "RL".to_owned(),
            email: None,
            priority: 20,
            is_active: true,
            data: json!({ "baseUrl": format!("http://rl.example:{rl_port}/v1"), "apiKey": "rl-secret" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    db.upsert_provider_connection(
        keys,
        &ProviderConnectionInput {
            id: "conn-cl".to_owned(),
            provider: "claude".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "CL".to_owned(),
            email: None,
            priority: 10,
            is_active: true,
            data: json!({ "baseUrl": format!("http://cl.example:{cl_port}/v1"), "apiKey": "cl-secret" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
}

async fn verify_sse_and_forced_json(router: &Router) {
    let sse_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, "Bearer sk-live-wire")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "model": "claude/claude-sonnet",
                        "stream": true,
                        "messages": [{ "role": "user", "content": "Stream please" }]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_res.status(), StatusCode::OK);
    let sse_bytes = to_bytes(sse_res.into_body(), 1024 * 128).await.unwrap();
    let sse_text = String::from_utf8(sse_bytes.to_vec()).unwrap();
    assert!(sse_text.contains("streamed"));
    assert!(sse_text.contains("[DONE]"));

    let forced_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, "Bearer sk-live-wire")
                .header(ACCEPT, "application/json")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "model": "claude/claude-sonnet",
                        "messages": [{ "role": "user", "content": "JSON only" }]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forced_res.status(), StatusCode::OK);
    let forced_json = response_json(forced_res).await;
    assert_eq!(forced_json["choices"][0]["message"]["content"], "streamed");
}
