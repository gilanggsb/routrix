//! An upstream that answers 200 with an error in the body must not end the
//! request while another candidate remains.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header::AUTHORIZATION},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::{sleep, timeout},
};
use tower::ServiceExt;

use crate::{routes, shared::http::MonitoringTracker, stream::StreamLimits};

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

/// How an upstream ends a streamed answer after its chunks.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    Close,
    /// The connection breaks in the middle of the body.
    Break,
    /// The connection stays open and silent.
    Hold,
}

#[derive(Clone)]
struct Stream {
    content_type: &'static str,
    chunks: Vec<String>,
    end: End,
}

fn sse(chunks: &[&str]) -> Stream {
    Stream {
        content_type: "text/event-stream",
        chunks: chunks.iter().map(|chunk| (*chunk).to_owned()).collect(),
        end: End::Close,
    }
}

const ROLE: &str = "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n";
const HELLO: &str =
    "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hel";
const HELLO_REST: &str = "lo\"}}]}\n\n";
const WORLD: &str = "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\" world\"}}]}\n\n";
const FINISH: &str = "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n";
const DONE: &str = "data: [DONE]\n\n";
const ERROR_EVENT: &str = "data: {\"error\":{\"message\":\"private-detail\"}}\n\n";

/// The second candidate: a Claude stream that answers normally.
fn claude_answer() -> Stream {
    sse(&[
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"model\":\"claude-sonnet\",\"usage\":{\"input_tokens\":14}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"from the second\"}}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":6}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    ])
}

struct ChunkedUpstream {
    port: u16,
    calls: Arc<AtomicUsize>,
    /// One message for every held connection the gateway closed.
    closed: mpsc::UnboundedReceiver<()>,
    server: tokio::task::JoinHandle<()>,
}

/// Answers the attempts with `streams`, in order, one chunk at a time.
async fn chunked_upstream(streams: Vec<Stream>) -> ChunkedUpstream {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let calls = Arc::new(AtomicUsize::new(0));
    let (closed_tx, closed) = mpsc::unbounded_channel();
    let counted = Arc::clone(&calls);
    let server = tokio::spawn(async move {
        for stream in streams {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 8192];
            assert!(socket.read(&mut buf).await.unwrap() > 0);
            counted.fetch_add(1, Ordering::SeqCst);
            let closed_tx = closed_tx.clone();
            tokio::spawn(async move { serve(socket, stream, closed_tx).await });
        }
    });
    ChunkedUpstream {
        port,
        calls,
        closed,
        server,
    }
}

async fn serve(mut socket: TcpStream, stream: Stream, closed: mpsc::UnboundedSender<()>) {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
        stream.content_type
    );
    let _ = socket.write_all(head.as_bytes()).await;
    for chunk in &stream.chunks {
        let framed = format!("{:x}\r\n{chunk}\r\n", chunk.len());
        let _ = socket.write_all(framed.as_bytes()).await;
        let _ = socket.flush().await;
        sleep(Duration::from_millis(30)).await;
    }
    match stream.end {
        End::Close => {
            let _ = socket.write_all(b"0\r\n\r\n").await;
            let _ = socket.shutdown().await;
        }
        End::Break => {
            let _ = socket.shutdown().await;
        }
        End::Hold => {
            let mut buf = [0u8; 64];
            while matches!(socket.read(&mut buf).await, Ok(read) if read > 0) {}
            let _ = closed.send(());
        }
    }
}

const PROTOCOLS: [&str; 3] = [routes::V1_CHAT_COMPLETIONS, "/v1/messages", "/v1/responses"];

fn stream_body(path: &str, model: &str) -> String {
    if path == "/v1/responses" {
        json!({"model": model, "stream": true, "input": "hi"}).to_string()
    } else {
        json!({"model": model, "stream": true, "messages": [{"role": "user", "content": "hi"}]})
            .to_string()
    }
}

fn stream_request(path: &str, model: &str) -> Request<Body> {
    let mut request = production_request(Method::POST, path, &stream_body(path, model));
    request
        .headers_mut()
        .insert(AUTHORIZATION, "Bearer sk-live-wire".parse().unwrap());
    request
}

struct Streamed {
    body: String,
    upstream_calls: usize,
    recorded: Vec<i64>,
    trace: Value,
}

