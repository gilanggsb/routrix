use std::sync::Arc;

use axum::http::{
    Method, StatusCode,
    header::{CACHE_CONTROL, CONTENT_TYPE},
};
use futures_util_helper::read_first_sse_data;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, login, production_request, response_json,
    setup_outbound_db_router,
};
use crate::shared::{
    db_core::UsageRecordInput,
    http::{UsageLiveTracker, format_epoch_utc},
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
