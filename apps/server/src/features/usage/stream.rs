//! Authenticated Server-Sent Events stream for live usage topology and recent requests.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Extension,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::handlers::{
    api_error_category, api_error_detail, db_error_category, db_error_detail, log_usage_api_error,
    log_usage_failure,
};
use crate::shared::{
    db_core::DbError,
    http::{
        ApiError, ProductionState, RequestId, SseBroadcast, SseEvent, authenticate_production,
        clear_cookie_on_denied, sse_broadcast_response,
    },
};

const RECENT_STREAM_LIMIT: i64 = 20;
const STREAM_FAILURE_DEDUPE_WINDOW_SECS: u64 = 30;
const USAGE_STREAM_OPERATION: &str = "usage_stream";
const USAGE_STREAM_SNAPSHOT_OPERATION: &str = "usage_stream_snapshot";

enum SnapshotError {
    Persistence(ApiError),
    Db(DbError),
}

impl SnapshotError {
    fn category(&self) -> &'static str {
        match self {
            Self::Persistence(error) => api_error_category(*error),
            Self::Db(error) => db_error_category(error),
        }
    }

    fn detail(&self) -> &'static str {
        match self {
            Self::Persistence(error) => api_error_detail(*error),
            Self::Db(error) => db_error_detail(error),
        }
    }
}

#[derive(Default)]
struct StreamFailureDeduper {
    last_logged: HashMap<(&'static str, &'static str), u64>,
}

impl StreamFailureDeduper {
    fn should_log(
        &mut self,
        operation: &'static str,
        category: &'static str,
        now_secs: u64,
    ) -> bool {
        let key = (operation, category);
        if let Some(&last) = self.last_logged.get(&key)
            && now_secs.saturating_sub(last) < STREAM_FAILURE_DEDUPE_WINDOW_SECS
        {
            return false;
        }
        self.last_logged.insert(key, now_secs);
        true
    }
}

async fn build_usage_stream_snapshot_result(
    state: &ProductionState,
) -> Result<Value, SnapshotError> {
    let (db, _) = state.persistence().map_err(SnapshotError::Persistence)?;
    let recent_rows = db
        .list_recent_usage_feed(RECENT_STREAM_LIMIT)
        .await
        .map_err(SnapshotError::Db)?;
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
    Ok(json!({
        "activeRequests": active_requests,
        "recentRequests": recent_requests,
        "lastProvider": last_provider,
        "errorProvider": error_provider,
    }))
}

fn log_stream_snapshot_failure(
    state: &ProductionState,
    deduper: &Arc<Mutex<StreamFailureDeduper>>,
    request_id: Option<&RequestId>,
    phase: &'static str,
    error: &SnapshotError,
) {
    let category = error.category();
    let now_secs = state.clock.now();
    let should_log = {
        let mut guard = deduper.lock().unwrap_or_else(|e| e.into_inner());
        guard.should_log(USAGE_STREAM_SNAPSHOT_OPERATION, category, now_secs)
    };
    if should_log {
        let detail = format!("{phase}: {}", error.detail());
        log_usage_failure(
            USAGE_STREAM_SNAPSHOT_OPERATION,
            category,
            request_id,
            None,
            &detail,
        );
    }
}

pub(crate) async fn usage_stream_route(
    State(state): State<ProductionState>,
    request_id: Option<Extension<RequestId>>,
    headers: HeaderMap,
) -> Response {
    let request_id = request_id.map(|Extension(id)| id);
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    if let Err(error) = state.persistence() {
        log_usage_api_error(USAGE_STREAM_OPERATION, request_id.as_ref(), error);
        return error.into_response();
    }

    let deduper = Arc::new(Mutex::new(StreamFailureDeduper::default()));
    let rx = state.live_usage.subscribe();
    let initial = match build_usage_stream_snapshot_result(&state).await {
        Ok(snapshot) => Some(SseEvent::data(snapshot.to_string())),
        Err(error) => {
            log_stream_snapshot_failure(
                &state,
                &deduper,
                request_id.as_ref(),
                "initial snapshot",
                &error,
            );
            None
        }
    };

    sse_broadcast_response(rx, initial, move |event| {
        let state = state.clone();
        let request_id = request_id.clone();
        let deduper = Arc::clone(&deduper);
        async move {
            match event {
                SseBroadcast::Item(()) | SseBroadcast::Lagged(_) => {
                    match build_usage_stream_snapshot_result(&state).await {
                        Ok(snapshot) => Some(SseEvent::data(snapshot.to_string())),
                        Err(error) => {
                            log_stream_snapshot_failure(
                                &state,
                                &deduper,
                                request_id.as_ref(),
                                "stream snapshot",
                                &error,
                            );
                            None
                        }
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{STREAM_FAILURE_DEDUPE_WINDOW_SECS, StreamFailureDeduper};

    #[test]
    fn usage_stream_deduper_caps_identical_failures_per_30s_window() {
        let mut deduper = StreamFailureDeduper::default();
        assert!(deduper.should_log("usage_stream_snapshot", "db_query_failed", 100));
        assert!(!deduper.should_log("usage_stream_snapshot", "db_query_failed", 100));
        assert!(!deduper.should_log("usage_stream_snapshot", "db_query_failed", 129));
        assert!(deduper.should_log("usage_stream_snapshot", "db_internal_error", 110));
        assert!(deduper.should_log(
            "usage_stream_snapshot",
            "db_query_failed",
            100 + STREAM_FAILURE_DEDUPE_WINDOW_SECS
        ));
    }
}