/// Streams one request for `model` to an upstream that answers with `streams`.
async fn ask_stream(
    path: &str,
    model: &str,
    streams: Vec<Stream>,
    limits: StreamLimits,
) -> Streamed {
    let upstream = chunked_upstream(streams).await;
    let (router, db, root, monitoring) = gateway(upstream.port, limits).await;
    let response = router.oneshot(stream_request(path, model)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{path}");
    let body = timeout(
        Duration::from_secs(5),
        to_bytes(response.into_body(), usize::MAX),
    )
    .await
    .expect("the stream did not end")
    .unwrap();
    // The relay records usage after it has closed the client body.
    let mut details = Vec::new();
    for _ in 0..100 {
        details = db.list_request_details_sanitized(20).await.unwrap();
        if !details.is_empty() {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    let trace = finished_trace(&monitoring).await;
    let upstream_calls = upstream.calls.load(Ordering::SeqCst);
    upstream.server.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
    Streamed {
        body: String::from_utf8_lossy(&body).into_owned(),
        upstream_calls,
        recorded: details.iter().map(|detail| detail.status).collect(),
        trace,
    }
}

/// The finished request as Live Monitoring reports it.
async fn finished_trace(monitoring: &MonitoringTracker) -> Value {
    for _ in 0..100 {
        let recent = serde_json::to_value(monitoring.snapshot().recent_requests).unwrap();
        if let Some(trace) = recent.get(0) {
            return trace.clone();
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("the request never finished in Live Monitoring");
}

/// Fields the gateway fills from the clock differ between two runs.
fn without_clock(body: &str) -> String {
    body.split("\"created")
        .enumerate()
        .map(|(index, part)| {
            if index == 0 {
                part.to_owned()
            } else {
                part.trim_start_matches(|c: char| c != ',' && c != '}')
                    .to_owned()
            }
        })
        .collect()
}

/// The first candidate answers with `first`: every protocol must get the whole
/// answer of the second candidate and nothing of the first.
async fn assert_moves_on(first: Stream, limits: StreamLimits) {
    for path in PROTOCOLS {
        let reply = ask_stream(path, "smart", vec![first.clone(), claude_answer()], limits).await;
        assert_eq!(reply.upstream_calls, 2, "{path}: {}", reply.body);
        assert!(
            reply.body.contains("from the second"),
            "{path}: {}",
            reply.body
        );
        for leaked in ["private-detail", "chatcmpl-1", "upstream_", "\"error\":{"] {
            assert!(!reply.body.contains(leaked), "{path}: {}", reply.body);
        }
        assert_eq!(reply.recorded, [200], "{path}");
        assert_eq!(reply.trace["status"], "completed", "{path}");
        assert_eq!(
            stage_names(&reply.trace),
            [
                "received",
                "routing",
                "attempt",
                "fallback",
                "attempt",
                "first_token",
                "streaming",
                "completed"
            ],
            "{path}"
        );
        assert_eq!(reply.trace["outputTokens"], 6, "{path}");
    }
}

#[tokio::test]
async fn failed_first_stream_is_logged_as_a_retry() {
    let first = sse(&[ROLE, ERROR_EVENT, DONE]);
    let streams = vec![first, claude_answer()];
    ask_stream(PROTOCOLS[0], "smart", streams, StreamLimits::default()).await;
    let lines = crate::shared::console_log::console_log().snapshot();
    assert!(lines.iter().any(|line| {
        line.status == Some(502)
            && line.message.contains("mencoba berikutnya")
            && line.detail.as_deref() == Some("upstream reported an error in a successful response")
    }));
    assert!(lines.iter().all(|line| {
        !line.message.contains("private-detail")
            && !line
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("private-detail")
    }));
}

#[tokio::test]
async fn streams_that_all_fail_end_with_the_reason() {
    let claude_error = sse(&[
        "event: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"private-detail\"}}\n\n",
    ]);
    for path in PROTOCOLS {
        let streams = vec![sse(&[ROLE, ERROR_EVENT, DONE]), claude_error.clone()];
        let reply = ask_stream(path, "smart", streams, StreamLimits::default()).await;
        assert_eq!(reply.upstream_calls, 2, "{path}: {}", reply.body);
        assert_eq!(reply.recorded, [502], "{path}");
        assert_eq!(reply.trace["status"], "error", "{path}");
        let last = reply.trace["stages"].as_array().unwrap().last().unwrap();
        assert_eq!(last["status"], 502, "{path}");
        assert_eq!(last["reason"], "upstream_error", "{path}");
    }
}

#[tokio::test]
async fn stream_error_before_content_moves_to_the_next_candidate() {
    assert_moves_on(sse(&[ROLE, ERROR_EVENT, DONE]), StreamLimits::default()).await;
}

#[tokio::test]
async fn stream_that_ends_before_content_moves_to_the_next_candidate() {
    for end in [End::Close, End::Break] {
        let mut first = sse(&[ROLE]);
        first.end = end;
        assert_moves_on(first, StreamLimits::default()).await;
    }
    let mut empty = sse(&[]);
    empty.end = End::Close;
    assert_moves_on(empty, StreamLimits::default()).await;
}

#[tokio::test]
async fn json_body_with_an_error_for_a_stream_request_moves_to_the_next_candidate() {
    for body in [ERROR_JSON, "<html>not json</html>"] {
        let mut first = sse(&[&body[..7], &body[7..]]);
        first.content_type = "application/json";
        assert_moves_on(first, StreamLimits::default()).await;
    }
}

/// The first candidate answers with `first`: the client must get what it gets
/// from that candidate alone, and the second one is never called.
async fn assert_relayed(first: Stream, limits: StreamLimits, expected: &str) {
    for path in PROTOCOLS {
        let held = ask_stream(path, "smart", vec![first.clone()], limits).await;
        // A model with one candidate is relayed without the hold.
        let direct = ask_stream(path, "openai/gpt-primary", vec![first.clone()], limits).await;
        assert_eq!(held.upstream_calls, 1, "{path}: {}", held.body);
        assert_eq!(
            without_clock(&held.body),
            without_clock(&direct.body),
            "{path}"
        );
        assert_eq!(held.recorded, direct.recorded, "{path}");
        assert!(held.body.contains(expected), "{path}: {}", held.body);
    }
}

#[tokio::test]
async fn split_successful_stream_is_relayed_unchanged() {
    let chunks = [ROLE, HELLO, HELLO_REST, WORLD, FINISH, DONE];
    assert_relayed(sse(&chunks), StreamLimits::default(), "world").await;
    let reply = ask_stream(
        routes::V1_CHAT_COMPLETIONS,
        "smart",
        vec![sse(&chunks)],
        StreamLimits::default(),
    )
    .await;
    assert_eq!(reply.body, chunks.concat());
}

#[tokio::test]
async fn stream_with_an_answer_stays_on_the_first_candidate() {
    let limits = StreamLimits::default();
    // Error after the first content: the usual error frame.
    assert_relayed(sse(&[ROLE, WORLD, ERROR_EVENT]), limits, "world").await;
    // Content and error in one chunk.
    assert_relayed(sse(&[&format!("{WORLD}{ERROR_EVENT}")]), limits, "world").await;
    // A normal finish without content is not an error.
    assert_relayed(sse(&[ROLE, FINISH, DONE]), limits, "data: ").await;
    // A tool call without text.
    let tool = "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"look_up\",\"arguments\":\"{}\"}}]}}]}\n\n";
    // Only same-format clients see the call itself while streaming.
    assert_relayed(sse(&[ROLE, tool, ERROR_EVENT]), limits, "data: ").await;
    // A JSON answer to a stream request.
    let json = r#"{"id":"chatcmpl-1","choices":[{"index":0,"message":{"role":"assistant","content":"fine"},"finish_reason":"stop"}]}"#;
    let mut body = sse(&[&json[..9], &json[9..]]);
    body.content_type = "application/json";
    assert_relayed(body, limits, "fine").await;
}

#[tokio::test]
async fn hold_limits_relay_the_first_stream() {
    // Time limit: nothing decides the stream before the upstream goes idle.
    let slow = StreamLimits {
        first_content_timeout: Duration::from_millis(100),
        idle_timeout: Duration::from_millis(400),
        ..StreamLimits::default()
    };
    let mut stalled = sse(&[ROLE]);
    stalled.end = End::Hold;
    assert_relayed(stalled, slow, "idle_timeout").await;
    // Size limit: events without content fill the buffer.
    let small = StreamLimits {
        max_event_bytes: 512,
        ..StreamLimits::default()
    };
    let mut chunks = vec![ROLE; 8];
    assert!(chunks.concat().len() > small.max_event_bytes);
    chunks.push(ERROR_EVENT);
    assert_relayed(sse(&chunks), small, "data: ").await;
}

#[tokio::test]
async fn client_close_during_the_hold_closes_the_upstream() {
    let mut stalled = sse(&[ROLE]);
    stalled.end = End::Hold;
    let mut upstream = chunked_upstream(vec![stalled]).await;
    let (router, db, root, monitoring) = gateway(upstream.port, StreamLimits::default()).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let request = stream_request(routes::V1_CHAT_COMPLETIONS, "smart");
    let body = stream_body(routes::V1_CHAT_COMPLETIONS, "smart");
    let mut raw = format!(
        "POST {} HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\n",
        routes::V1_CHAT_COMPLETIONS,
        body.len()
    );
    for (name, value) in request.headers() {
        raw.push_str(&format!("{name}: {}\r\n", value.to_str().unwrap()));
    }
    raw.push_str("\r\n");
    raw.push_str(&body);
    let mut client = TcpStream::connect(address).await.unwrap();
    client.write_all(raw.as_bytes()).await.unwrap();

    let mut buf = [0u8; 64];
    let early = timeout(Duration::from_millis(500), client.read(&mut buf)).await;
    assert!(early.is_err(), "the response started before the content");
    drop(client);
    timeout(Duration::from_secs(5), upstream.closed.recv())
        .await
        .expect("the upstream connection stayed open");
    assert_eq!(upstream.calls.load(Ordering::SeqCst), 1);
    assert_eq!(finished_trace(&monitoring).await["status"], "cancelled");

    server.abort();
    upstream.server.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
