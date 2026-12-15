use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::shared::http::{
    ApiError, MAX_DATABASE_IMPORT_BYTES, ProductionState, authenticate_production,
    authorize_mutation, clear_cookie_on_denied, map_db_error, reauth_header_gate, request_json,
    request_json_limited,
};

pub(crate) async fn health_route() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

pub(crate) async fn require_login_route(State(state): State<ProductionState>) -> Response {
    let default_password = state.is_default_password().unwrap_or(false);
    (
        StatusCode::OK,
        Json(json!({
            "requireLogin": true,
            "defaultPassword": default_password,
        })),
    )
        .into_response()
}

pub(crate) async fn settings_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.get_settings_projected().await {
        Ok(projected) => (StatusCode::OK, Json(projected)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn settings_patch_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let object = value.as_object().ok_or(ApiError::InvalidInput)?;
        let projected = db.patch_settings(object).await.map_err(map_db_error)?;
        Ok::<Response, ApiError>((StatusCode::OK, Json(projected)).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn database_export_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    let authenticated = match authenticate_production(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return clear_cookie_on_denied(&state, &headers, error),
    };
    if let Err(error) = reauth_header_gate(&state, &authenticated, &headers).await {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.export_database(keys.as_ref()).await {
        Ok(exported) => (StatusCode::OK, Json(exported)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn database_import_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let authenticated = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return error.into_response(),
    };
    if let Err(error) = reauth_header_gate(&state, &authenticated, &headers).await {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let payload = request_json_limited(request, MAX_DATABASE_IMPORT_BYTES).await?;
        db.import_database(keys.as_ref(), &payload)
            .await
            .map_err(map_db_error)?;
        state.live_usage.notify_update();
        Ok::<Response, ApiError>((StatusCode::OK, Json(json!({"imported": true}))).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}
