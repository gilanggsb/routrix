use axum::{
    Json,
    extract::{FromRequestParts, Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

use super::meta::CAPABILITIES;
use super::repo::MAX_BULK_DELETE_ALIASES;
use crate::shared::http::{
    ApiError, ProductionState, authenticate_production, authenticate_v1_api_key,
    authorize_mutation, clear_cookie_on_denied, format_epoch_utc, map_db_error, request_json,
    strict_alias_object,
};

pub(crate) async fn production_alias_get_route(
    State(state): State<ProductionState>,
    request: Request,
) -> Response {
    if let Err(error) = authenticate_production(&state, request.headers()) {
        return clear_cookie_on_denied(&state, request.headers(), error);
    }
    let (mut parts, _) = request.into_parts();
    let alias = match Path::<String>::from_request_parts(&mut parts, &()).await {
        Ok(Path(alias)) => alias,
        Err(_) => return ApiError::InvalidInput.into_response(),
    };
    if let Some(db) = state.db.as_ref() {
        return match db.get_alias(&alias).await {
            Ok(Some(model)) => (
                StatusCode::OK,
                Json(json!({"alias": alias, "model": model})),
            )
                .into_response(),
            Ok(None) => ApiError::NotFound.into_response(),
            Err(error) => map_db_error(error).into_response(),
        };
    }
    match state.aliases.resolve_alias(&alias) {
        Ok(model) => (
            StatusCode::OK,
            Json(json!({"alias": alias, "model": model})),
        )
            .into_response(),
        Err(error) => error.into_response(),
    }
}

pub(crate) async fn production_alias_put_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let result = async {
        let mut value = request_json(request).await?;
        let capabilities = take_capabilities(&mut value)?;
        let object = strict_alias_object(&value)?;
        let alias = object
            .get("alias")
            .and_then(Value::as_str)
            .ok_or(ApiError::InvalidInput)?;
        let model = object
            .get("model")
            .and_then(Value::as_str)
            .ok_or(ApiError::InvalidInput)?;
        if let Some(db) = state.db.as_ref() {
            db.set_alias(alias, model).await.map_err(map_db_error)?;
            if let Some(capabilities) = capabilities {
                db.set_model_capabilities(model, &capabilities)
                    .await
                    .map_err(map_db_error)?;
            }
        } else {
            state.aliases.set_model_alias(alias, model)?;
        }
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({"alias": alias, "model": model})),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

/// Removes the optional `capabilities` list from an alias body.
fn take_capabilities(value: &mut Value) -> Result<Option<Vec<&'static str>>, ApiError> {
    let Some(raw) = value
        .as_object_mut()
        .and_then(|object| object.remove("capabilities"))
    else {
        return Ok(None);
    };
    raw.as_array()
        .ok_or(ApiError::InvalidInput)?
        .iter()
        .map(|item| {
            CAPABILITIES
                .into_iter()
                .find(|known| item.as_str() == Some(*known))
                .ok_or(ApiError::InvalidInput)
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

pub(crate) async fn models_get_route(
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
    let aliases = match db.list_aliases().await {
        Ok(items) => items,
        Err(error) => return map_db_error(error).into_response(),
    };
    let models = match db.list_available_model_ids().await {
        Ok(items) => items,
        Err(error) => return map_db_error(error).into_response(),
    };
    let custom_models = match db.list_custom_model_entries().await {
        Ok(items) => items,
        Err(error) => return map_db_error(error).into_response(),
    };
    let listed = aliases
        .iter()
        .map(|(_, model)| model.as_str())
        .chain(models.iter().map(String::as_str));
    let model_meta = match db.model_meta_for(listed).await {
        Ok(items) => items,
        Err(error) => return map_db_error(error).into_response(),
    };
    let provider_prefixes = match db.list_provider_prefixes().await {
        Ok(items) => items,
        Err(error) => return map_db_error(error).into_response(),
    };
    let alias_map: Map<String, Value> = aliases
        .into_iter()
        .map(|(alias, model)| (alias, Value::String(model)))
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "aliases": Value::Object(alias_map),
            "models": models,
            "customModels": custom_models,
            "modelMeta": model_meta,
            "providerPrefixes": provider_prefixes,
        })),
    )
        .into_response()
}

