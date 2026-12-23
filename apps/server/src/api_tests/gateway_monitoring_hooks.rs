mod streaming;

use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header::AUTHORIZATION},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{
    auth::CookieTransport,
    db::Database,
    keys::InMemoryKeyProvider,
    outbound::{OutboundClient, StaticDnsResolver},
    routes,
    shared::http::{ManualClock, MonitoringTracker, production_state_with_outbound},
};

use super::{
    gateway_fallback_tests::seed_fallback_fixture,
    helpers::{
        auth_config, localhost_entry, production_request, spawn_http_script_server, temp_test_dir,
    },
};

const PROMPT: &str = "private café prompt marker";
const MODEL: &str = "openai/gpt-primary";
const WIRE_KEY: &str = "sk-live-wire"; // Existing synthetic fallback fixture key.
async fn fixture(
    ports: [u16; 2],
) -> (
    Router,
    Arc<MonitoringTracker>,
    Arc<Database>,
    std::path::PathBuf,
) {
    let root = temp_test_dir("gateway-monitoring");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys = Arc::new(InMemoryKeyProvider::single(1, [103; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    seed_fallback_fixture(&db, keys.as_ref(), ports[0], ports[1]).await;
    let resolver = Arc::new(StaticDnsResolver::new(
        [localhost_entry("rl.example"), localhost_entry("cl.example")]
            .into_iter()
            .map(|(host, ip)| (host.to_owned(), vec![ip]))
            .collect(),
    ));
    let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
        resolver,
        Default::default(),
        ports.to_vec(),
    ));
    let state = production_state_with_outbound(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        outbound,
        Arc::new(ManualClock::new(1_765_325_000)),
    );
    let monitoring = state.monitoring.clone();
    let router = super::super::production_router_from_state(state).layer(
        axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4314".parse::<std::net::SocketAddr>().unwrap(),
        ),
    );
    (router, monitoring, db, root)
}

fn request(model: &str, stream: bool) -> (Request<Body>, usize, usize) {
    let raw = format!(
        "  {}\n  ",
        json!({"model":model,"stream":stream,"messages":[{"role":"user","content":PROMPT}]})
    );
    let mut request = production_request(Method::POST, routes::V1_CHAT_COMPLETIONS, &raw);
    let headers = request.headers_mut();
    headers.insert(AUTHORIZATION, format!("Bearer {WIRE_KEY}").parse().unwrap());
    headers.insert(
        "user-agent",
        "curl/8.0 (private UA marker)".parse().unwrap(),
    );
    headers.insert("x-private-test", "private header marker".parse().unwrap());
    let header_bytes = headers
        .iter()
        .map(|(name, value)| name.as_str().len() + value.as_bytes().len())
        .sum();
    (request, raw.len(), header_bytes)
}

fn snapshot(monitoring: &MonitoringTracker) -> Value {
    let snapshot = serde_json::to_value(monitoring.snapshot()).unwrap();
    let serialized = snapshot.to_string();
    for forbidden in [
        PROMPT,
        WIRE_KEY,
        MODEL,
        "private UA marker",
        "private header marker",
        "private reply marker",
        "private upstream rejection",
        "rl-secret",
        "cl-secret",
        "authorization",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "monitoring leaked a fixture marker"
        );
    }
    snapshot
}

