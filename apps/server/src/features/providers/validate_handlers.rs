use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

use crate::features::models::candidate_repo::resolve_connection_base_url;
use crate::shared::{
    db_core::Database,
    http::{
        ApiError, ProductionState, authorize_mutation, format_epoch_utc, map_db_error,
        map_outbound_error, map_url_check_error, opt_json_non_empty_str, req_json_str,
        request_json,
    },
    keys::ExternalKeyProvider,
    outbound::{OutboundRequest, PinnedTarget},
};

use super::{
    credential_destination::require_reauth,
    custom_headers::{header_refs, resolve_headers, validate_headers},
    test_results::TestSubject,
};

pub(crate) async fn provider_nodes_validate_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    validate_outbound_endpoint_route(state, headers, request).await
}

pub(crate) async fn providers_validate_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    validate_outbound_endpoint_route(state, headers, request).await
}

async fn validate_outbound_endpoint_route(
    state: ProductionState,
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
    // Set when a saved connection or node is tested as stored.
    let mut subject = None;
    let mut outcome = None;
    let result = async {
        let value = request_json(request).await?;
        let object = value.as_object().ok_or(ApiError::InvalidInput)?;
        // Draft headers replace the stored ones. Their destination is not a
        // saved one, so a reference needs the password.
        let draft = object.get("headers").filter(|value| !value.is_null());
        if let Some(draft) = draft {
            validate_headers(draft)?;
            if !header_refs(draft).is_empty() {
                require_reauth(&state, &authenticated, &headers).await?;
            }
        }
        if draft.is_none() && opt_json_non_empty_str(object, "apiKey")?.is_none() {
            subject = tested_subject(object)?;
        }
        let (target, extra_headers, stored) =
            resolve_validation_target(&state, &db, keys.as_ref(), object).await?;
        let custom = match resolve_headers(&db, keys.as_ref(), draft.unwrap_or(&stored)).await {
            Ok(custom) => custom.headers,
            Err(error) => {
                outcome = Some((None, "a custom header could not be resolved"));
                return Ok(error.into_response());
            }
        };
        let target_url = target.url.to_string();
        let fallback_models_url = models_fallback_url(&target_url);
        let mut initial_request = OutboundRequest::get(target_url.clone())
            .with_headers(extra_headers.clone())
            .with_custom_headers(custom.clone());
        // When a `/models` fallback exists, inspect the bare URL without following
        // redirects so a `301 /v1 -> /v1/` + `308 /v1/ -> /v1` loop falls back cleanly
        // instead of hitting max_redirects -> 400.
        if fallback_models_url.is_some() {
            initial_request = initial_request.with_max_redirects(0);
        }
        let mut response = state
            .outbound
            .execute_pinned(target, initial_request)
            .await
            .map_err(map_outbound_error)?;
        let mut fallback_base_status = None;
        // Many OpenAI-compatible bases answer 403/405/3xx on the bare URL
        // (e.g. nginx forbids `/v1/`), so any non-success falls back to `/models`.
        if !response.status.is_success()
            && let Some(models_url) = fallback_models_url
        {
            fallback_base_status = Some(response.status.as_u16());
            let models_target = state
                .outbound
                .validate_target(&models_url)
                .await
                .map_err(map_outbound_error)?;
            response = state
                .outbound
                .execute_pinned(
                    models_target,
                    OutboundRequest::get(models_url)
                        .with_headers(extra_headers)
                        .with_custom_headers(custom),
                )
                .await
                .map_err(map_outbound_error)?;
        }
        outcome = Some((Some(response.status.as_u16()), ""));
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "valid": response.status.is_success(),
                    "status": response.status.as_u16(),
                    "fallback": fallback_base_status.map(|_| "models"),
                    "baseStatus": fallback_base_status,
                })),
            )
                .into_response(),
        )
    }
    .await;
    // A missing row or a server fault says nothing about the connection.
    if let Err(
        error @ (ApiError::InvalidInput
        | ApiError::BadGateway
        | ApiError::HostNotFound
        | ApiError::GatewayTimeout),
    ) = &result
    {
        outcome = Some((None, error.message()));
    }
    if let (Some((kind, id)), Some((status, error))) = (subject, outcome) {
        let (_, now) = format_epoch_utc(state.clock.now());
        db.record_provider_test(kind, &id, &now, status, error)
            .await;
    }
    result.unwrap_or_else(IntoResponse::into_response)
}

