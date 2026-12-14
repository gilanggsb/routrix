//! Authenticated Server-Sent Events stream for live usage topology and recent requests.

use std::time::Duration;

use axum::{
    body::Body,
    extract::State,
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{CACHE_CONTROL, CONNECTION, CONTENT_TYPE},
    },
    response::{IntoResponse, Response},
};
use bytes::Bytes;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use tokio_stream::wrappers::ReceiverStream;

use crate::shared::http::{ProductionState, authenticate_production, clear_cookie_on_denied};

const RECENT_STREAM_LIMIT: i64 = 20;
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(25);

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

    let mut rx = state.live_usage.subscribe();
    let initial = build_usage_stream_snapshot(&state).await;
    let (tx, stream_rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::convert::Infallible>>(32);

    tokio::spawn(async move {
        if let Some(snapshot) = initial {
            let frame = format!("data: {snapshot}\n\n");
            if tx.send(Ok(Bytes::from(frame))).await.is_err() {
                return;
            }
        }

        let mut keepalive = tokio::time::interval(KEEPALIVE_INTERVAL);
        keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        keepalive.tick().await;

        loop {
            tokio::select! {
                _ = tx.closed() => break,
                _ = keepalive.tick() => {
                    if tx.send(Ok(Bytes::from_static(b": ping\n\n"))).await.is_err() {
                        break;
                    }
                }
                event = rx.recv() => {
                    match event {
                        Ok(()) | Err(RecvError::Lagged(_)) => {
                            if let Some(snapshot) = build_usage_stream_snapshot(&state).await {
                                let frame = format!("data: {snapshot}\n\n");
                                if tx.send(Ok(Bytes::from(frame))).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Err(RecvError::Closed) => break,
                    }
                }
            }
        }
    });

    let mut resp = Response::new(Body::from_stream(ReceiverStream::new(stream_rx)));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("keep-alive"));
    resp
}
