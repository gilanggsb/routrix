use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::shared::{
    db_core::{Database, DbError, ProviderConnectionInput, ProviderConnectionRecord},
    http::{
        ApiError, Authenticated, ProductionState, authenticate_production, authorize_mutation,
        clear_cookie_on_denied, format_epoch_utc, map_db_error, map_url_check_error, req_json_str,
        request_json,
    },
    keys::ExternalKeyProvider,
    outbound::OutboundClient,
    storage::{preserve_missing_sensitive_json_fields, redact_sensitive_json_fields},
};

use super::{
    credential_destination::{connection_update_moves_secret, lock_destination, require_reauth},
    custom_headers::{header_refs, validate_headers},
    prefix::{
        data_prefix, is_valid_prefix, prefix_already_has_connections, prefix_conflict,
        rename_conflict,
    },
    repo::collect_outbound_url_strings,
    test_results::TestSubject,
};

pub(crate) async fn validate_outbound_data_urls(
    outbound: &OutboundClient,
    data: &Value,
) -> Result<(), ApiError> {
    let mut urls = Vec::new();
    collect_outbound_url_strings(data, &mut urls).map_err(map_db_error)?;
    for url in urls {
        outbound
            .validate_target(&url)
            .await
            .map_err(map_url_check_error)?;
    }
    Ok(())
}

pub(crate) fn provider_connection_json(record: ProviderConnectionRecord) -> Value {
    let mut data = record.data;
    redact_sensitive_json_fields(&mut data);
    json!({
        "id": record.id,
        "provider": record.provider,
        "authType": record.auth_type,
        "name": record.name,
        "email": record.email,
        "priority": record.priority,
        "isActive": record.is_active,
        "data": data,
        "createdAt": record.created_at,
        "updatedAt": record.updated_at,
    })
}

fn parse_optional_connection_prefix(
    obj: &serde_json::Map<String, Value>,
) -> Result<Option<String>, ApiError> {
    match obj.get("prefix") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if is_valid_prefix(trimmed) {
                Ok(Some(trimmed.to_owned()))
            } else {
                Err(ApiError::InvalidInput)
            }
        }
        Some(_) => Err(ApiError::InvalidInput),
    }
}

async fn apply_first_connection_prefix(
    db: &Database,
    provider: &str,
    requested_prefix: Option<&str>,
) -> Result<Option<Response>, ApiError> {
    let existing_count = db
        .list_provider_connections_redacted()
        .await
        .map_err(map_db_error)?
        .iter()
        .filter(|conn| conn.provider == provider)
        .count();
    let current = db.effective_prefix(provider).await.map_err(map_db_error)?;
    if let Some(requested) = requested_prefix {
        if requested.eq_ignore_ascii_case(&current) {
            return Ok(None);
        }
        if existing_count > 0 {
            return Ok(Some(prefix_already_has_connections()));
        }
        if db
            .prefix_taken(provider, requested)
            .await
            .map_err(map_db_error)?
        {
            return Ok(Some(prefix_conflict()));
        }
        if !db
            .change_provider_prefix(provider, &current, requested)
            .await
            .map_err(map_db_error)?
        {
            return Ok(Some(rename_conflict()));
        }
        return Ok(None);
    }
    if existing_count == 0
        && let Some(node) = db.get_provider_node(provider).await.map_err(map_db_error)?
        && data_prefix(&node.data).is_none()
    {
        let auto = db
            .unique_auto_prefix(&node.id, &node.name, "node")
            .await
            .map_err(map_db_error)?;
        if !db
            .change_provider_prefix(&node.id, &current, &auto)
            .await
            .map_err(map_db_error)?
        {
            return Ok(Some(rename_conflict()));
        }
    }
    Ok(None)
}