/// The saved row a validate request tests, when it names exactly one.
fn tested_subject(object: &Map<String, Value>) -> Result<Option<(TestSubject, String)>, ApiError> {
    let node_id = opt_json_non_empty_str(object, "nodeId")?;
    let connection_id = opt_json_non_empty_str(object, "connectionId")?;
    if ["baseUrl", "url"]
        .iter()
        .any(|key| object.get(*key).is_some_and(|value| !value.is_null()))
    {
        return Ok(None);
    }
    Ok(match (node_id, connection_id) {
        (Some(id), None) => Some((TestSubject::Node, id.to_owned())),
        (None, Some(id)) => Some((TestSubject::Connection, id.to_owned())),
        _ => None,
    })
}

async fn resolve_validation_target(
    state: &ProductionState,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    object: &Map<String, Value>,
) -> Result<(PinnedTarget, Vec<(String, String)>, Value), ApiError> {
    let node_id = opt_json_non_empty_str(object, "nodeId")?;
    let connection_id = opt_json_non_empty_str(object, "connectionId")?;
    let direct_base_url = opt_json_non_empty_str(object, "baseUrl")?;
    let direct_url = opt_json_non_empty_str(object, "url")?;

    let source_count = usize::from(node_id.is_some())
        + usize::from(connection_id.is_some())
        + usize::from(direct_base_url.is_some())
        + usize::from(direct_url.is_some());
    if source_count != 1 {
        return Err(ApiError::InvalidInput);
    }

    let mut request_headers = Vec::new();
    let mut stored_custom = Value::Null;
    let target_url = if let Some(id) = node_id {
        resolve_node_validation_url(state, db, id).await?
    } else if let Some(id) = connection_id {
        let (url, custom) =
            resolve_connection_validation_url(state, db, keys, id, &mut request_headers).await?;
        stored_custom = custom;
        url
    } else {
        direct_base_url
            .or(direct_url)
            .ok_or(ApiError::InvalidInput)?
            .to_owned()
    };

    if let Some(api_key) = opt_json_non_empty_str(object, "apiKey")? {
        request_headers.retain(|(k, _)| !k.eq_ignore_ascii_case("authorization"));
        request_headers.push(("Authorization".to_owned(), format!("Bearer {api_key}")));
    }
    let pinned_target = state
        .outbound
        .validate_target(&target_url)
        .await
        .map_err(map_url_check_error)?;
    Ok((pinned_target, request_headers, stored_custom))
}

async fn resolve_node_validation_url(
    state: &ProductionState,
    db: &Database,
    id: &str,
) -> Result<String, ApiError> {
    let node = db
        .get_provider_node(id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    let node_obj = node.data.as_object().ok_or(ApiError::InvalidInput)?;
    if let Some(proxy_url) = opt_json_non_empty_str(node_obj, "proxyUrl")? {
        state
            .outbound
            .validate_target(proxy_url)
            .await
            .map_err(map_url_check_error)?;
    }
    Ok(req_json_str(node_obj, "baseUrl")?.to_owned())
}

async fn resolve_connection_validation_url(
    state: &ProductionState,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    id: &str,
    request_headers: &mut Vec<(String, String)>,
) -> Result<(String, Value), ApiError> {
    let conn = db
        .get_provider_connection_decrypted(keys, id, false)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    let conn_obj = conn.data.as_object().ok_or(ApiError::InvalidInput)?;
    if let Some(proxy_url) = opt_json_non_empty_str(conn_obj, "proxyUrl")? {
        state
            .outbound
            .validate_target(proxy_url)
            .await
            .map_err(map_url_check_error)?;
    }
    if let Some(api_key) = opt_json_non_empty_str(conn_obj, "apiKey")? {
        request_headers.push(("Authorization".to_owned(), format!("Bearer {api_key}")));
    }
    let nodes = db.list_provider_nodes().await.map_err(map_db_error)?;
    let url = resolve_connection_base_url(&conn.provider, Some(conn_obj), &nodes)
        .ok_or(ApiError::InvalidInput)?;
    Ok((url, conn.data["headers"].clone()))
}

fn models_fallback_url(target_url: &str) -> Option<String> {
    if target_url.contains('?') || target_url.contains('#') {
        return None;
    }
    let trimmed = target_url.trim_end_matches('/');
    if trimmed.is_empty() || trimmed.to_ascii_lowercase().ends_with("/models") {
        return None;
    }
    Some(format!("{trimmed}/models"))
}
