use std::{
    fs,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use axum::{
    Router,
    extract::connect_info::MockConnectInfo,
    http::{
        Method, StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE, SET_COOKIE},
    },
    response::Response,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, login, production_request,
    production_test_router, temp_test_dir,
};
use crate::{
    api::production_router_from_state,
    auth::{CookieTransport, MIN_SESSION_LIFETIME_SECS},
    db::Database,
    shared::http::{
        ManualClock, ProductionState,
        monitoring::{
            ApiKeyLabel, IngressMetadata, MAX_BUCKETS, MonitoringRequest, RequestOutcome,
        },
        state::production_state_with_persistence,
    },
};

const STREAM: &str = "/api/monitoring/stream";
const NOW: u64 = 1_735_689_600;

#[tokio::test]
async fn missing_and_expired_sessions_are_denied() {
    let clock = Arc::new(ManualClock::new(NOW));
    let router = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        clock.clone(),
        "127.0.0.1:1234",
    );
    let denied = router
        .clone()
        .oneshot(production_request(Method::GET, STREAM, ""))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert!(!denied.headers().contains_key(SET_COOKIE));

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    clock.set(NOW + MIN_SESSION_LIFETIME_SECS + 1);
    let expired = router
        .oneshot(authed_request(Method::GET, STREAM, &cookie, "", ""))
        .await
        .unwrap();
    assert_eq!(expired.status(), StatusCode::UNAUTHORIZED);
    let cleared = expired.headers().get(SET_COOKIE).unwrap().to_str().unwrap();
    assert!(cleared.starts_with(&format!("{}=;", cookie.split_once('=').unwrap().0)));
    assert!(cleared.contains("Max-Age=0"));
}

#[tokio::test]
async fn authenticated_monitoring_stream_has_initial_schema() {
    let root = temp_test_dir("monitoring-health");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let db_bytes = fs::metadata(db.db_path()).unwrap().len();
    let mut state = stream_state(Some(db.clone()));
    state.monitoring_started -= Duration::from_secs(3);
    let router = router_for(&state);
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let active = start_private_request(&state);
    let recent = start_private_request(&state);
    recent.complete(RequestOutcome::Completed);
    let mut response = open(&router, &cookie).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(CONTENT_TYPE).unwrap(),
        "text/event-stream; charset=utf-8"
    );
    assert_eq!(response.headers().get(CACHE_CONTROL).unwrap(), "no-cache");
    let (frame, snapshot) = next_snapshot(&mut response).await;
    assert!(!frame.contains("sk-monitoring-marker"));
    assert!(!frame.contains("private monitoring prompt"));
    assert!(!frame.contains("private monitoring tool"));
    assert!(!frame.contains("authorization"));
    for key in [
        "serverTimeMs",
        "windowBuckets",
        "modelBuckets",
        "activeRequests",
        "recentRequests",
        "metrics",
        "health",
    ] {
        assert!(snapshot.get(key).is_some(), "missing {key}");
    }
    assert!(snapshot["serverTimeMs"].as_u64().unwrap() >= NOW * 1000);
    let buckets = snapshot["windowBuckets"].as_array().unwrap();
    assert_eq!(buckets.len(), MAX_BUCKETS);
    assert!(buckets.iter().any(|peak| peak == 2));
    let model_buckets = snapshot["modelBuckets"].as_array().unwrap();
    assert!(
        model_buckets
            .iter()
            .any(|series| series["model"] == "gpt-4")
    );
    assert_eq!(snapshot["activeRequests"][0]["model"], "gpt-4");
    assert_eq!(snapshot["activeRequests"][0]["status"], "active");
    assert_eq!(snapshot["recentRequests"][0]["status"], "completed");
    let metrics = &snapshot["metrics"];
    assert_eq!(metrics["activeRequests"], 1);
    assert_eq!(metrics["activeStreams"], 1);
    assert!(metrics["medianTtftMs"].is_number());
    assert_eq!(metrics["outputTokensPerSecond"], 50.0);
    assert_eq!(metrics["fallbacks"], 1);
    assert_eq!(metrics["retries"], 1);
    assert_eq!(metrics["providerHealth"], "degraded");
    for field in ["queueDepth", "rateLimitPercent"] {
        assert_eq!(metrics.get(field), Some(&Value::Null));
    }
    let health = &snapshot["health"];
    assert!(health["uptimeSeconds"].as_u64().unwrap() >= 3);
    assert_eq!(health["dbSizeBytes"], db_bytes);
    assert_eq!(health["sseConnections"], 1);
    assert_eq!(health["history"].as_array().unwrap().len(), 1);
    assert_eq!(health["processes"].as_array().unwrap().len(), 3);
    assert_eq!(health["processes"][2]["name"], "sqlite-db");
    assert_eq!(health["processes"][2]["status"], "running");
    assert_eq!(health.get("activeConnections"), Some(&Value::Null));
    assert!(health.get("cpuPercent").is_some());
    assert!(health.get("network").is_some());
    drop(active);
    drop(response);
    drop(router);
    wait_for_count(&state, 0).await;
    drop(state);
    db.pool.close().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn burst_and_lag_coalesce_with_a_trailing_update_and_no_leaked_clients() {
    let state = stream_state(None);
    let router = router_for(&state);
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let mut first = open(&router, &cookie).await;
    assert_eq!(
        next_snapshot(&mut first).await.1["health"]["sseConnections"],
        1
    );
    let mut second = open(&router, &cookie).await;
    assert_eq!(
        next_snapshot(&mut second).await.1["health"]["sseConnections"],
        2
    );
    drop(second.into_body());
    wait_for_count(&state, 1).await;

    // A current-thread test can overflow the bounded receiver without yielding.
    complete_burst(&state, 80);
    let (_, first_update) = next_snapshot(&mut first).await;
    // Verify spacing between update frames, rather than from when the body is polled.
    assert_eq!(first_update["recentRequests"].as_array().unwrap().len(), 80);
    assert_eq!(first_update["health"]["sseConnections"], 1);

    complete_burst(&state, 12);
    let (_, trailing) = next_snapshot(&mut first).await;
    // Server timestamps are read just before each enqueue, independent of
    // scheduling delay between enqueue and polling the body.
    assert!(
        trailing["serverTimeMs"].as_u64().unwrap()
            >= first_update["serverTimeMs"].as_u64().unwrap() + 500
    );
    assert_eq!(trailing["recentRequests"][91]["id"], 91);
    drop(first.into_body());
    wait_for_count(&state, 0).await;

    // Also drop a body whose initial frame was never consumed.
    drop(open(&router, &cookie));
    wait_for_count(&state, 0).await;
}

