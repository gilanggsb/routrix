use std::{path::PathBuf, sync::Arc, time::Duration};

use axum::{
    Router,
    extract::connect_info::MockConnectInfo,
    http::{
        Method, StatusCode,
        header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE},
    },
    routing::{get, post},
};
use futures_util_helper::read_first_sse_data;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, login, production_request,
    production_test_router, response_json, setup_outbound_db_router, temp_test_dir,
};
use crate::{
    auth::CookieTransport,
    db::Database,
    features::{auth::handlers::login_route, usage::usage_stream_route},
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    shared::{
        console_log::{LogEntry, LogLevel, console_log},
        db_core::UsageRecordInput,
        http::{
            ManualClock, ProductionState, REQUEST_ID_HEADER, UsageLiveTracker, format_epoch_utc,
            is_valid_request_id, production_state_with_persistence, with_http_observability,
        },
    },
};

mod futures_util_helper {
    use axum::response::Response;
    use http_body_util::BodyExt;

    pub(super) async fn read_first_sse_data(mut response: Response) -> String {
        let mut collected = String::new();
        while let Some(frame) = response.body_mut().frame().await {
            if let Ok(data) = frame.unwrap().into_data() {
                collected.push_str(&String::from_utf8_lossy(&data));
                if let Some(end) = collected.find("\n\n") {
                    return collected[..end].to_owned();
                }
            }
        }
        collected
    }
}

#[tokio::test]
async fn usage_stream_requires_auth_and_emits_sanitized_snapshot() {
    let (_root, db, _keys, router) = setup_outbound_db_router(
        "usage-stream",
        25,
        1_735_689_600,
        "127.0.0.1:1234",
        vec![],
        vec![],
    )
    .await;

    let unauth = router
        .clone()
        .oneshot(production_request(Method::GET, "/api/usage/stream", ""))
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let (date_key, timestamp) = format_epoch_utc(1_735_689_590);
    db.record_usage_and_detail(&UsageRecordInput {
        timestamp,
        date_key,
        provider: Some("openai".to_owned()),
        model: Some("gpt-4o".to_owned()),
        connection_id: Some("conn-1".to_owned()),
        api_key_id: None,
        endpoint: Some("/v1/chat/completions".to_owned()),
        prompt_tokens: 100,
        completion_tokens: 25,
        cached_tokens: 17,
        cost: 0.12,
        meta: Some(r#"{"requestedModel":"Fast"}"#.to_owned()),
        detail_id: "det-stream-1".to_owned(),
        status: 200,
        detail_data: json!({ "request": { "headers": { "authorization": "Bearer secret" } } }),
    })
    .await
    .unwrap();

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let response = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/usage/stream",
            &cookie,
            "",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(CONTENT_TYPE).unwrap(),
        "text/event-stream; charset=utf-8"
    );
    assert_eq!(response.headers().get(CACHE_CONTROL).unwrap(), "no-cache");

    let first_frame = read_first_sse_data(response).await;
    let payload_str = first_frame.strip_prefix("data: ").unwrap();
    assert!(!payload_str.contains("Bearer secret"));
    let payload: Value = serde_json::from_str(payload_str).unwrap();
    assert_eq!(payload["activeRequests"].as_array().unwrap().len(), 0);
    assert_eq!(payload["recentRequests"][0]["model"], "gpt-4o");
    assert_eq!(payload["recentRequests"][0]["requestedModel"], "Fast");
    assert_eq!(payload["recentRequests"][0]["cachedTokens"], 17);
    assert_eq!(payload["recentRequests"][0]["status"], 200);

    for uri in [
        "/api/usage/stats?period=all",
        "/api/usage/history?page=1&pageSize=10",
        "/api/usage/breakdown?period=all",
    ] {
        let res = router
            .clone()
            .oneshot(authed_request(Method::GET, uri, &cookie, "", ""))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = response_json(res).await;
        if uri.contains("/stats") {
            assert_eq!(body["totalCachedTokens"], 17);
        } else if uri.contains("/history") {
            assert_eq!(body["history"][0]["cachedTokens"], 17);
            assert_eq!(body["history"][0]["requestedModel"], "Fast");
        } else {
            assert_eq!(body["providers"]["items"][0]["cachedTokens"], 17);
            assert_eq!(body["models"]["items"][0]["cachedTokens"], 17);
            assert!(body["providers"]["items"][0]["lastUsed"].is_string());
            assert_eq!(body["modelDetails"][0]["model"], "gpt-4o");
            assert_eq!(body["modelDetails"][0]["requestedModel"], "Fast");
        }
    }
}

