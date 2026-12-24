use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::privacy_policy::{invalid_policy_response, parse_privacy_policy_field};
use crate::shared::{
    db_core::ApiKeyInput,
    http::{
        ApiError, ProductionState, authenticate_production, authorize_mutation,
        clear_cookie_on_denied, format_epoch_utc, map_db_error, req_json_str, request_json,
    },
};

/// Gateway keys are only stored as a SHA-256 hash, so the key itself must carry
/// enough entropy. The dashboard generates keys well above this length.
const MIN_GATEWAY_KEY_CHARS: usize = 32;

pub(crate) async fn api_keys_get_route(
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
    let (day, _) = format_epoch_utc(state.clock.now());
    match db.list_api_key_metadata_with_usage(&day).await {
        Ok(keys) => (StatusCode::OK, Json(json!({ "apiKeys": keys }))).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn api_keys_post_route(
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
        let (_, timestamp) = format_epoch_utc(state.clock.now());
        let input = parse_api_key_post_input(&value, &timestamp)?;
        let limits = parse_limits(value.as_object().ok_or(ApiError::InvalidInput)?)?;
        db.upsert_api_key(keys.as_ref(), &input)
            .await
            .map_err(map_db_error)?;
        // Explicit limits (including null = unlimited) override the defaults.
        if limits.iter().any(Option::is_some) {
            db.update_api_key_metadata(&input.id, None, None, None, None, limits)
                .await
                .map_err(map_db_error)?;
        }
        Ok::<Response, ApiError>(
            (
                StatusCode::CREATED,
                Json(json!({
                    "apiKey": {
                        "id": input.id,
                        "name": input.name,
                        "isActive": input.is_active,
                        "accessRestricted": input.access_restricted,
                        "accessAllow": input.access_allow,
                        "createdAt": input.created_at,
                    }
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

fn parse_api_key_post_input(value: &Value, timestamp: &str) -> Result<ApiKeyInput, ApiError> {
    let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
    let id = req_json_str(obj, "id")?.to_owned();
    let name = req_json_str(obj, "name")?.to_owned();
    let plaintext_key = obj
        .get("plaintextKey")
        .or_else(|| obj.get("key"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| v.chars().count() >= MIN_GATEWAY_KEY_CHARS)
        .ok_or(ApiError::InvalidInput)?
        .to_owned();
    let is_active = obj.get("isActive").and_then(Value::as_bool).unwrap_or(true);
    let access_restricted = obj
        .get("accessRestricted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let access_allow = parse_access_allow(obj.get("accessAllow"))?;
    Ok(ApiKeyInput {
        id,
        plaintext_key,
        name,
        machine_id: None,
        is_active,
        created_at: timestamp.to_owned(),
        access_restricted,
        access_allow,
    })
}

fn parse_limits(
    obj: &serde_json::Map<String, Value>,
) -> Result<[Option<Option<i64>>; 5], ApiError> {
    let [daily, monthly, lifetime, rpm, concurrent] = [
        "dailyTokenLimit",
        "monthlyTokenLimit",
        "lifetimeTokenLimit",
        "rpmLimit",
        "concurrentLimit",
    ]
    .map(|field| match obj.get(field) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(value) => value
            .as_i64()
            .filter(|v| (1..=9_007_199_254_740_991).contains(v))
            .map(|v| Some(Some(v)))
            .ok_or(ApiError::InvalidInput),
    });
    Ok([daily?, monthly?, lifetime?, rpm?, concurrent?])
}

fn parse_access_allow(value: Option<&Value>) -> Result<Option<String>, ApiError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(Value::Array(arr)) => serde_json::to_string(arr)
            .map(Some)
            .map_err(|_| ApiError::InvalidInput),
        _ => Err(ApiError::InvalidInput),
    }
}

pub(crate) async fn api_keys_get_id_route(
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
    let (day, _) = format_epoch_utc(state.clock.now());
    match db.get_api_key_metadata_with_usage(&id, &day).await {
        Ok(Some(meta)) => (StatusCode::OK, Json(json!({ "apiKey": meta }))).into_response(),
        Ok(None) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn api_keys_put_id_route(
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
        let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
        let name = match obj.get("name") {
            None => None,
            Some(Value::String(s)) => Some(s.as_str()),
            _ => return Err(ApiError::InvalidInput),
        };
        let is_active = opt_json_bool(obj, "isActive")?;
        let access_restricted = opt_json_bool(obj, "accessRestricted")?;
        let access_allow_owned = if obj.contains_key("accessAllow") {
            Some(parse_access_allow(obj.get("accessAllow"))?)
        } else {
            None
        };
        let access_allow_ref = access_allow_owned.as_ref().map(|inner| inner.as_deref());
        let limits = parse_limits(obj)?;
        let policy = match parse_privacy_policy_field(obj) {
            Ok(policy) => policy,
            Err(error) => return Ok(invalid_policy_response(error)),
        };
        if let Some(policy) = policy
            && !db
                .set_api_key_privacy_policy(&id, policy.as_deref())
                .await
                .map_err(map_db_error)?
        {
            return Err(ApiError::NotFound);
        }
        let updated = db
            .update_api_key_metadata(
                &id,
                name,
                is_active,
                access_restricted,
                access_allow_ref,
                limits,
            )
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        Ok::<Response, ApiError>(
            (StatusCode::OK, Json(json!({ "apiKey": updated }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

fn opt_json_bool(
    obj: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<bool>, ApiError> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        _ => Err(ApiError::InvalidInput),
    }
}

pub(crate) async fn api_keys_delete_id_route(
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
    match db.delete_api_key(&id).await {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}
