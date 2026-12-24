//! NER model API: `GET`, `POST` and `DELETE /api/privacy/ner`.
//!
//! `POST` starts the download and needs `{"confirm": true}`: the dashboard shows the size
//! first. `DELETE` stops a running download, or removes the installed model. Bodies hold
//! states and fixed messages only, never URLs or paths.

use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::ner::StartError;
use crate::shared::http::{
    ApiError, ProductionState, authenticate_production, authorize_mutation, clear_cookie_on_denied,
    request_json_limited,
};

const MAX_BODY_BYTES: usize = 1024;

fn status_response(state: &ProductionState, code: StatusCode) -> Response {
    (code, Json(state.ner.status_json())).into_response()
}

fn error_response(code: StatusCode, message: &str) -> Response {
    (code, Json(json!({ "error": message }))).into_response()
}

pub(crate) async fn privacy_ner_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    status_response(&state, StatusCode::OK)
}

pub(crate) async fn privacy_ner_post_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let confirmed = match request_json_limited(request, MAX_BODY_BYTES).await {
        Ok(value) => value.get("confirm") == Some(&Value::Bool(true)),
        Err(error) => return error.into_response(),
    };
    if !confirmed {
        return ApiError::InvalidInput.into_response();
    }
    match state.ner.start() {
        Ok(()) => status_response(&state, StatusCode::ACCEPTED),
        Err(StartError::Busy) => error_response(StatusCode::CONFLICT, "a download is running"),
        Err(StartError::AlreadyInstalled) => {
            error_response(StatusCode::CONFLICT, "the model is already installed")
        }
        Err(StartError::Unavailable(reason)) => error_response(StatusCode::CONFLICT, &reason),
    }
}

pub(crate) async fn privacy_ner_delete_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    state.ner.delete();
    status_response(&state, StatusCode::OK)
}
