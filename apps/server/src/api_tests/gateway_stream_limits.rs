use std::sync::Arc;

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header::AUTHORIZATION},
};
use serde_json::json;
use tower::ServiceExt;

use crate::{
    auth::CookieTransport,
    db::Database,
    keys::InMemoryKeyProvider,
    outbound::{OutboundClient, StaticDnsResolver},
    routes,
    shared::http::{ManualClock, production_state_with_outbound},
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
    let (port, _, upstream) = spawn_http_script_server(vec![format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )])
    .await;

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
    let router = super::super::production_router_from_state(state).layer(
        axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4315".parse::<std::net::SocketAddr>().unwrap(),
        ),
    );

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
    assert!(body.is_empty(), "got {} bytes", body.len());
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