async fn delete_alias_by_name(state: &ProductionState, alias: &str) -> Response {
    let Some(db) = state.db.as_ref() else {
        return ApiError::Unavailable.into_response();
    };
    match db.delete_alias(alias).await {
        Ok(true) => (
            StatusCode::OK,
            Json(json!({ "deleted": true, "alias": alias })),
        )
            .into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn production_alias_delete_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let query_alias = request.uri().query().and_then(|q| {
        url::form_urlencoded::parse(q.as_bytes())
            .find(|(k, _)| k == "alias")
            .map(|(_, v)| v.into_owned())
    });
    let alias = if let Some(a) = query_alias {
        a
    } else {
        let value = match request_json(request).await {
            Ok(val) => val,
            Err(error) => return error.into_response(),
        };
        let Some(alias) = value
            .as_object()
            .and_then(|obj| obj.get("alias"))
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return ApiError::InvalidInput.into_response();
        };
        alias
    };
    delete_alias_by_name(&state, &alias).await
}

pub(crate) async fn production_alias_delete_path_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(alias): Path<String>,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    delete_alias_by_name(&state, &alias).await
}

fn parse_bulk_delete_payload(value: &Value) -> Result<(Vec<String>, bool), ApiError> {
    let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
    for key in obj.keys() {
        if key != "aliases" && key != "cleanupReferences" {
            return Err(ApiError::InvalidInput);
        }
    }
    let raw_aliases = obj
        .get("aliases")
        .and_then(Value::as_array)
        .ok_or(ApiError::InvalidInput)?;
    if raw_aliases.is_empty() || raw_aliases.len() > MAX_BULK_DELETE_ALIASES {
        return Err(ApiError::InvalidInput);
    }
    let mut aliases = Vec::with_capacity(raw_aliases.len());
    for item in raw_aliases {
        let alias = item.as_str().ok_or(ApiError::InvalidInput)?;
        if alias.trim().is_empty() {
            return Err(ApiError::InvalidInput);
        }
        aliases.push(alias.to_owned());
    }
    let cleanup_references = match obj.get("cleanupReferences") {
        None => false,
        Some(flag) => flag.as_bool().ok_or(ApiError::InvalidInput)?,
    };
    Ok((aliases, cleanup_references))
}

pub(crate) async fn production_aliases_bulk_delete_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let Some(db) = state.db.as_ref() else {
        return ApiError::Unavailable.into_response();
    };
    let value = match request_json(request).await {
        Ok(val) => val,
        Err(error) => return error.into_response(),
    };
    let (aliases, cleanup_references) = match parse_bulk_delete_payload(&value) {
        Ok(parsed) => parsed,
        Err(error) => return error.into_response(),
    };
    let (_, timestamp) = format_epoch_utc(state.clock.now());
    match db
        .delete_aliases_bulk(&aliases, cleanup_references, &timestamp)
        .await
    {
        Ok(result) => (
            StatusCode::OK,
            Json(json!({
                "deleted": result.deleted,
                "deletedCount": result.deleted.len(),
                "notFound": result.not_found,
                "removedAliases": result.removed_aliases,
                "updatedCombos": result.updated_combos,
            })),
        )
            .into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn filtered_models_for_api_key(
    state: &ProductionState,
    headers: &HeaderMap,
) -> Result<Vec<String>, ApiError> {
    let (db, _, key_record) = authenticate_v1_api_key(state, headers).await?;
    let models = db.list_available_model_ids().await.map_err(map_db_error)?;
    Ok(models
        .into_iter()
        .filter(|id| key_record.allows_model(id))
        .collect())
}

pub(crate) async fn v1_models_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    let models = match filtered_models_for_api_key(&state, &headers).await {
        Ok(items) => items,
        Err(error) => return error.into_response(),
    };
    let data: Vec<Value> = models
        .into_iter()
        .map(|id| json!({ "id": id, "object": "model" }))
        .collect();
    (
        StatusCode::OK,
        Json(json!({ "object": "list", "data": data })),
    )
        .into_response()
}

pub(crate) async fn v1_models_info_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    let models = match filtered_models_for_api_key(&state, &headers).await {
        Ok(items) => items,
        Err(error) => return error.into_response(),
    };
    let list: Vec<Value> = models
        .into_iter()
        .map(|id| json!({ "id": id, "object": "model", "owned_by": "routrix" }))
        .collect();
    (
        StatusCode::OK,
        Json(json!({ "object": "list", "models": list })),
    )
        .into_response()
}

pub(crate) async fn v1beta_models_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    let models = match filtered_models_for_api_key(&state, &headers).await {
        Ok(items) => items,
        Err(error) => return error.into_response(),
    };
    let list: Vec<Value> = models
        .into_iter()
        .map(|id| json!({ "name": format!("models/{id}"), "displayName": id }))
        .collect();
    (StatusCode::OK, Json(json!({ "models": list }))).into_response()
}
