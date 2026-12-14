use axum::{
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};
use http_body_util::BodyExt as _;
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use crate::db::{ApiKeyInput, ProviderConnectionInput};

use super::{
    gateway_fallback_tests::seed_fallback_fixture,
    helpers::{localhost_entry, setup_outbound_db_router},
};

#[tokio::test]
async fn queued_json_and_sse_hold_admission_until_eof_or_drop() {
    use super::helpers::spawn_http_script_server;
    use tokio::time::{Duration, timeout};

    for (stream, drop_body) in [(false, false), (false, true), (true, false), (true, true)] {
        let payload = if stream {
            "data: {\"id\":\"test\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_owned()
        } else {
            json!({"id":"test","object":"chat.completion","model":"gpt-primary","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}).to_string()
        };
        let content_type = if stream {
            "text/event-stream"
        } else {
            "application/json"
        };
        let wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        );
        let (port, hits, server) = spawn_http_script_server(vec![wire.clone(), wire]).await;
        let (root, db, keys, router) = setup_outbound_db_router(
            "queued-body",
            94,
            1_765_325_000,
            "127.0.0.1:4314",
            vec![localhost_entry("rl.example"), localhost_entry("cl.example")],
            vec![port],
        )
        .await;
        seed_fallback_fixture(&db, keys.as_ref(), port, port).await;
        db.update_api_key_metadata(
            "k-pub",
            None,
            None,
            None,
            None,
            [None, None, None, None, Some(Some(1))],
        )
        .await
        .unwrap();
        let make_request = || {
            Request::builder().method(Method::POST).uri("/v1/chat/completions")
            .header(AUTHORIZATION, "Bearer sk-live-wire").header(CONTENT_TYPE, "application/json")
            .body(Body::from(json!({"model":"openai/gpt-primary","stream":stream,"messages":[{"role":"user","content":"hi"}]}).to_string())).unwrap()
        };
        let response = router.clone().oneshot(make_request()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let rejected = router.clone().oneshot(make_request()).await.unwrap();
        assert_eq!(rejected.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(hits.lock().unwrap().len(), 1);
        if drop_body {
            drop(response);
        } else {
            to_bytes(response.into_body(), 65536).await.unwrap();
        }
        let admitted = timeout(Duration::from_secs(5), async {
            loop {
                let response = router.clone().oneshot(make_request()).await.unwrap();
                if response.status() != StatusCode::TOO_MANY_REQUESTS {
                    break response;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("admission did not recover");
        assert_eq!(admitted.status(), StatusCode::OK);
        to_bytes(admitted.into_body(), 65536).await.unwrap();
        assert_eq!(hits.lock().unwrap().len(), 2);
        server.await.unwrap();
        db.close().await;
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn stream_gateway_handles_trailing_eof_frame_disconnect_499_and_non_sse_claude_stream() {
    let json_body = json!({
        "id": "chatcmpl-non-sse",
        "object": "chat.completion",
        "model": "gpt-4o",
        "choices": [{ "index": 0, "message": { "role": "assistant", "content": "plain-reply" }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 5, "completion_tokens": 3, "total_tokens": 8 }
    })
    .to_string();
    let tail_sse = "data: {\"id\":\"tail\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"tail-ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]";
    let listener1 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port1 = listener1.local_addr().unwrap().port();
    let h1 = tokio::spawn(async move {
        let responses = [
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                json_body.len(),
                json_body
            ),
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                tail_sse.len(),
                tail_sse
            ),
        ];
        for resp in responses {
            let Ok((mut sock, _)) = listener1.accept().await else {
                break;
            };
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf).await;
            let _ = sock.write_all(resp.as_bytes()).await;
            let _ = sock.shutdown().await;
        }
    });

    let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port2 = listener2.local_addr().unwrap().port();
    let (closed_tx, closed_rx) = tokio::sync::oneshot::channel::<()>();
    let h2 = tokio::spawn(async move {
        let Ok((mut sock, _)) = listener2.accept().await else {
            return;
        };
        let mut buf = [0u8; 2048];
        let _ = sock.read(&mut buf).await;
        let _ = sock
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"first\"}}\n\n")
            .await;
        let mut drain = [0u8; 64];
        while let Ok(n) = sock.read(&mut drain).await {
            if n == 0 {
                break;
            }
        }
        let _ = closed_tx.send(());
    });

    let (root, db, keys, router) = setup_outbound_db_router(
        "api-p4-edge",
        89u8,
        1_765_325_000,
        "127.0.0.1:4310",
        vec![
            localhost_entry("edge1.example"),
            localhost_entry("edge2.example"),
        ],
        vec![port1, port2],
    )
    .await;

    db.upsert_api_key(
        keys.as_ref(),
        &ApiKeyInput {
            id: "k-edge".to_owned(),
            plaintext_key: "sk-edge".to_owned(),
            name: "Edge Key".to_owned(),
            machine_id: None,
            is_active: true,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            access_restricted: false,
            access_allow: None,
        },
    )
    .await
    .unwrap();
    db.upsert_provider_connection(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-edge1".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Edge 1".to_owned(),
            email: None,
            priority: 10,
            is_active: true,
            data: json!({ "baseUrl": format!("http://edge1.example:{port1}/v1"), "apiKey": "edge1-key" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    db.upsert_provider_connection(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-edge2".to_owned(),
            provider: "claude".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Edge 2".to_owned(),
            email: None,
            priority: 10,
            is_active: true,
            data: json!({ "baseUrl": format!("http://edge2.example:{port2}/v1"), "apiKey": "edge2-key" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    // 1. /v1/messages (Claude) with stream=true against non-SSE JSON OpenAI upstream emits Claude SSE events.
    let claude_stream_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/messages")
                .header("x-api-key", "sk-edge")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "model": "openai/gpt-4o",
                        "stream": true,
                        "messages": [{ "role": "user", "content": "hi" }]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(claude_stream_res.status(), StatusCode::OK);
    let cl_text = String::from_utf8(
        to_bytes(claude_stream_res.into_body(), 1024 * 64)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(cl_text.contains("event: message_start"));
    assert!(cl_text.contains("plain-reply"));
    assert!(cl_text.contains("event: message_stop"));

    // 2. Trailing SSE frame without final blank line (`[DONE]`) is flushed via parser.finish().
    let tail_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, "Bearer sk-edge")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "model": "openai/gpt-4o",
                        "stream": true,
                        "messages": [{ "role": "user", "content": "tail" }]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tail_res.status(), StatusCode::OK);
    let tail_text = String::from_utf8(
        to_bytes(tail_res.into_body(), 1024 * 64)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(tail_text.contains("tail-ok"));
    assert!(tail_text.contains("[DONE]"));

    // 3. Downstream client drop mid-stream closes upstream socket cleanly and records 499.
    let hang_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, "Bearer sk-edge")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "model": "claude/claude-sonnet",
                        "stream": true,
                        "messages": [{ "role": "user", "content": "hang" }]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(hang_res.status(), StatusCode::OK);
    let mut hang_body = hang_res.into_body();
    let first_frame = hang_body.frame().await.unwrap().unwrap();
    assert!(!first_frame.data_ref().unwrap().is_empty());
    drop(hang_body);
    tokio::time::timeout(std::time::Duration::from_millis(500), closed_rx)
        .await
        .expect("client drop should abort upstream socket")
        .unwrap();
    let mut recorded_499 = false;
    for _ in 0..40 {
        let details = db.list_request_details_sanitized(20).await.unwrap();
        if details.iter().any(|d| d.status == 499) {
            recorded_499 = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(recorded_499);
    let exported = db.export_database(keys.as_ref()).await.unwrap();
    assert!(
        exported["requestDetails"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["status"] == 499)
    );

    h1.abort();
    h2.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