fn stages(request: &Value) -> Vec<&str> {
    request["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|stage| stage["stage"].as_str().unwrap())
        .collect()
}

fn wire(status: &str, content_type: &str, payload: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
}

#[tokio::test]
async fn gateway_monitoring_hooks_fallback_and_ingress() {
    let rejection = |status| {
        wire(
            status,
            "application/json",
            r#"{"error":"private upstream rejection"}"#,
        )
    };
    let (primary, primary_hits, primary_task) = spawn_http_script_server(vec![
        rejection("401 Unauthorized"),
        rejection("429 Too Many Requests"),
        rejection("401 Unauthorized"),
    ])
    .await;
    let ok = wire(
        "200 OK",
        "application/json",
        r#"{"type":"message","role":"assistant","content":[{"type":"text","text":"private reply marker"}],"usage":{"input_tokens":9,"output_tokens":3}}"#,
    );
    let (secondary, secondary_hits, secondary_task) =
        spawn_http_script_server(vec![ok.clone(), ok.clone(), ok]).await;
    let (router, monitoring, db, root) = fixture([primary, secondary]).await;
    for (idx, status) in [401, 429].into_iter().enumerate() {
        let (req, body_bytes, header_bytes) = request("smart", false);
        let response = router.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            body["choices"][0]["message"]["content"],
            "private reply marker"
        );
        let snap = snapshot(&monitoring);
        assert_eq!(snap["activeRequests"], json!([]));
        let recent = snap["recentRequests"].as_array().unwrap();
        assert_eq!(
            recent.len(),
            idx + 1,
            "exactly one observation per request across fallback"
        );
        let entry = &recent[idx];
        assert_eq!(
            stages(entry),
            [
                "received",
                "routing",
                "attempt",
                "fallback",
                "attempt",
                "completed"
            ]
        );
        assert_eq!(entry["stages"][2]["provider"], "openai");
        assert_eq!(
            entry["stages"][2]["warning"],
            json!({"upstreamStatus":status})
        );
        assert_eq!(
            entry["stages"][3]["reason"],
            json!({"upstreamStatus":status})
        );
        assert_eq!(entry["provider"], "claude");
        assert_eq!(entry["apiKeyLabel"], "Wire Key");
        assert_eq!(entry["clientHint"], "curl");
        assert_eq!(entry["requestBodyBytes"], body_bytes);
        assert_eq!(entry["requestHeaderBytes"], header_bytes);
        assert_eq!(entry["responseBytes"], bytes.len());
        assert_eq!(entry["outputTokens"], 3);
        assert!(entry["tokensPerSecond"].is_null());
        assert_eq!(
            entry["contextBreakdown"]["input"],
            PROMPT.chars().count() / 4
        );
        assert_eq!(entry["agentLoop"]["level"], ["normal", "warn"][idx]);
    }
    let response = router.oneshot(request("smart", true).0).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("data: [DONE]"));
    let snap = snapshot(&monitoring);
    assert_eq!(snap["activeRequests"], json!([]));
    let entry = &snap["recentRequests"][2];
    assert_eq!(
        stages(entry),
        [
            "received",
            "routing",
            "attempt",
            "fallback",
            "attempt",
            "first_token",
            "streaming",
            "completed"
        ]
    );
    assert!(entry["ttftMs"].as_u64().is_some());
    assert_eq!(entry["outputTokens"], 3);
    assert_eq!(
        entry["tokensPerSecond"],
        Value::Null,
        "buffered JSON does not expose generation timing"
    );
    assert_eq!(primary_hits.lock().unwrap().len(), 3);
    assert_eq!(secondary_hits.lock().unwrap().len(), 3);
    primary_task.await.unwrap();
    secondary_task.await.unwrap();
    db.close().await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn gateway_monitoring_hooks_context_window_follows_the_resolved_model() {
    let limited = wire("429 Too Many Requests", "application/json", "{}");
    let ok = wire(
        "200 OK",
        "application/json",
        r#"{"type":"message","role":"assistant","content":[{"type":"text","text":"ok"}],"usage":{"input_tokens":9,"output_tokens":3}}"#,
    );
    let (primary, _, primary_task) = spawn_http_script_server(vec![limited]).await;
    let (secondary, _, secondary_task) = spawn_http_script_server(vec![ok]).await;
    let (router, monitoring, db, root) = fixture([primary, secondary]).await;
    let windows = [("gpt-primary", 64_000), ("claude-sonnet", 1_000_000)];
    db.save_context_windows(&windows.map(|(name, size)| (name.to_owned(), size)).into())
        .await
        .unwrap();

    let response = router.oneshot(request("smart", false).0).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let entry = &snapshot(&monitoring)["recentRequests"][0];
    assert_eq!(entry["model"], "claude-sonnet");
    assert_eq!(entry["contextBreakdown"]["contextWindowMax"], 1_000_000);

    primary_task.abort();
    secondary_task.abort();
    db.close().await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn gateway_monitoring_hooks_terminal_error_uses_no_untrusted_names() {
    let (router, monitoring, db, root) = fixture([1, 1]).await;
    let (mut req, _, _) = request("absent-provider/absent-model", false);
    req.headers_mut()
        .insert("user-agent", "private-ua-product/1".parse().unwrap());
    let response = router.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    let snap = snapshot(&monitoring);
    assert_eq!(snap["activeRequests"], json!([]));
    let entry = &snap["recentRequests"][0];
    assert_eq!(stages(entry), ["received", "routing", "error"]);
    assert_eq!(entry["status"], "error");
    assert!(!snap.to_string().contains("absent-provider/absent-model"));
    assert!(!snap.to_string().contains("private-ua-product"));
    assert!(entry["model"].is_null());
    assert!(entry["provider"].is_null());
    assert!(entry["clientHint"].is_null());
    assert!(entry["outputTokens"].is_null());
    assert_eq!(entry["responseBytes"], bytes.len());
    db.close().await;
    std::fs::remove_dir_all(root).unwrap();
}
