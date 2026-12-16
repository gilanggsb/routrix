//! Authenticated handlers for the in-memory server console log.

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::shared::{
    console_log::console_log,
    http::{
        ProductionState, SseBroadcast, SseEvent, authenticate_production, authorize_mutation,
        clear_cookie_on_denied, sse_broadcast_response,
    },
};

/// Returns the buffered console log lines as JSON.
pub(crate) async fn console_logs_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    (
        StatusCode::OK,
        Json(json!({ "entries": console_log().snapshot() })),
    )
        .into_response()
}

/// Streams a snapshot, then every new console log line, over SSE.
pub(crate) async fn console_logs_stream_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }

    // Subscribe before taking the snapshot so no line is missed in between.
    let log = console_log();
    let rx = log.subscribe();
    let snapshot = json!({ "entries": log.snapshot() });
    let initial = Some(SseEvent::data(snapshot.to_string()));

    sse_broadcast_response(rx, initial, |event| {
        std::future::ready(match event {
            SseBroadcast::Item(entry) => serde_json::to_string(&entry).ok().map(SseEvent::data),
            SseBroadcast::Lagged(count) => Some(SseEvent::named(
                "dropped",
                json!({ "count": count }).to_string(),
            )),
        })
    })
}

/// Empties the console log buffer.
pub(crate) async fn console_logs_clear_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    console_log().clear();
    (StatusCode::OK, Json(json!({ "cleared": true }))).into_response()
}
