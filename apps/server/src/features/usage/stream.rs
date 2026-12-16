//! Authenticated Server-Sent Events stream for live usage topology and recent requests.

use axum::{
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::shared::http::{
    ProductionState, SseBroadcast, SseEvent, authenticate_production, clear_cookie_on_denied,
    sse_broadcast_response,
};

const RECENT_STREAM_LIMIT: i64 = 20;

pub(crate) async fn build_usage_stream_snapshot(state: &ProductionState) -> Option<Value> {
    let (db, _) = state.persistence().ok()?;
    let recent_rows = db.list_recent_usage_feed(RECENT_STREAM_LIMIT).await.ok()?;
    let recent_requests: Vec<Value> = recent_rows
        .into_iter()
        .map(|row| {
            json!({
                "timestamp": row.timestamp,
                "provider": row.provider,
                "model": row.model,
                "requestedModel": row.requested_model,
                "promptTokens": row.prompt_tokens,
                "completionTokens": row.completion_tokens,
                "cachedTokens": row.cached_tokens,
                "status": row.status,
            })
        })
        .collect();
    let (active_requests, last_provider, error_provider) = state.live_usage.snapshot_fields();
    Some(json!({
        "activeRequests": active_requests,
        "recentRequests": recent_requests,
        "lastProvider": last_provider,
        "errorProvider": error_provider,
    }))
}

pub(crate) async fn usage_stream_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    if let Err(error) = state.persistence() {
        return error.into_response();
    }

    let rx = state.live_usage.subscribe();
    let initial = build_usage_stream_snapshot(&state)
        .await
        .map(|snapshot| SseEvent::data(snapshot.to_string()));

    sse_broadcast_response(rx, initial, move |event| {
        let state = state.clone();
        async move {
            match event {
                SseBroadcast::Item(()) | SseBroadcast::Lagged(_) => {
                    build_usage_stream_snapshot(&state)
                        .await
                        .map(|snapshot| SseEvent::data(snapshot.to_string()))
                }
            }
        }
    })
}
