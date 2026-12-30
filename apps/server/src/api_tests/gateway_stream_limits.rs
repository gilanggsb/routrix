use std::{path::PathBuf, sync::Arc, time::Duration};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header::AUTHORIZATION},
};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};
use tower::ServiceExt;

use crate::{
    auth::CookieTransport,
    db::Database,
    keys::InMemoryKeyProvider,
    outbound::{OutboundClient, StaticDnsResolver},
    routes,
    shared::http::{ManualClock, MonitoringTracker, production_state_with_outbound},
    stream::StreamLimits,
};

use super::{
    gateway_fallback_tests::seed_fallback_fixture,
    helpers::{
        auth_config, localhost_entry, production_request, spawn_http_script_server, temp_test_dir,
    },
};

/// Sends one chat request to an upstream that answers with `events` SSE events
/// of about 1 MiB each.
async fn relay(events: usize, stream: bool, limits: StreamLimits) -> (StatusCode, Vec<u8>) {
    let event = format!(
        "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{}\"}}}}]}}\n\n",
        "a".repeat(1024 * 1024)
    );
    let payload = format!("{}data: [DONE]\n\n", event.repeat(events));
    relay_payload("text/event-stream", &payload, stream, limits).await
}

/// Sends one chat request to an upstream that answers 200 with `payload`.
async fn relay_payload(
    content_type: &str,
    payload: &str,
    stream: bool,
    limits: StreamLimits,
) -> (StatusCode, Vec<u8>) {
    let (port, _, upstream) = spawn_http_script_server(vec![format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )])
    .await;

    let (router, db, root, _) = gateway(port, limits).await;
    let raw = json!({
        "model": "openai/gpt-primary",
        "stream": stream,
        "messages": [{"role": "user", "content": "hi"}]
    })
    .to_string();
    let mut request: Request<Body> =
        production_request(Method::POST, routes::V1_CHAT_COMPLETIONS, &raw);
    request
        .headers_mut()
        .insert(AUTHORIZATION, "Bearer sk-live-wire".parse().unwrap());
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    upstream.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
    (status, body.to_vec())
}

pub(super) async fn gateway(
    port: u16,
    limits: StreamLimits,
) -> (Router, Arc<Database>, PathBuf, MonitoringTracker) {
    let root = temp_test_dir("gateway-stream-limits");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys = Arc::new(InMemoryKeyProvider::single(1, [104; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    seed_fallback_fixture(&db, keys.as_ref(), port, port).await;
    let resolver = Arc::new(StaticDnsResolver::new(
        [localhost_entry("rl.example"), localhost_entry("cl.example")]
            .into_iter()
            .map(|(host, ip)| (host.to_owned(), vec![ip]))
            .collect(),
    ));
    let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
        resolver,
        Default::default(),
        vec![port],
    ));
    let state = production_state_with_outbound(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        outbound,
        Arc::new(ManualClock::new(1_765_325_000)),
    )
    .with_stream_limits(limits);
    let monitoring = (*state.monitoring).clone();
    let router = super::super::production_router_from_state(state).layer(
        axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4315".parse::<std::net::SocketAddr>().unwrap(),
        ),
    );
    (router, db, root, monitoring)
}

#[tokio::test]
async fn relayed_stream_above_8_mib_reaches_the_client() {
    let (status, body) = relay(9, true, StreamLimits::default()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.len() > 9 * 1024 * 1024, "got {} bytes", body.len());
    assert!(body.ends_with(b"data: [DONE]\n\n"));
}

#[tokio::test]
async fn aggregated_non_stream_response_keeps_the_total_limit() {
    let (status, _) = relay(9, false, StreamLimits::default()).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn configured_event_limit_applies_to_both_response_paths() {
    let limits = StreamLimits {
        max_event_bytes: 1024,
        ..StreamLimits::default()
    };
    let (_, body) = relay(1, true, limits).await;
    let body = String::from_utf8_lossy(&body);
    assert!(body.len() < 1024, "got {} bytes", body.len());
    assert!(body.contains("\"code\":\"response_too_large\""), "{body}");
    let (status, _) = relay(1, false, limits).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn configured_total_limit_rejects_a_larger_relayed_stream() {
    let limits = StreamLimits {
        max_total_bytes: Some(1024),
        ..StreamLimits::default()
    };
    let (status, _) = relay(1, true, limits).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn upstream_error_inside_a_200_is_a_failure() {
    let error = r#"{"error":{"message":"private-detail"}}"#;
    let event = format!("data: {error}\n\ndata: [DONE]\n\n");
    for (content_type, payload) in [
        ("application/json", error),
        ("text/event-stream", event.as_str()),
    ] {
        let (status, body) =
            relay_payload(content_type, payload, false, StreamLimits::default()).await;
        let body = String::from_utf8_lossy(&body);
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{content_type}: {body}");
        assert!(!body.contains("private-detail"), "{body}");
    }
    let (_, body) = relay_payload("application/json", error, true, StreamLimits::default()).await;
    let body = String::from_utf8_lossy(&body);
    assert!(body.contains("\"code\":\"upstream_error\""), "{body}");
    assert!(!body.contains("private-detail"), "{body}");
}

#[tokio::test]
async fn null_error_field_in_a_200_is_still_a_success() {
    let payload = r#"{"error":null,"choices":[{"index":0,"message":{"role":"assistant","content":"fine"},"finish_reason":"stop"}]}"#;
    for stream in [false, true] {
        let (status, body) =
            relay_payload("application/json", payload, stream, StreamLimits::default()).await;
        let body = String::from_utf8_lossy(&body);
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("fine"), "{body}");
        assert!(!body.contains("upstream_error"), "{body}");
    }
}

/// An upstream that sends one content event and then misbehaves.
#[derive(Debug, Clone, Copy)]
enum Fault {
    Stall,
    Disconnect,
    HugeEvent,
}

async fn spawn_faulty_upstream(fault: Fault) -> (u16, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let mut held = Vec::new();
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            assert!(socket.read(&mut buf).await.unwrap() > 0);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"partial\"}}]}\n\n")
                .await
                .unwrap();
            match fault {
                Fault::Stall => held.push(socket),
                Fault::Disconnect => socket.shutdown().await.unwrap(),
                Fault::HugeEvent => {
                    let huge = format!("data: {}", "a".repeat(4096));
                    let _ = socket.write_all(huge.as_bytes()).await;
                    held.push(socket);
                }
            }
        }
    });
    (port, server)
}

