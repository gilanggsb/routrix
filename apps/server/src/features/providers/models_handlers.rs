use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

use crate::{
    features::{
        models::meta::{capabilities_from_id, capabilities_from_metadata, family_from_id},
        proxy_pools::resolve_candidate_proxy,
    },
    outbound::{OutboundProxyConfig, OutboundRequest},
    shared::{
        db_core::{ProviderNodeRecord, default_provider_base_url},
        http::{
            ApiError, ProductionState, authenticate_production, clear_cookie_on_denied,
            map_db_error, map_outbound_error,
        },
    },
    translate::FormatLabel,
};

use super::custom_headers::resolve_headers;

pub(crate) async fn providers_models_get_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    import_provider_models(&state, &id)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn import_provider_models(state: &ProductionState, id: &str) -> Result<Response, ApiError> {
    let (db, keys) = state.persistence()?;
    let conn = db
        .get_provider_connection_decrypted(keys.as_ref(), id, false)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    let nodes = db.list_provider_nodes().await.map_err(map_db_error)?;
    let active_pools = db
        .list_active_proxy_endpoints(keys.as_ref())
        .await
        .map_err(map_db_error)?;

    let data_obj = conn.data.as_object();
    let linked_node = find_linked_node(&conn.provider, data_obj, &nodes);
    let base_url = resolve_base_url(&conn.provider, data_obj, linked_node)?;
    let models_url = build_models_url(&base_url)?;
    let target = state
        .outbound
        .validate_target(&models_url)
        .await
        .map_err(map_outbound_error)?;

    let custom = match resolve_headers(&db, keys.as_ref(), &conn.data["headers"]).await {
        Ok(custom) => custom,
        Err(error) => return Ok(error.into_response()),
    };
    let req = build_models_request(
        state,
        &models_url,
        resolve_format(&conn.provider, linked_node),
        extract_connection_api_key(data_obj),
        resolve_candidate_proxy(data_obj, &active_pools),
    )
    .await?
    .with_custom_headers(custom.headers);

    let response = state
        .outbound
        .execute_pinned(target, req)
        .await
        .map_err(map_outbound_error)?;
    if !response.status.is_success() {
        return Err(ApiError::BadGateway);
    }
    let payload: Value =
        serde_json::from_slice(&response.body).map_err(|_| ApiError::BadGateway)?;
    let models = extract_models(&payload);
    Ok((
        axum::http::StatusCode::OK,
        Json(json!({ "models": models })),
    )
        .into_response())
}

fn find_linked_node<'a>(
    provider: &str,
    data_obj: Option<&Map<String, Value>>,
    nodes: &'a [ProviderNodeRecord],
) -> Option<&'a ProviderNodeRecord> {
    if let Some(node_id) = data_obj.and_then(|obj| obj.get("nodeId").and_then(Value::as_str))
        && let Some(node) = nodes.iter().find(|n| n.id == node_id)
    {
        return Some(node);
    }
    nodes.iter().find(|n| n.id == provider)
}

fn resolve_base_url(
    provider: &str,
    data_obj: Option<&Map<String, Value>>,
    linked_node: Option<&ProviderNodeRecord>,
) -> Result<String, ApiError> {
    data_obj
        .and_then(|obj| {
            obj.get("baseUrl")
                .or_else(|| obj.get("url"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    obj.get("providerSpecificData")
                        .and_then(Value::as_object)
                        .and_then(|s| s.get("baseUrl").and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
        })
        .or_else(|| {
            linked_node
                .and_then(|node| node.data.get("baseUrl").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| default_provider_base_url(provider).map(str::to_owned))
        .ok_or(ApiError::InvalidInput)
}

fn build_models_url(base_url: &str) -> Result<String, ApiError> {
    if base_url.contains('?') || base_url.contains('#') {
        return Err(ApiError::InvalidInput);
    }
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(ApiError::InvalidInput);
    }
    if trimmed.to_ascii_lowercase().ends_with("/models") {
        Ok(trimmed.to_owned())
    } else {
        Ok(format!("{trimmed}/models"))
    }
}

fn extract_connection_api_key(data_obj: Option<&Map<String, Value>>) -> Option<String> {
    data_obj.and_then(|obj| {
        obj.get("apiKey")
            .or_else(|| obj.get("accessToken"))
            .and_then(Value::as_str)
            .or_else(|| {
                obj.get("token")
                    .and_then(|t| t.get("accessToken"))
                    .and_then(Value::as_str)
            })
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    })
}

fn resolve_format(provider: &str, linked_node: Option<&ProviderNodeRecord>) -> FormatLabel {
    let direct = FormatLabel::from_provider(provider);
    if direct != FormatLabel::OpenAi {
        return direct;
    }
    linked_node
        .map(|node| FormatLabel::from_provider(&node.node_type))
        .unwrap_or(direct)
}

async fn build_models_request(
    state: &ProductionState,
    models_url: &str,
    format: FormatLabel,
    api_key: Option<String>,
    proxy: Option<crate::shared::db_core::ProxyEndpointConfig>,
) -> Result<OutboundRequest, ApiError> {
    let mut headers = Vec::new();
    if let Some(key) = api_key {
        if format == FormatLabel::Claude {
            headers.push(("x-api-key".to_owned(), key));
            headers.push(("anthropic-version".to_owned(), "2023-06-01".to_owned()));
        } else {
            headers.push(("Authorization".to_owned(), format!("Bearer {key}")));
        }
    }
    let mut req = OutboundRequest::get(models_url.to_owned()).with_headers(headers);
    if let Some(proxy_cfg) = proxy {
        let proxy_target = state
            .outbound
            .validate_target(&proxy_cfg.url)
            .await
            .map_err(map_outbound_error)?;
        let outbound_proxy = OutboundProxyConfig::with_basic_auth(
            proxy_target,
            proxy_cfg.username.as_deref(),
            proxy_cfg.password.as_deref(),
        )
        .map_err(map_outbound_error)?;
        req = req.with_proxy(outbound_proxy);
    }
    Ok(req)
}

fn extract_models(payload: &Value) -> Vec<Value> {
    let items = if let Some(arr) = payload.as_array() {
        arr.as_slice()
    } else if let Some(obj) = payload.as_object() {
        obj.get("data")
            .or_else(|| obj.get("models"))
            .or_else(|| obj.get("results"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    } else {
        &[]
    };
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for item in items {
        let raw_id = match item {
            Value::String(s) => Some(s.as_str()),
            Value::Object(map) => map
                .get("id")
                .or_else(|| map.get("name"))
                .or_else(|| map.get("model"))
                .and_then(Value::as_str),
            _ => None,
        };
        let Some(id) = raw_id.map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if seen.insert(id.to_ascii_lowercase()) {
            let capabilities =
                capabilities_from_metadata(item).unwrap_or_else(|| capabilities_from_id(id));
            models.push(json!({
                "id": id,
                "capabilities": capabilities,
                "family": family_from_id(id),
            }));
        }
    }
    models
}
