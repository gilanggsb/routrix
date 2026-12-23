//! T4 wire contract: unnamed SSE `data:` frames are full JSON replacements.
//! `windowBuckets` is oldest first: 180 five-second peak counts of tracked
//! response streams, normally ending at the bucket containing `serverTimeMs`.
//! The bucket clock never rewinds on a wall-clock rollback.
//! `activeRequests` and `recentRequests` contain bounded request metadata only;
//! `recentRequests` is oldest completion first. Overview metrics describe the
//! tracked active set, not all traffic. Health uptime starts at production
//! state initialization; `dbSizeBytes` is the main SQLite file, excluding WAL
//! and shared memory. Unavailable measurements are JSON `null`.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
};

use crate::shared::http::{
    ApiError, ProductionState, SseEvent, authenticate_production, clear_cookie_on_denied,
    sse::sse_coalesced_response,
};

const MIN_UPDATE_INTERVAL: Duration = Duration::from_millis(500);
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);

struct ClientCountGuard(Arc<AtomicUsize>);
impl ClientCountGuard {
    fn new(clients: Arc<AtomicUsize>) -> Self {
        clients.fetch_add(1, Ordering::Relaxed);
        Self(clients)
    }

    fn count(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}
impl Drop for ClientCountGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(crate) async fn monitoring_stream_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }

    // Subscribe before reading any state so an update cannot be lost between
    // the initial snapshot and receiver creation.
    let receiver = state.monitoring.subscribe();
    let shutdown = state.monitoring.shutdown_signal();
    let clients = ClientCountGuard::new(Arc::clone(&state.monitoring_sse_clients));
    let snapshot = move || snapshot_event(&state, &clients);
    let Some(initial) = snapshot() else {
        return ApiError::Internal.into_response();
    };
    sse_coalesced_response(
        receiver,
        shutdown,
        initial,
        MIN_UPDATE_INTERVAL,
        REFRESH_INTERVAL,
        snapshot,
    )
}

fn snapshot_event(state: &ProductionState, clients: &ClientCountGuard) -> Option<SseEvent> {
    let mut snapshot = state.monitoring.snapshot();
    let active_connections = state
        .monitoring_active_connections
        .as_ref()
        .map(|counter| counter.load(Ordering::Relaxed));
    snapshot.health = Some(state.monitoring_health_probe.sample(
        state.monitoring_started,
        state.db.as_ref().map(|db| db.db_path()),
        clients.count(),
        active_connections,
    ));
    serde_json::to_string(&snapshot).ok().map(SseEvent::data)
}
