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
        ApiError, ProductionState, authorize_mutation, map_db_error, map_outbound_error,
        map_url_check_error, opt_json_non_empty_str, req_json_str, request_json,
    },
    keys::ExternalKeyProvider,
    outbound::{OutboundRequest, PinnedTarget},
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
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let object = value.as_object().ok_or(ApiError::InvalidInput)?;
        let (target, extra_headers) =
            resolve_validation_target(&state, &db, keys.as_ref(), object).await?;
        let target_url = target.url.to_string();
        let mut response = state
            .outbound
            .execute_pinned(
                target,
                OutboundRequest::get(target_url.clone()).with_headers(extra_headers.clone()),
            )
            .await
            .map_err(map_outbound_error)?;
        let mut fallback_base_status = None;
        // Many OpenAI-compatible bases answer 403/405/3xx on the bare URL
        // (e.g. nginx forbids `/v1/`), so any non-success falls back to `/models`.
        if !response.status.is_success()
            && let Some(models_url) = models_fallback_url(&target_url)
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
                    OutboundRequest::get(models_url).with_headers(extra_headers),
                )
                .await
                .map_err(map_outbound_error)?;
        }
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
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn resolve_validation_target(
    state: &ProductionState,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    object: &Map<String, Value>,
) -> Result<(PinnedTarget, Vec<(String, String)>), ApiError> {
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
    let target_url = if let Some(id) = node_id {
        resolve_node_validation_url(state, db, id).await?
    } else if let Some(id) = connection_id {
        resolve_connection_validation_url(state, db, keys, id, &mut request_headers).await?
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
    Ok((pinned_target, request_headers))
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
) -> Result<String, ApiError> {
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
    resolve_connection_base_url(&conn.provider, Some(conn_obj), &nodes)
        .ok_or(ApiError::InvalidInput)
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
