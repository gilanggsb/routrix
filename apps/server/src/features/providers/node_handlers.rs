use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

use crate::shared::{
    db_core::{Database, DbError, ProviderNodeInput, ProviderNodeRecord},
    http::{
        ApiError, Authenticated, ProductionState, authenticate_production, authorize_mutation,
        clear_cookie_on_denied, format_epoch_utc, map_db_error, map_url_check_error, req_json_str,
        request_json,
    },
    keys::ExternalKeyProvider,
    storage::redact_sensitive_json_fields,
};

use super::{
    credential_destination::{lock_destination, node_change_moves_secret},
    handlers::validate_outbound_data_urls,
    prefix::{data_prefix, is_valid_prefix, prefix_conflict, rename_conflict},
    test_results::TestSubject,
};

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

/// Whether replacing node `id` with `next` (`None` deletes it) moves a stored secret.
async fn write_moves_secret(
    db: &Database,
    id: &str,
    next: Option<&ProviderNodeInput>,
) -> Result<bool, ApiError> {
    let connections = db
        .list_provider_connections_redacted()
        .await
        .map_err(map_db_error)?;
    let before = db.list_provider_nodes().await.map_err(map_db_error)?;
    let mut after: Vec<ProviderNodeRecord> = before
        .iter()
        .filter(|node| node.id != id)
        .cloned()
        .collect();
    if let Some(input) = next {
        after.push(ProviderNodeRecord {
            id: input.id.clone(),
            node_type: input.node_type.clone(),
            name: input.name.clone(),
            data: input.data.clone(),
            created_at: input.created_at.clone(),
            updated_at: input.updated_at.clone(),
        });
    }
    Ok(node_change_moves_secret(&connections, &before, &after))
}

async fn upsert_provider_node_request(
    state: &ProductionState,
    authenticated: &Authenticated,
    headers: &HeaderMap,
    db: &Database,
    key_provider: &dyn ExternalKeyProvider,
    path_id: Option<&str>,
    value: Value,
) -> Result<Result<Value, Response>, ApiError> {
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
    if let Some(explicit) = data_prefix(&data)
        && !is_valid_prefix(explicit)
    {
        return Err(ApiError::InvalidInput);
    }

    let base_url = data
        .get("baseUrl")
        .and_then(Value::as_str)
        .ok_or(ApiError::InvalidInput)?;
    state
        .outbound
        .validate_target(base_url)
        .await
        .map_err(map_url_check_error)?;
    validate_outbound_data_urls(&state.outbound, &data).await?;

    let (_, now) = format_epoch_utc(state.clock.now());
    let mut input = ProviderNodeInput {
        id: id.clone(),
        node_type,
        name,
        data,
        created_at: existing_created_at.unwrap_or_else(|| now.clone()),
        updated_at: now,
    };
    let _destination = lock_destination(state, authenticated, headers, || {
        write_moves_secret(db, &input.id, Some(&input))
    })
    .await?;
    let current = db.get_provider_node(&id).await.map_err(map_db_error)?;
    let old_prefix = db.effective_prefix(&id).await.map_err(map_db_error)?;
    if data_prefix(&input.data).is_none() {
        let auto = db
            .unique_auto_prefix(&id, &input.name, "node")
            .await
            .map_err(map_db_error)?;
        input.data["prefix"] = Value::String(auto);
    }
    // Only a changed prefix is checked, so older duplicates can still be edited.
    let new_prefix = data_prefix(&input.data);
    let changed = new_prefix.filter(|prefix| !prefix.eq_ignore_ascii_case(&old_prefix));
    if let Some(prefix) = changed
        && db.prefix_taken(&id, prefix).await.map_err(map_db_error)?
    {
        return Ok(Err(prefix_conflict()));
    }
    // Saved models move only when this update changes the node's own prefix.
    let url_changed = path_id.is_none()
        || current
            .as_ref()
            .is_none_or(|current| current.data["baseUrl"] != input.data["baseUrl"]);
    let prefix_changed = current.is_some()
        && path_id.is_some()
        && !old_prefix.eq_ignore_ascii_case(new_prefix.unwrap_or(&id));
    let old = [old_prefix.as_str(), id.as_str()];
    let rename = prefix_changed.then(|| (&old[..], new_prefix.unwrap_or(&id)));
    if !db
        .upsert_provider_node_renaming(key_provider, &input, rename)
        .await
        .map_err(map_db_error)?
    {
        return Ok(Err(rename_conflict()));
    }
    // A new address makes the old results of the node and its connections stale.
    if url_changed {
        db.forget_provider_test(TestSubject::Node, &id).await;
        let connections = db
            .list_provider_connections_redacted()
            .await
            .map_err(map_db_error)?;
        for connection in connections.iter().filter(|item| item.provider == id) {
            db.forget_provider_test(TestSubject::Connection, &connection.id)
                .await;
        }
    }
    let saved = db
        .get_provider_node(&id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    Ok(Ok(provider_node_json(saved)))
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
    let listed = async {
        let nodes = db.list_provider_nodes().await?;
        let mut items: Vec<Value> = nodes.into_iter().map(provider_node_json).collect();
        db.attach_provider_tests(TestSubject::Node, &mut items)
            .await?;
        Ok::<_, DbError>(items)
    }
    .await;
    match listed {
        Ok(nodes) => (StatusCode::OK, Json(json!({ "nodes": nodes }))).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn provider_nodes_post_route(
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
        let node = upsert_provider_node_request(
            &state,
            &authenticated,
            &headers,
            &db,
            keys.as_ref(),
            None,
            value,
        )
        .await?;
        Ok::<Response, ApiError>(match node {
            Ok(node) => (StatusCode::CREATED, Json(json!({ "node": node }))).into_response(),
            Err(conflict) => conflict,
        })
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
        let node = upsert_provider_node_request(
            &state,
            &authenticated,
            &headers,
            &db,
            keys.as_ref(),
            Some(&id),
            value,
        )
        .await?;
        Ok::<Response, ApiError>(match node {
            Ok(node) => (StatusCode::OK, Json(json!({ "node": node }))).into_response(),
            Err(conflict) => conflict,
        })
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn provider_nodes_delete_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let authenticated = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return error.into_response(),
    };
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    // Deleting a node can uncover another destination for a linked connection.
    let _destination = match lock_destination(&state, &authenticated, &headers, || {
        write_moves_secret(&db, &id, None)
    })
    .await
    {
        Ok(guard) => guard,
        Err(error) => return error.into_response(),
    };
    match db.delete_provider_node(&id).await {
        Ok(true) => {
            db.forget_provider_test(TestSubject::Node, &id).await;
            (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response()
        }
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