fn complete_burst(state: &ProductionState, count: usize) {
    for _ in 0..count {
        state
            .monitoring
            .begin(MonitoringRequest::default())
            .complete(RequestOutcome::Completed);
    }
}

fn start_private_request(
    state: &ProductionState,
) -> crate::shared::http::monitoring::MonitoringGuard {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "authorization",
        "Bearer sk-monitoring-marker".parse().unwrap(),
    );
    headers.insert("user-agent", "sk-monitoring-marker".parse().unwrap());
    let ingress = IngressMetadata::from_headers(&headers, 100, Instant::now());
    let guard = state.monitoring.begin(
        MonitoringRequest::default()
            .with_ingress(ingress)
            .with_model("gpt-4"),
    );
    guard.describe_request(
        &ApiKeyLabel::default(),
        &json!({
            "messages": [{"role":"user", "content":"private monitoring prompt"}],
            "tools": [{"name":"private monitoring tool"}]
        }),
    );
    guard.fallback(None);
    guard.start_stream();
    guard.stream_progress(12, true);
    guard.stream_usage(50, Some(Duration::from_secs(1)));
    guard
}

fn stream_state(db: Option<Arc<Database>>) -> ProductionState {
    production_state_with_persistence(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        db,
        None,
        Arc::new(ManualClock::new(NOW)),
    )
}

fn router_for(state: &ProductionState) -> Router {
    production_router_from_state(state.clone()).layer(MockConnectInfo(
        "127.0.0.1:1234".parse::<std::net::SocketAddr>().unwrap(),
    ))
}

async fn open(router: &Router, cookie: &str) -> Response {
    router
        .clone()
        .oneshot(authed_request(Method::GET, STREAM, cookie, "", ""))
        .await
        .unwrap()
}

async fn wait_for_count(state: &ProductionState, expected: usize) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while state.monitoring_sse_clients.load(Ordering::Relaxed) != expected {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("monitoring SSE client count did not converge");
}

async fn next_snapshot(response: &mut Response) -> (String, Value) {
    let frame = tokio::time::timeout(Duration::from_secs(5), response.body_mut().frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    let text = String::from_utf8(frame.to_vec()).unwrap();
    let payload = text
        .strip_prefix("data: ")
        .unwrap()
        .strip_suffix("\n\n")
        .unwrap();
    let snapshot = serde_json::from_str(payload).unwrap();
    (text, snapshot)
}