#[tokio::test]
async fn live_tracker_raii_guard_clears_on_drop_error_and_success() {
    let tracker = Arc::new(UsageLiveTracker::new());
    let mut rx = tracker.subscribe();

    {
        let _dropped = tracker.begin(
            "claude".to_owned(),
            "claude-sonnet".to_owned(),
            Some("Fast".to_owned()),
            100,
        );
        assert!(rx.try_recv().is_ok());
        let (active, _, _) = tracker.snapshot_fields();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0]["provider"], "claude");
        assert_eq!(active[0]["requestedModel"], "Fast");
    }
    assert!(rx.try_recv().is_ok());
    let (active, last, err) = tracker.snapshot_fields();
    assert!(active.is_empty());
    assert!(last.is_none());
    assert!(err.is_none());

    let err_guard = tracker.begin("openai".to_owned(), "gpt-4o".to_owned(), None, 101);
    err_guard.finish_error();
    let (active, last, err) = tracker.snapshot_fields();
    assert!(active.is_empty());
    assert!(last.is_none());
    assert_eq!(err.as_deref(), Some("openai"));

    let ok_guard = tracker.begin("openai".to_owned(), "gpt-4o".to_owned(), None, 102);
    ok_guard.finish_success();
    let (active, last, err) = tracker.snapshot_fields();
    assert!(active.is_empty());
    assert_eq!(last.as_deref(), Some("openai"));
    assert!(err.is_none());
}

fn usage_log_entries_for(req_id: &str) -> Vec<LogEntry> {
    console_log()
        .snapshot()
        .into_iter()
        .filter(|entry| entry.source == "usage" && entry.request_id.as_deref() == Some(req_id))
        .collect()
}

