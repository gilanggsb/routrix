use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::shared::http::{
    ApiError, ProductionState, authenticate_production, authorize_mutation, clear_cookie_on_denied,
};

pub(crate) async fn monitoring_history_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let Some(coordinator) = state.monitoring_persistence.as_ref() else {
        return ApiError::Unavailable.into_response();
    };
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let bytes = match db.monitoring_checkpoint_bytes().await {
        Ok(bytes) => bytes,
        Err(error) => return crate::shared::http::map_db_error(error).into_response(),
    };
    let summary = coordinator.summary();
    let status = match summary.status {
        super::persistence::StorageStatus::Off => "off",
        super::persistence::StorageStatus::Empty => "empty",
        super::persistence::StorageStatus::Saved => "saved",
        super::persistence::StorageStatus::Error => "error",
    };
    (
        StatusCode::OK,
        Json(json!({
            "storedRequests": state.monitoring.snapshot().recent_requests.len(),
            "capacity": crate::shared::http::monitoring::MAX_RECENT_REQUESTS,
            "checkpointBytes": bytes,
            "maxBytes": crate::shared::http::monitoring::checkpoint::MAX_CHECKPOINT_BYTES,
            "lastSavedAtMs": summary.last_saved_at_ms,
            "lastCleanupAtMs": summary.last_cleanup_at_ms,
            "status": status,
        })),
    )
        .into_response()
}

pub(crate) async fn monitoring_history_delete_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let Some(coordinator) = state.monitoring_persistence.as_ref() else {
        return ApiError::Unavailable.into_response();
    };
    match coordinator.clear().await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(super::persistence::PersistenceError::Database(error)) => {
            crate::shared::http::map_db_error(error).into_response()
        }
        Err(_) => ApiError::Unavailable.into_response(),
    }
}
