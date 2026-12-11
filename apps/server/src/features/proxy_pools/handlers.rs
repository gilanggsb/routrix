use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    features::providers::validate_outbound_data_urls,
    shared::{
        db_core::{Database, ProxyPoolInput, ProxyPoolRecord},
        http::{
            ApiError, ProductionState, authenticate_production, authorize_mutation,
            clear_cookie_on_denied, format_epoch_utc, map_db_error, req_json_str, request_json,
        },
        keys::ExternalKeyProvider,
        storage::{preserve_missing_sensitive_json_fields, redact_sensitive_json_fields},
    },
};

pub(crate) fn proxy_pool_json(record: ProxyPoolRecord) -> Value {
    let mut data = record.data;
    redact_sensitive_json_fields(&mut data);
    json!({
        "id": record.id,
        "isActive": record.is_active,
        "testStatus": record.test_status,
        "data": data,
        "createdAt": record.created_at,
        "updatedAt": record.updated_at,
    })
}

async fn upsert_proxy_pool_request(
    state: &ProductionState,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    path_id: Option<&str>,
    value: Value,
) -> Result<Value, ApiError> {
    let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
    let id = match path_id {
        Some(id) => id.to_owned(),
        None => req_json_str(obj, "id")?.to_owned(),
    };
    let (existing_created_at, existing_raw) =
        load_existing_proxy_pool(db, path_id.is_some(), &id).await?;
    let is_active = obj.get("isActive").and_then(Value::as_bool).unwrap_or(true);
    let test_status = obj
        .get("testStatus")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let data = obj.get("data").cloned().ok_or(ApiError::InvalidInput)?;
    if !data.is_object() {
        return Err(ApiError::InvalidInput);
    }
    let mut merged_for_ssrf = data.clone();
    if let Some(raw_existing) = existing_raw.as_ref() {
        preserve_missing_sensitive_json_fields(raw_existing, &mut merged_for_ssrf);
    }
    validate_outbound_data_urls(&state.outbound, &merged_for_ssrf).await?;
    let (_, now) = format_epoch_utc(state.clock.now());
    let created_at = existing_created_at.unwrap_or_else(|| now.clone());
    db.upsert_proxy_pool_with_existing(
        keys,
        &ProxyPoolInput {
            id: id.clone(),
            is_active,
            test_status,
            data,
            created_at,
            updated_at: now,
        },
        existing_raw.as_ref(),
    )
    .await
    .map_err(map_db_error)?;
    let saved = db
        .get_proxy_pool(&id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    Ok(proxy_pool_json(saved))
}

async fn load_existing_proxy_pool(
    db: &Database,
    is_update: bool,
    id: &str,
) -> Result<(Option<String>, Option<Value>), ApiError> {
    if !is_update {
        return Ok((None, None));
    }
    let rec = db
        .get_proxy_pool(id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    let raw = db
        .get_proxy_pool_raw_data(id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    Ok((Some(rec.created_at), Some(raw)))
}

pub(crate) async fn proxy_pools_get_route(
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
    match db.list_proxy_pools().await {
        Ok(items) => {
            let proxy_pools: Vec<Value> = items.into_iter().map(proxy_pool_json).collect();
            (StatusCode::OK, Json(json!({ "proxyPools": proxy_pools }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn proxy_pools_post_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let pool = upsert_proxy_pool_request(&state, &db, keys.as_ref(), None, value).await?;
        Ok::<Response, ApiError>(
            (StatusCode::CREATED, Json(json!({ "proxyPool": pool }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn proxy_pools_get_id_route(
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
    match db.get_proxy_pool(&id).await {
        Ok(Some(pool)) => (
            StatusCode::OK,
            Json(json!({ "proxyPool": proxy_pool_json(pool) })),
        )
            .into_response(),
        Ok(None) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn proxy_pools_put_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let pool = upsert_proxy_pool_request(&state, &db, keys.as_ref(), Some(&id), value).await?;
        Ok::<Response, ApiError>(
            (StatusCode::OK, Json(json!({ "proxyPool": pool }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn proxy_pools_delete_id_route(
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
    match db.delete_proxy_pool(&id).await {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}
