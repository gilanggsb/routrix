use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

use crate::shared::{
    db_core::{Database, ProviderNodeInput, ProviderNodeRecord},
    http::{
        ApiError, ProductionState, authenticate_production, authorize_mutation,
        clear_cookie_on_denied, format_epoch_utc, map_db_error, map_outbound_error, req_json_str,
        request_json,
    },
    keys::ExternalKeyProvider,
    storage::redact_sensitive_json_fields,
};

use super::handlers::validate_outbound_data_urls;

fn provider_node_json(record: ProviderNodeRecord) -> Value {
    let mut data = record.data;
    redact_sensitive_json_fields(&mut data);
    json!({
        "id": record.id,
        "type": record.node_type,
        "name": record.name,
        "data": data,
        "createdAt": record.created_at,
        "updatedAt": record.updated_at,
    })
}

async fn upsert_provider_node_request(
    state: &ProductionState,
    db: &Database,
    key_provider: &dyn ExternalKeyProvider,
    path_id: Option<&str>,
    value: Value,
) -> Result<Value, ApiError> {
    let object = value.as_object().ok_or(ApiError::InvalidInput)?;
    let id = match path_id {
        Some(id) => id.to_owned(),
        None => req_json_str(object, "id")?.to_owned(),
    };
    let existing_created_at = match path_id {
        Some(_) => Some(
            db.get_provider_node(&id)
                .await
                .map_err(map_db_error)?
                .ok_or(ApiError::NotFound)?
                .created_at,
        ),
        None => None,
    };
    let node_type = req_json_str(object, "type")?.to_owned();
    let name = req_json_str(object, "name")?.to_owned();
    let data = extract_provider_node_data(object)?;

    let base_url = data
        .get("baseUrl")
        .and_then(Value::as_str)
        .ok_or(ApiError::InvalidInput)?;
    state
        .outbound
        .validate_target(base_url)
        .await
        .map_err(map_outbound_error)?;
    validate_outbound_data_urls(&state.outbound, &data).await?;

    let (_, now) = format_epoch_utc(state.clock.now());
    db.upsert_provider_node(
        key_provider,
        &ProviderNodeInput {
            id: id.clone(),
            node_type,
            name,
            data,
            created_at: existing_created_at.unwrap_or_else(|| now.clone()),
            updated_at: now,
        },
    )
    .await
    .map_err(map_db_error)?;
    let saved = db
        .get_provider_node(&id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    Ok(provider_node_json(saved))
}

pub(crate) async fn provider_nodes_get_route(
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
    match db.list_provider_nodes().await {
        Ok(nodes) => {
            let encoded: Vec<Value> = nodes.into_iter().map(provider_node_json).collect();
            (StatusCode::OK, Json(json!({ "nodes": encoded }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn provider_nodes_post_route(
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
        let node = upsert_provider_node_request(&state, &db, keys.as_ref(), None, value).await?;
        Ok::<Response, ApiError>(
            (StatusCode::CREATED, Json(json!({ "node": node }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn provider_nodes_put_id_route(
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
        let node =
            upsert_provider_node_request(&state, &db, keys.as_ref(), Some(&id), value).await?;
        Ok::<Response, ApiError>((StatusCode::OK, Json(json!({ "node": node }))).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn provider_nodes_delete_id_route(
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
    match db.delete_provider_node(&id).await {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

fn extract_provider_node_data(object: &Map<String, Value>) -> Result<Value, ApiError> {
    if let Some(data) = object.get("data") {
        if !data.is_object() {
            return Err(ApiError::InvalidInput);
        }
        return Ok(data.clone());
    }
    let base_url = req_json_str(object, "baseUrl")?;
    Ok(json!({ "baseUrl": base_url }))
}
