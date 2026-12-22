//! An upstream that answers 200 with an error in the body must not end the
//! request while another candidate remains.

use axum::{
    body::to_bytes,
    http::{StatusCode, header::AUTHORIZATION},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{routes, stream::StreamLimits};

use super::{
    gateway_stream_limits::gateway,
    helpers::{production_request, spawn_http_script_server},
};

const ERROR_JSON: &str = r#"{"error":{"message":"private-detail"}}"#;
const CLAUDE_JSON: &str = r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-sonnet","stop_reason":"end_turn","content":[{"type":"text","text":"from the second"}],"usage":{"input_tokens":14,"output_tokens":6}}"#;

fn http_200(content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

struct Reply {
    status: StatusCode,
    body: String,
    upstream_calls: usize,
    /// Upstream status of every request detail in Usage.
    recorded: Vec<i64>,
    /// The finished request as Live Monitoring reports it.
    trace: Value,
}

/// Sends one request for the combo `smart` (OpenAI first, then Claude). The
/// upstream answers the attempts with `responses`, in order.
async fn ask(responses: Vec<String>, stream: bool) -> Reply {
    let (port, calls, upstream) = spawn_http_script_server(responses).await;
    let (router, db, root, monitoring) = gateway(port, StreamLimits::default()).await;
    let raw = json!({
        "model": "smart",
        "stream": stream,
        "messages": [{"role": "user", "content": "hi"}]
    })
    .to_string();
    let mut request =
        production_request(axum::http::Method::POST, routes::V1_CHAT_COMPLETIONS, &raw);
    request
        .headers_mut()
        .insert(AUTHORIZATION, "Bearer sk-live-wire".parse().unwrap());
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    upstream.abort();
    let details = db.list_request_details_sanitized(20).await.unwrap();
    let trace = serde_json::to_value(monitoring.snapshot().recent_requests).unwrap()[0].take();
    let upstream_calls = calls.lock().unwrap().len();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
    Reply {
        status,
        body: String::from_utf8_lossy(&body).into_owned(),
        upstream_calls,
        recorded: details.iter().map(|detail| detail.status).collect(),
        trace,
    }
}

fn stage_names(trace: &Value) -> Vec<&str> {
    let stages = trace["stages"].as_array().unwrap();
    stages.iter().filter_map(|s| s["stage"].as_str()).collect()
}

#[tokio::test]
async fn non_stream_error_in_a_200_moves_to_the_next_candidate() {
    let error_event = format!("data: {ERROR_JSON}\n\ndata: [DONE]\n\n");
    for first in [
        http_200("application/json", ERROR_JSON),
        http_200("text/event-stream", &error_event),
        http_200("application/json", "<html>not json</html>"),
    ] {
        let reply = ask(
            vec![first.clone(), http_200("application/json", CLAUDE_JSON)],
            false,
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{first}: {}", reply.body);
        assert!(reply.body.contains("from the second"), "{}", reply.body);
        assert!(!reply.body.contains("private-detail"), "{}", reply.body);
        assert_eq!(reply.upstream_calls, 2);
        assert_eq!(reply.recorded, [200]);
        assert_eq!(reply.trace["status"], "completed");
        assert_eq!(
            stage_names(&reply.trace)[..5],
            ["received", "routing", "attempt", "fallback", "attempt"]
        );
    }
}

#[tokio::test]
async fn non_stream_errors_from_every_candidate_end_in_502() {
    let error = http_200("application/json", ERROR_JSON);
    let reply = ask(vec![error.clone(), error], false).await;
    assert_eq!(reply.status, StatusCode::BAD_GATEWAY);
    assert!(!reply.body.contains("private-detail"), "{}", reply.body);
    assert_eq!(reply.upstream_calls, 2);
    assert!(reply.recorded.is_empty());
    assert_eq!(reply.trace["status"], "error");
}
