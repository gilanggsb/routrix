use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::shared::{
    db_core::ProxyPoolRecord,
    http::{
        ApiError, ProductionState, authorize_mutation, format_epoch_utc, map_db_error,
        map_outbound_error, opt_json_non_empty_str, optional_request_json,
    },
    outbound::{OutboundError, OutboundProxyConfig, PinnedTarget},
};

use super::handlers::proxy_pool_json;

pub(crate) async fn proxy_pools_test_id_route(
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
        let connect_url = parse_optional_target_url(optional_request_json(request).await?)?;
        let pool = db
            .get_proxy_pool_decrypted(keys.as_ref(), &id, false)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        let (proxy_cfg, connect_target) =
            build_proxy_probe_targets(&state, &pool, connect_url.as_deref()).await?;

        let (valid, test_status) =
            probe_proxy_status(&state, &proxy_cfg, connect_target.as_ref()).await?;
        let (_, now) = format_epoch_utc(state.clock.now());
        db.update_proxy_pool_test_status(&id, test_status, &now)
            .await
            .map_err(map_db_error)?;
        let saved = db
            .get_proxy_pool(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "valid": valid,
                    "testStatus": test_status,
                    "proxyPool": proxy_pool_json(saved),
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn probe_proxy_status(
    state: &ProductionState,
    proxy_cfg: &OutboundProxyConfig,
    connect_target: Option<&PinnedTarget>,
) -> Result<(bool, &'static str), ApiError> {
    match state.outbound.probe_proxy(proxy_cfg, connect_target).await {
        Ok(()) => Ok((true, "ok")),
        Err(OutboundError::UnsafeUrl) => Err(ApiError::InvalidInput),
        Err(OutboundError::Timeout) => Ok((false, "timeout")),
        Err(OutboundError::TlsFailed) => Ok((false, "tls_failed")),
        Err(_) => Ok((false, "unreachable")),
    }
}

fn parse_optional_target_url(body: Option<Value>) -> Result<Option<String>, ApiError> {
    match body {
        Some(Value::Object(ref obj)) => {
            Ok(opt_json_non_empty_str(obj, "targetUrl")?.map(str::to_owned))
        }
        Some(_) => Err(ApiError::InvalidInput),
        None => Ok(None),
    }
}

async fn build_proxy_probe_targets(
    state: &ProductionState,
    pool: &ProxyPoolRecord,
    connect_url: Option<&str>,
) -> Result<(OutboundProxyConfig, Option<PinnedTarget>), ApiError> {
    let pool_obj = pool.data.as_object().ok_or(ApiError::InvalidInput)?;
    let proxy_url = pool_obj
        .get("proxyUrl")
        .or_else(|| pool_obj.get("proxy_url"))
        .or_else(|| pool_obj.get("url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(ApiError::InvalidInput)?;
    let username = opt_json_non_empty_str(pool_obj, "username")?
        .or(opt_json_non_empty_str(pool_obj, "proxyUsername")?);
    let password = opt_json_non_empty_str(pool_obj, "password")?
        .or(opt_json_non_empty_str(pool_obj, "proxyPassword")?);
    let proxy_target = state
        .outbound
        .validate_target(proxy_url)
        .await
        .map_err(map_outbound_error)?;
    let connect_target = match connect_url {
        Some(url) => Some(
            state
                .outbound
                .validate_target(url)
                .await
                .map_err(map_outbound_error)?,
        ),
        None => None,
    };
    let proxy_cfg = OutboundProxyConfig::with_basic_auth(proxy_target, username, password)
        .map_err(map_outbound_error)?;
    Ok((proxy_cfg, connect_target))
}
