use std::time::Duration;

use axum::{
    body::{Body, to_bytes},
    http::{Method, StatusCode},
};
use http_body_util::BodyExt as _;
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::oneshot,
    time::{sleep, timeout},
};
use tower::ServiceExt;

use crate::{
    routes,
    shared::http::monitoring::{MAX_ACTIVE_REQUESTS, MonitoringRequest},
};

use super::super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, login, spawn_http_script_server,
};
use super::{MODEL, PROMPT, fixture, request, snapshot, stages, wire};

const ROLE: &str =
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n";
const CONTENT: &str =
    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"private reply marker\"}}]}\n\n";
const USAGE: &str = "data: {\"choices\":[],\"usage\":{\"completion_tokens\":7}}\n\n";
const DONE: &str = "data: [DONE]\n\n";

#[tokio::test]
async fn gateway_monitoring_hooks_stream_progress_and_disconnect() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (content_tx, content_rx) = oneshot::channel();
    let (usage_tx, usage_rx) = oneshot::channel();
    let upstream = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 4096];
        assert!(socket.read(&mut buf).await.unwrap() > 0);
        socket
            .write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n{ROLE}")
                    .as_bytes(),
            )
            .await
            .unwrap();
        content_rx.await.unwrap();
        socket.write_all(CONTENT.as_bytes()).await.unwrap();
        usage_rx.await.unwrap();
        socket.write_all(USAGE.as_bytes()).await.unwrap();
        assert_eq!(socket.read(&mut buf).await.unwrap(), 0);
    });
    let (router, monitoring, db, root) = fixture([port, port]).await;
    let response = router.oneshot(request(MODEL, true).0).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let mut bytes = next_frame_len(&mut body).await;
    let initial = snapshot(&monitoring);
    let active = initial["activeRequests"].as_array().unwrap();
    assert_eq!(active.len(), 1);
    assert!(active[0]["ttftMs"].is_null());
    assert!(active[0]["outputTokens"].is_null());
    assert!(!stages(&active[0]).contains(&"first_token"));
    // The upstream stays silent, as while reasoning, then sends everything at once.
    sleep(Duration::from_millis(200)).await;
    content_tx.send(()).unwrap();
    bytes += next_frame_len(&mut body).await;
    usage_tx.send(()).unwrap();
    bytes += next_frame_len(&mut body).await;
    let live = snapshot(&monitoring);
    let entry = &live["activeRequests"][0];
    assert_eq!(
        stages(entry),
        ["received", "routing", "attempt", "first_token", "streaming"]
    );
    assert!(entry["ttftMs"].as_u64().unwrap() >= 10);
    let started_ms = entry["startedAtMs"].as_u64().expect("start time");
    let running_ms = live["serverTimeMs"].as_u64().unwrap() - started_ms;
    assert!((200..5_000).contains(&running_ms), "{running_ms}");
    assert_eq!(entry["responseBytes"], bytes);
    assert_eq!(entry["responseChunks"], 3);
    assert_eq!(entry["outputTokens"], 7);
    // 7 tokens over at least 200 ms, silent time included.
    let rate = entry["tokensPerSecond"].as_f64().unwrap();
    assert!(rate > 0.0 && rate <= 35.0, "unexpected rate {rate}");
    drop(body);
    timeout(Duration::from_secs(5), upstream)
        .await
        .unwrap()
        .unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            let snap = snapshot(&monitoring);
            if snap["activeRequests"] == json!([]) {
                assert_eq!(snap["recentRequests"][0]["status"], "cancelled");
                assert_eq!(snap["recentRequests"][0]["responseBytes"], bytes);
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    db.close().await;
    std::fs::remove_dir_all(root).unwrap();
}

async fn next_frame_len(body: &mut Body) -> usize {
    timeout(Duration::from_secs(5), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap()
        .len()
}

#[tokio::test]
async fn gateway_monitoring_hooks_anonymous_and_saturation() {
    let sse = wire(
        "200 OK",
        "text/event-stream",
        &format!("{ROLE}{CONTENT}{DONE}"),
    );
    let (port, hits, task) = spawn_http_script_server(vec![sse.clone(), sse]).await;
    let (router, monitoring, db, root) = fixture([port, port]).await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    let dashboard = || {
        authed_request(
            Method::POST,
            routes::DASHBOARD_CHAT_COMPLETIONS,
            &cookie,
            &csrf,
            &json!({"model":MODEL,"stream":true,"messages":[{"role":"user","content":PROMPT}]})
                .to_string(),
        )
    };
    let response = router.clone().oneshot(dashboard()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    let before = snapshot(&monitoring);
    assert_eq!(before["recentRequests"][0]["apiKeyLabel"], "anonymous");
    assert_eq!(before["recentRequests"][0]["status"], "completed");
    assert_eq!(before["recentRequests"][0]["responseBytes"], bytes.len());
    assert_eq!(before["recentRequests"][0]["responseChunks"], 3);
    assert!(before["recentRequests"][0]["outputTokens"].is_null());
    assert!(before["recentRequests"][0]["tokensPerSecond"].is_null());
    let held: Vec<_> = (0..MAX_ACTIVE_REQUESTS)
        .map(|_| monitoring.begin(MonitoringRequest::default()))
        .collect();
    let response = router.oneshot(dashboard()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(to_bytes(response.into_body(), 65536).await.unwrap(), bytes);
    let after = snapshot(&monitoring);
    assert_eq!(after["recentRequests"], before["recentRequests"]);
    assert_eq!(
        after["activeRequests"].as_array().unwrap().len(),
        MAX_ACTIVE_REQUESTS
    );
    drop(held);
    assert_eq!(hits.lock().unwrap().len(), 2);
    task.await.unwrap();
    db.close().await;
    std::fs::remove_dir_all(root).unwrap();
}
