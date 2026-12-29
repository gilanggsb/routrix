use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::json;

use super::{restart::RESTART_SUPPORTED, version::current_build};
use crate::shared::{
    console_log::{LogEntry, console_log},
    http::{
        ProductionState, authenticate_production, authorize_mutation, clear_cookie_on_denied,
        reauth_header_gate,
    },
};

fn message(status: StatusCode, text: &str) -> Response {
    (status, Json(json!({ "error": text }))).into_response()
}

/// `GET /api/system/version`: needs a session.
pub(crate) async fn system_version_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    Json(current_build()).into_response()
}

/// `POST /api/system/update/check`: needs a session, Origin and CSRF. It only
/// reads the latest release, so no re-auth.
pub(crate) async fn system_update_check_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let checked = state
        .update_check
        .check(&state.outbound, state.clock.now(), current_build().version)
        .await;
    match checked {
        Ok(result) => Json(result).into_response(),
        Err(error) => message(error.status(), &error.message()),
    }
}

/// `POST /api/system/restart`: needs a session, Origin and CSRF, and a fresh re-auth.
/// Answers 202; the serve loop then drains and re-executes the binary.
pub(crate) async fn system_restart_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    let authenticated = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return error.into_response(),
    };
    if let Err(error) = reauth_header_gate(&state, &authenticated, &headers).await {
        return error.into_response();
    }
    let controller = match (&state.restart, RESTART_SUPPORTED) {
        (Some(controller), true) => controller,
        _ => {
            return message(
                StatusCode::NOT_IMPLEMENTED,
                "restart in place is not available here",
            );
        }
    };
    if !controller.request() {
        return message(StatusCode::CONFLICT, "a restart is already in progress");
    }
    console_log().push(LogEntry::info(
        "system",
        "restart requested from Settings by the signed-in dashboard session",
    ));
    (StatusCode::ACCEPTED, Json(json!({ "restarting": true }))).into_response()
}