#[tokio::test]
async fn faulty_upstreams_end_with_one_error_in_every_protocol() {
    let limits = StreamLimits {
        idle_timeout: Duration::from_millis(300),
        max_event_bytes: 1024,
        ..StreamLimits::default()
    };
    let chat = json!({"model":"openai/gpt-primary","stream":true,"messages":[{"role":"user","content":"hi"}]});
    let responses = json!({"model":"openai/gpt-primary","stream":true,"input":"hi"});
    let protocols = [
        (routes::V1_CHAT_COMPLETIONS, &chat, "\"error\":{"),
        ("/v1/messages", &chat, "event: error\n"),
        ("/v1/responses", &responses, "event: response.failed\n"),
    ];
    for (fault, code, status) in [
        (Fault::Stall, "idle_timeout", 504),
        (Fault::Disconnect, "upstream_disconnected", 502),
        (Fault::HugeEvent, "response_too_large", 502),
    ] {
        let (port, upstream) = spawn_faulty_upstream(fault).await;
        let (router, db, root, monitoring) = gateway(port, limits).await;
        for (path, raw, marker) in protocols {
            let mut request: Request<Body> =
                production_request(Method::POST, path, &raw.to_string());
            request
                .headers_mut()
                .insert(AUTHORIZATION, "Bearer sk-live-wire".parse().unwrap());
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            let body = timeout(
                Duration::from_secs(5),
                to_bytes(response.into_body(), 65536),
            )
            .await
            .expect("the configured limit did not reach the gateway")
            .unwrap();
            let body = String::from_utf8_lossy(&body);
            // An oversize event in the same read also discards the content before it.
            if !matches!(fault, Fault::HugeEvent) {
                assert!(body.contains("partial"), "{fault:?} {path}: {body}");
            }
            assert_eq!(body.matches(marker).count(), 1, "{fault:?} {path}: {body}");
            assert_eq!(
                body.matches(&format!("\"code\":\"{code}\"")).count(),
                1,
                "{fault:?} {path}: {body}"
            );
        }
        let details = db.list_request_details_sanitized(20).await.unwrap();
        assert_eq!(details.len(), 3);
        assert!(details.iter().all(|d| d.status == status), "{fault:?}");
        let rows = serde_json::to_value(monitoring.snapshot().recent_requests).unwrap();
        for row in rows.as_array().unwrap() {
            let terminal = row["stages"].as_array().unwrap().last().unwrap();
            assert_eq!(terminal["status"], status, "{fault:?}");
            assert_eq!(terminal["reason"], code, "{fault:?}");
        }
        assert_eq!(rows.as_array().unwrap().len(), 3);
        upstream.abort();
        db.close().await;
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Asks the two-candidate combo. The upstream never answers the first
/// `silent` connections and sends 502 on the others.
async fn ask_slow_upstream(silent: usize, stream: bool) -> (StatusCode, String, usize) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let upstream = tokio::spawn(async move {
        let mut held = Vec::new();
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            if held.len() >= silent {
                let mut request = [0; 4096];
                let _ = socket.read(&mut request).await;
                let _ = socket
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            }
            held.push(socket);
        }
    });
    let limits = StreamLimits {
        handshake_timeout: Duration::from_millis(300),
        ..Default::default()
    };
    let (router, db, root, monitoring) = gateway(port, limits).await;
    let raw = json!({
        "model": "smart",
        "stream": stream,
        "messages": [{"role": "user", "content": "hi"}]
    })
    .to_string();
    let mut request: Request<Body> =
        production_request(Method::POST, routes::V1_CHAT_COMPLETIONS, &raw);
    request
        .headers_mut()
        .insert(AUTHORIZATION, "Bearer sk-live-wire".parse().unwrap());
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let trace = serde_json::to_value(monitoring.snapshot().recent_requests).unwrap();
    let attempts = trace[0].to_string().matches("\"attempt\"").count();
    upstream.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
    (status, String::from_utf8(body.to_vec()).unwrap(), attempts)
}

#[tokio::test]
async fn candidates_that_all_time_out_end_in_504() {
    for stream in [true, false] {
        let (status, body, attempts) = ask_slow_upstream(2, stream).await;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT, "stream: {stream}");
        assert!(body.contains("upstream request timed out"), "{body}");
        assert_eq!(attempts, 2);
    }
}

#[tokio::test]
async fn a_timeout_followed_by_another_failure_stays_502() {
    let (status, body, _) = ask_slow_upstream(1, true).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(body.contains("upstream request failed"), "{body}");
}