async fn upsert_provider_connection_request(
    state: &ProductionState,
    authenticated: &Authenticated,
    headers: &HeaderMap,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    path_id: Option<&str>,
    value: Value,
) -> Result<Result<Value, Response>, ApiError> {
    let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
    let id = match path_id {
        Some(id) => id.to_owned(),
        None => req_json_str(obj, "id")?.to_owned(),
    };
    let requested_prefix = if path_id.is_none() {
        parse_optional_connection_prefix(obj)?
    } else {
        None
    };
    let (_, existing_raw) = load_existing_connection(db, path_id.is_some(), &id).await?;
    let data = obj.get("data").cloned().ok_or(ApiError::InvalidInput)?;
    if !data.is_object() {
        return Err(ApiError::InvalidInput);
    }
    validate_headers(&data["headers"])?;
    let mut merged_for_ssrf = data.clone();
    if let Some(raw_existing) = existing_raw.as_ref() {
        preserve_missing_sensitive_json_fields(raw_existing, &mut merged_for_ssrf);
    }
    validate_outbound_data_urls(&state.outbound, &merged_for_ssrf).await?;
    let (_, now) = format_epoch_utc(state.clock.now());
    let mut input = build_connection_input(obj, &id, data, None, now)?;
    let _destination = match path_id {
        Some(_) => {
            lock_destination(state, authenticated, headers, || {
                update_moves_secret(db, &input)
            })
            .await?
        }
        // A new connection carries only the secrets sent with it, except the
        // stored ones its headers refer to.
        None => {
            if !header_refs(&input.data["headers"]).is_empty() {
                require_reauth(state, authenticated, headers).await?;
            }
            state.credential_destination_lock.lock().await
        }
    };
    if path_id.is_none()
        && let Some(conflict) =
            apply_first_connection_prefix(db, &input.provider, requested_prefix.as_deref()).await?
    {
        return Ok(Err(conflict));
    }
    // Read again under the lock: the row may have changed since the check above.
    let (existing_created_at, existing_raw) =
        load_existing_connection(db, path_id.is_some(), &id).await?;
    if let Some(created_at) = existing_created_at {
        input.created_at = created_at;
    }
    let previous_provider = db
        .get_provider_connection_redacted(&id)
        .await
        .map_err(map_db_error)?
        .map(|record| record.provider);
    db.upsert_provider_connection_with_existing(keys, &input, existing_raw.as_ref())
        .await
        .map_err(map_db_error)?;
    state.invalidate_known_credentials();
    // Pausing and reordering keep the last test; new settings do not.
    let unchanged = path_id.is_some()
        && previous_provider.as_deref() == Some(input.provider.as_str())
        && db
            .get_provider_connection_raw_data(&id)
            .await
            .map_err(map_db_error)?
            == existing_raw;
    if !unchanged {
        db.forget_provider_test(TestSubject::Connection, &id).await;
    }
    let saved = db
        .get_provider_connection_redacted(&id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    Ok(Ok(provider_connection_json(saved)))
}

/// The response objects of `records`, each with its stored `lastTest`.
async fn connections_with_tests(
    db: &Database,
    records: Vec<ProviderConnectionRecord>,
) -> Result<Vec<Value>, DbError> {
    let mut items: Vec<Value> = records.into_iter().map(provider_connection_json).collect();
    db.attach_provider_tests(TestSubject::Connection, &mut items)
        .await?;
    Ok(items)
}

async fn update_moves_secret(
    db: &Database,
    input: &ProviderConnectionInput,
) -> Result<bool, ApiError> {
    let stored = db
        .get_provider_connection_redacted(&input.id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    let stored_data = db
        .get_provider_connection_raw_data(&input.id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    let nodes = db.list_provider_nodes().await.map_err(map_db_error)?;
    let mut merged = input.data.clone();
    preserve_missing_sensitive_json_fields(&stored_data, &mut merged);
    Ok(connection_update_moves_secret(
        (&stored.provider, &stored_data),
        (&input.provider, &merged),
        &nodes,
    ))
}

async fn load_existing_connection(
    db: &Database,
    is_update: bool,
    id: &str,
) -> Result<(Option<String>, Option<Value>), ApiError> {
    if !is_update {
        return Ok((None, None));
    }
    let rec = db
        .get_provider_connection_redacted(id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    let raw = db
        .get_provider_connection_raw_data(id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    Ok((Some(rec.created_at), Some(raw)))
}

fn build_connection_input(
    obj: &serde_json::Map<String, Value>,
    id: &str,
    data: Value,
    existing_created_at: Option<String>,
    now: String,
) -> Result<ProviderConnectionInput, ApiError> {
    let provider = req_json_str(obj, "provider")?.to_owned();
    let auth_type = obj
        .get("authType")
        .and_then(Value::as_str)
        .unwrap_or("apikey")
        .to_owned();
    let name = req_json_str(obj, "name")?.to_owned();
    let email = obj.get("email").and_then(Value::as_str).map(str::to_owned);
    let priority = obj.get("priority").and_then(Value::as_i64).unwrap_or(1);
    let is_active = obj.get("isActive").and_then(Value::as_bool).unwrap_or(true);
    let created_at = existing_created_at.unwrap_or_else(|| now.clone());
    Ok(ProviderConnectionInput {
        id: id.to_owned(),
        provider,
        auth_type,
        name,
        email,
        priority,
        is_active,
        data,
        created_at,
        updated_at: now,
    })
}

pub(crate) async fn providers_get_route(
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
    let listed =
        async { connections_with_tests(&db, db.list_provider_connections_redacted().await?).await }
            .await;
    match listed {
        Ok(connections) => {
            (StatusCode::OK, Json(json!({ "connections": connections }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn providers_post_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let authenticated = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return error.into_response(),
    };
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let connection = upsert_provider_connection_request(
            &state,
            &authenticated,
            &headers,
            &db,
            keys.as_ref(),
            None,
            value,
        )
        .await?;
        Ok::<Response, ApiError>(match connection {
            Ok(connection) => (
                StatusCode::CREATED,
                Json(json!({ "connection": connection })),
            )
                .into_response(),
            Err(conflict) => conflict,
        })
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn providers_get_id_route(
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
    let found = async {
        let record = db.get_provider_connection_redacted(&id).await?;
        connections_with_tests(&db, record.into_iter().collect()).await
    }
    .await;
    match found.map(|mut items| items.pop()) {
        Ok(Some(connection)) => {
            (StatusCode::OK, Json(json!({ "connection": connection }))).into_response()
        }
        Ok(None) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn providers_put_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let authenticated = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return error.into_response(),
    };
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let connection = upsert_provider_connection_request(
            &state,
            &authenticated,
            &headers,
            &db,
            keys.as_ref(),
            Some(&id),
            value,
        )
        .await?;
        Ok::<Response, ApiError>(match connection {
            Ok(connection) => {
                (StatusCode::OK, Json(json!({ "connection": connection }))).into_response()
            }
            Err(conflict) => conflict,
        })
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn providers_delete_id_route(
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
    let deleted = db.delete_provider_connection(&id).await;
    state.invalidate_known_credentials();
    match deleted {
        Ok(true) => {
            db.forget_provider_test(TestSubject::Connection, &id).await;
            (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response()
        }
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}