async fn wait_for_usage_log_count(req_id: &str, expected: usize) -> Vec<LogEntry> {
    for _ in 0..100 {
        let entries = usage_log_entries_for(req_id);
        if entries.len() >= expected {
            return entries;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    usage_log_entries_for(req_id)
}

fn assert_entry_excludes_sensitive_data(entry: &LogEntry, forbidden: &[&str]) {
    let serialized = serde_json::to_string(entry).unwrap();
    for needle in forbidden {
        assert!(
            !serialized.contains(needle),
            "log entry leaked forbidden value {needle:?}: {serialized}"
        );
    }
}

async fn setup_stream_state_router(
    prefix: &str,
    now: u64,
) -> (
    PathBuf,
    Arc<Database>,
    Arc<ManualClock>,
    ProductionState,
    Router,
) {
    let root = temp_test_dir(prefix);
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [9u8; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let clock = Arc::new(ManualClock::new(now));
    let state = production_state_with_persistence(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(Arc::clone(&db)),
        Some(keys),
        clock.clone(),
    );
    let router = with_http_observability(
        Router::new()
            .route("/api/auth/login", post(login_route))
            .route("/api/usage/stream", get(usage_stream_route))
            .with_state(state.clone()),
    )
    .layer(MockConnectInfo(
        "127.0.0.1:1234".parse::<std::net::SocketAddr>().unwrap(),
    ));
    (root, db, clock, state, router)
}

#[tokio::test]
async fn usage_handlers_log_operation_category_request_id_without_leaking_sensitive_data() {
    let (root, db, _keys, router) = setup_outbound_db_router(
        "usage-log-context",
        25,
        1_735_689_600,
        "127.0.0.1:1234",
        vec![],
        vec![],
    )
    .await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let db_path_str = root.display().to_string();

    // Force DB query failure across all usage endpoints.
    db.pool.close().await;

    let auth_secret = "sk-usage-secret-auth-999";
    let query_secret = "tok-secret-query-111";
    let body_prompt = "secret-prompt-body-222";
    let body_password = "secret-password-body-333";

    let cases = [
        (
            format!("/api/usage/stats?period=all&token={query_secret}"),
            "usage_stats",
        ),
        (
            format!("/api/usage/history?page=1&pageSize=10&token={query_secret}"),
            "usage_history",
        ),
        (
            format!("/api/usage/breakdown?period=all&token={query_secret}"),
            "usage_breakdown",
        ),
        (
            format!("/api/usage/request-details?page=1&pageSize=10&token={query_secret}"),
            "usage_request_details",
        ),
    ];

    for (uri, expected_op) in cases {
        let mut req = authed_request(
            Method::GET,
            &uri,
            &cookie,
            "",
            &format!(r#"{{"prompt":"{body_prompt}","password":"{body_password}"}}"#),
        );
        req.headers_mut().insert(
            AUTHORIZATION,
            format!("Bearer {auth_secret}").parse().unwrap(),
        );
        let res = router.clone().oneshot(req).await.unwrap();
        let (expected_status, expected_category) = if expected_op == "usage_breakdown" {
            (StatusCode::INTERNAL_SERVER_ERROR, "db_internal_error")
        } else {
            (StatusCode::SERVICE_UNAVAILABLE, "db_query_failed")
        };
        assert_eq!(res.status(), expected_status, "{uri}");
        let req_id = res
            .headers()
            .get(REQUEST_ID_HEADER)
            .expect("x-request-id header must be set")
            .to_str()
            .unwrap()
            .to_owned();
        assert!(is_valid_request_id(&req_id), "{uri}: {req_id}");
        let body = response_json(res).await;
        if expected_status == StatusCode::SERVICE_UNAVAILABLE {
            assert_eq!(body["error"], "dashboard auth unavailable", "{uri}");
        }

        let entries = usage_log_entries_for(&req_id);
        assert_eq!(entries.len(), 1, "expected 1 usage log entry for {uri}");
        let entry = &entries[0];
        assert_eq!(entry.level, LogLevel::Error);
        assert_eq!(entry.status, Some(expected_status.as_u16()));
        assert!(
            entry.message.contains(&format!("operation={expected_op}")),
            "missing operation label in {}",
            entry.message
        );
        assert!(
            entry
                .message
                .contains(&format!("category={expected_category}")),
            "missing category in {}",
            entry.message
        );
        assert_eq!(entry.operation.as_deref(), Some(expected_op), "{uri}");
        assert_eq!(entry.category.as_deref(), Some(expected_category), "{uri}");
        let detail = entry.detail.as_deref().expect("detail must be present");
        assert!(!detail.is_empty() && detail.chars().count() <= 256);

        assert_entry_excludes_sensitive_data(
            entry,
            &[
                &cookie,
                auth_secret,
                query_secret,
                body_prompt,
                body_password,
                "SELECT",
                "FROM",
                "usageHistory",
                "requestDetails",
                &db_path_str,
            ],
        );
    }

    // Verify usage_stream logs persistence_unavailable when DB is absent.
    let clock = Arc::new(ManualClock::new(1_735_689_600));
    let no_db_router = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        clock,
        "127.0.0.1:1234",
    );
    let no_db_cookie = cookie_from(&login(&no_db_router, PASSWORD).await);
    let res = no_db_router
        .oneshot(authed_request(
            Method::GET,
            "/api/usage/stream",
            &no_db_cookie,
            "",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    let req_id = res
        .headers()
        .get(REQUEST_ID_HEADER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let entries = usage_log_entries_for(&req_id);
    assert_eq!(entries.len(), 1);
    assert!(entries[0].message.contains("operation=usage_stream"));
    assert!(
        entries[0]
            .message
            .contains("category=persistence_unavailable")
    );
    assert_eq!(entries[0].status, Some(503));
    assert_entry_excludes_sensitive_data(&entries[0], &[&no_db_cookie, "SELECT", "usageHistory"]);

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn usage_stream_initial_snapshot_failure_keeps_sse_valid_and_logs() {
    let (root, db, _clock, _state, router) =
        setup_stream_state_router("usage-stream-init-fail", 1_735_689_600).await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let db_path_str = root.display().to_string();

    sqlx::query("DROP TABLE usageHistory")
        .execute(&db.pool)
        .await
        .unwrap();

    let auth_secret = "sk-stream-init-secret-888";
    let mut req = authed_request(Method::GET, "/api/usage/stream", &cookie, "", "");
    req.headers_mut().insert(
        AUTHORIZATION,
        format!("Bearer {auth_secret}").parse().unwrap(),
    );
    let response = router.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(CONTENT_TYPE).unwrap(),
        "text/event-stream; charset=utf-8"
    );
    assert_eq!(response.headers().get(CACHE_CONTROL).unwrap(), "no-cache");
    let req_id = response
        .headers()
        .get(REQUEST_ID_HEADER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(is_valid_request_id(&req_id));

    let entries = usage_log_entries_for(&req_id);
    assert_eq!(entries.len(), 1, "expected 1 initial snapshot failure log");
    let entry = &entries[0];
    assert_eq!(entry.level, LogLevel::Error);
    assert_eq!(entry.status, None);
    assert!(entry.message.contains("operation=usage_stream_snapshot"));
    assert!(entry.message.contains("category=db_query_failed"));
    assert!(
        entry
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("initial snapshot")
    );
    assert_entry_excludes_sensitive_data(
        entry,
        &[&cookie, auth_secret, "SELECT", "usageHistory", &db_path_str],
    );

    drop(response);
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn usage_stream_post_header_failure_logs_skips_frame_and_disconnects_safely() {
    let (root, db, clock, state, router) =
        setup_stream_state_router("usage-stream-post-header-fail", 1_735_689_600).await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let db_path_str = root.display().to_string();

    let auth_secret = "sk-stream-post-secret-777";
    let mut req = authed_request(Method::GET, "/api/usage/stream", &cookie, "", "");
    req.headers_mut().insert(
        AUTHORIZATION,
        format!("Bearer {auth_secret}").parse().unwrap(),
    );
    let mut response = router.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let req_id = response
        .headers()
        .get(REQUEST_ID_HEADER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();

    // Consume the valid initial SSE snapshot frame.
    let first_frame = {
        use http_body_util::BodyExt;
        let mut collected = String::new();
        while let Some(frame) = response.body_mut().frame().await {
            if let Ok(data) = frame.unwrap().into_data() {
                collected.push_str(&String::from_utf8_lossy(&data));
                if collected.contains("\n\n") {
                    break;
                }
            }
        }
        collected
    };
    assert!(first_frame.starts_with("data: "));

    // Break the DB after 200 headers and initial frame have been sent.
    sqlx::query("DROP TABLE usageHistory")
        .execute(&db.pool)
        .await
        .unwrap();
    state.live_usage.notify_update();

    let entries = wait_for_usage_log_count(&req_id, 1).await;
    assert_eq!(
        entries.len(),
        1,
        "expected 1 post-header snapshot failure log"
    );
    let entry = &entries[0];
    assert_eq!(entry.level, LogLevel::Error);
    assert_eq!(entry.status, None);
    assert!(entry.message.contains("operation=usage_stream_snapshot"));
    assert!(entry.message.contains("category=db_query_failed"));
    assert!(
        entry
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("stream snapshot")
    );
    assert_entry_excludes_sensitive_data(
        entry,
        &[&cookie, auth_secret, "SELECT", "usageHistory", &db_path_str],
    );

    // Client disconnects; advancing clock and firing updates must not leak or log again.
    drop(response);
    tokio::time::sleep(Duration::from_millis(20)).await;
    clock.set(1_735_689_660);
    state.live_usage.notify_update();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        usage_log_entries_for(&req_id).len(),
        1,
        "disconnected stream must not keep logging"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn usage_stream_repeated_snapshot_failures_dedupe_within_30s() {
    let (root, db, clock, state, router) =
        setup_stream_state_router("usage-stream-dedupe", 1_735_689_600).await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);

    let mut response = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/usage/stream",
            &cookie,
            "",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let req_id = response
        .headers()
        .get(REQUEST_ID_HEADER)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();

    // Drain initial frame so the stream is in the live loop.
    {
        use http_body_util::BodyExt;
        let _ = response.body_mut().frame().await;
    }

    sqlx::query("DROP TABLE usageHistory")
        .execute(&db.pool)
        .await
        .unwrap();

    // First failure at t=0 -> logged.
    state.live_usage.notify_update();
    let entries = wait_for_usage_log_count(&req_id, 1).await;
    assert_eq!(entries.len(), 1);

    // Repeated identical failures within 30s -> deduped.
    clock.set(1_735_689_610);
    state.live_usage.notify_update();
    clock.set(1_735_689_629);
    state.live_usage.notify_update();
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(
        usage_log_entries_for(&req_id).len(),
        1,
        "repeated identical failures within 30s must be deduped"
    );

    // After 30s window expires -> next failure logs again.
    clock.set(1_735_689_630);
    state.live_usage.notify_update();
    let entries = wait_for_usage_log_count(&req_id, 2).await;
    assert_eq!(entries.len(), 2);

    drop(response);
    let _ = std::fs::remove_dir_all(&root);
}
