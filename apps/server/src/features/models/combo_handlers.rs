use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::shared::{
    db_core::{ComboInput, ComboRecord},
    http::{
        ApiError, ProductionState, authenticate_production, authorize_mutation,
        clear_cookie_on_denied, format_epoch_utc, map_db_error, req_json_str, request_json,
    },
};

fn combo_json(record: ComboRecord) -> Value {
    json!({
        "id": record.id,
        "name": record.name,
        "kind": record.kind,
        "models": record.models,
        "createdAt": record.created_at,
        "updatedAt": record.updated_at,
    })
}

fn parse_combo_fields(value: &Value) -> Result<(String, String, Value), ApiError> {
    let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
    let name = req_json_str(obj, "name")?.to_owned();
    let kind = obj
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("fallback")
        .to_owned();
    let models = obj.get("models").cloned().ok_or(ApiError::InvalidInput)?;
    if !models.is_array() {
        return Err(ApiError::InvalidInput);
    }
    Ok((name, kind, models))
}

pub(crate) async fn combos_get_route(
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
    match db.list_combos().await {
        Ok(combos) => {
            let list: Vec<Value> = combos.into_iter().map(combo_json).collect();
            (StatusCode::OK, Json(json!({ "combos": list }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn combos_post_route(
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
        let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
        let id = req_json_str(obj, "id")?.to_owned();
        let (name, kind, models) = parse_combo_fields(&value)?;
        let (_, timestamp) = format_epoch_utc(state.clock.now());
        db.upsert_combo(&ComboInput {
            id: id.clone(),
            name,
            kind,
            models,
            created_at: timestamp.clone(),
            updated_at: timestamp,
        })
        .await
        .map_err(map_db_error)?;
        let saved = db
            .get_combo(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::CREATED,
                Json(json!({ "combo": combo_json(saved) })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn combos_get_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.get_combo(&id).await {
        Ok(Some(combo)) => {
            (StatusCode::OK, Json(json!({ "combo": combo_json(combo) }))).into_response()
        }
        Ok(None) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn combos_put_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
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
        let existing = db
            .get_combo(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        let (name, kind, models) = parse_combo_fields(&value)?;
        let (_, now) = format_epoch_utc(state.clock.now());
        db.upsert_combo(&ComboInput {
            id: id.clone(),
            name,
            kind,
            models,
            created_at: existing.created_at,
            updated_at: now,
        })
        .await
        .map_err(map_db_error)?;
        let saved = db
            .get_combo(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        Ok::<Response, ApiError>(
            (StatusCode::OK, Json(json!({ "combo": combo_json(saved) }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn combos_delete_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.delete_combo(&id).await {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}
