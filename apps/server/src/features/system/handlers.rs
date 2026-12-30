use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::json;

use super::{restart::RESTART_SUPPORTED, update_apply::RequestError, version::current_build};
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

/// `GET /api/system/update`: needs a session.
pub(crate) async fn system_update_status_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    Json(state.updater.snapshot(state.clock.now())).into_response()
}

/// `POST /api/system/update`: needs a session, Origin and CSRF, and a fresh
/// re-auth. Takes no input. Answers 202 when the request file is written.
pub(crate) async fn system_update_apply_route(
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
    match state.updater.request(state.clock.now()) {
        Ok(()) => {
            console_log().push(LogEntry::info(
                "system",
                "update requested from Settings by the signed-in dashboard session",
            ));
            (StatusCode::ACCEPTED, Json(json!({ "requested": true }))).into_response()
        }
        Err(error) => update_refused(error),
    }
}

fn update_refused(error: RequestError) -> Response {
    match error {
        RequestError::Unavailable(reason) => message(StatusCode::NOT_IMPLEMENTED, reason),
        RequestError::Pending => message(
            StatusCode::CONFLICT,
            "An update request is already waiting. If nothing happens, check the update helper \
             on the server: journalctl -u routrix-updater",
        ),
        RequestError::Running => message(StatusCode::CONFLICT, "An update is already running."),
        RequestError::Write(kind) => {
            console_log().push(LogEntry::error(
                "system",
                format!("could not write the update request: {kind}"),
            ));
            message(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not write the update request. Check the updater folder permissions on the \
                 server.",
            )
        }
    }
}
