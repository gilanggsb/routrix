use std::collections::BTreeMap;

use axum::{
    Extension, Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

use super::repo::{RequestDetailFilters, extract_requested_model_from_meta};
use crate::shared::{
    console_log::{LogEntry, console_log},
    db_core::{DbError, PricingRate, UsageHistoryRecord},
    http::{
        ApiError, ProductionState, RequestId, authenticate_production, authorize_mutation,
        clear_cookie_on_denied, format_epoch_utc, map_db_error, optional_request_json,
        request_json,
    },
};

pub(super) const USAGE_DETAIL_MAX_CHARS: usize = 256;

pub(super) fn db_error_category(error: &DbError) -> &'static str {
    match error {
        DbError::Sqlx => "db_query_failed",
        DbError::Internal => "db_internal_error",
        DbError::Io => "db_io_error",
        DbError::Permission => "db_permission_error",
        DbError::Key(_) => "db_key_error",
        DbError::Storage(_) => "db_storage_error",
        DbError::UnsupportedVersion => "db_unsupported_version",
        DbError::InvalidInput => "db_invalid_input",
    }
}

pub(super) fn db_error_detail(error: &DbError) -> &'static str {
    match error {
        DbError::Sqlx => "database query or transaction failed",
        DbError::Internal => "internal database aggregation failed",
        DbError::Io => "database filesystem operation failed",
        DbError::Permission => "database permission or symlink check failed",
        DbError::Key(_) => "database key operation failed",
        DbError::Storage(_) => "database storage operation failed",
        DbError::UnsupportedVersion => "unsupported database schema or export version",
        DbError::InvalidInput => "invalid database input",
    }
}

pub(super) fn api_error_category(error: ApiError) -> &'static str {
    match error {
        ApiError::Unavailable => "persistence_unavailable",
        ApiError::Internal => "internal_server_error",
        ApiError::BadGateway => "bad_gateway",
        ApiError::GatewayTimeout => "gateway_timeout",
        _ => "usage_error",
    }
}

pub(super) fn api_error_detail(error: ApiError) -> &'static str {
    match error {
        ApiError::Unavailable => "persistence unavailable",
        ApiError::Internal => "internal server error",
        ApiError::BadGateway => "upstream request failed",
        ApiError::GatewayTimeout => "upstream request timed out",
        _ => "usage request failed",
    }
}

fn sanitize_bounded_detail(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .take(USAGE_DETAIL_MAX_CHARS)
        .collect()
}

pub(super) fn log_usage_failure(
    operation: &'static str,
    category: &'static str,
    request_id: Option<&RequestId>,
    status: Option<u16>,
    detail: &str,
) {
    let message = match status {
        Some(code) => format!("operation={operation} status={code} category={category}"),
        None => format!("operation={operation} category={category}"),
    };
    let mut entry = LogEntry::error("usage", message)
        .operation(operation)
        .category(category)
        .detail(sanitize_bounded_detail(detail));
    if let Some(req_id) = request_id {
        entry = entry.request_id(req_id.as_str());
    }
    if let Some(code) = status {
        entry = entry.status(code);
    }
    console_log().push_stderr(entry);
}

fn log_usage_db_error(
    operation: &'static str,
    request_id: Option<&RequestId>,
    error: DbError,
) -> ApiError {
    let category = db_error_category(&error);
    let detail = db_error_detail(&error);
    let api_error = map_db_error(error);
    if api_error.status().is_server_error() {
        log_usage_failure(
            operation,
            category,
            request_id,
            Some(api_error.status().as_u16()),
            detail,
        );
    }
    api_error
}

pub(super) fn log_usage_api_error(
    operation: &'static str,
    request_id: Option<&RequestId>,
    error: ApiError,
) {
    if error.status().is_server_error() {
        log_usage_failure(
            operation,
            api_error_category(error),
            request_id,
            Some(error.status().as_u16()),
            api_error_detail(error),
        );
    }
}

fn usage_history_json(h: UsageHistoryRecord) -> Value {
    let requested_model = extract_requested_model_from_meta(h.meta.as_deref());
    json!({
        "id": h.id,
        "timestamp": h.timestamp,
        "provider": h.provider,
        "model": h.model,
        "requestedModel": requested_model,
        "connectionId": h.connection_id,
        "apiKeyId": h.api_key_id,
        "endpoint": h.endpoint,
        "promptTokens": h.prompt_tokens,
        "completionTokens": h.completion_tokens,
        "cachedTokens": h.cached_tokens,
        "cost": h.cost,
    })
}

fn query_param(uri: &Uri, name: &str) -> Option<String> {
    uri.query().and_then(|q| {
        url::form_urlencoded::parse(q.as_bytes())
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    })
}

fn period_bounds(uri: &Uri, now: u64) -> Result<Option<(String, String)>, ApiError> {
    let period = query_param(uri, "period").unwrap_or_else(|| "all".to_owned());
    let midnight = now - now % 86_400;
    let start = match period.as_str() {
        "all" => return Ok(None),
        "today" => midnight,
        "24h" => now.saturating_sub(86_400),
        "7d" => midnight.saturating_sub(6 * 86_400),
        "30d" => midnight.saturating_sub(29 * 86_400),
        "60d" => midnight.saturating_sub(59 * 86_400),
        _ => return Err(ApiError::InvalidInput),
    };
    Ok(Some((format_epoch_utc(start).1, format_epoch_utc(now).1)))
}

fn limit_param(uri: &Uri) -> Result<i64, ApiError> {
    let limit = page_param(uri, "limit", 10)?;
    if limit > 50 {
        return Err(ApiError::InvalidInput);
    }
    Ok(limit)
}

fn page_param(uri: &Uri, name: &str, default: i64) -> Result<i64, ApiError> {
    match query_param(uri, name) {
        None => Ok(default),
        Some(value) if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => value
            .parse::<i64>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or(ApiError::InvalidInput),
        _ => Err(ApiError::InvalidInput),
    }
}

pub(crate) async fn usage_breakdown_route(
    State(state): State<ProductionState>,
    request_id: Option<Extension<RequestId>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let request_id = request_id.map(|Extension(id)| id);
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let now = state.clock.now();
    let period = query_param(&uri, "period").unwrap_or_else(|| "all".to_owned());
    let limit = match limit_param(&uri) {
        Ok(value) => value,
        Err(error) => return error.into_response(),
    };
    let bounds = match period_bounds(&uri, now) {
        Ok(value) => value,
        Err(error) => return error.into_response(),
    };
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => {
            log_usage_api_error("usage_breakdown", request_id.as_ref(), error);
            return error.into_response();
        }
    };
    match db.query_usage_breakdown(bounds.as_ref().map(|(s, e)| (s.as_str(), e.as_str())), limit).await {
        Ok(breakdown) => (StatusCode::OK, Json(json!({
            "period": period,
            "start": bounds.as_ref().map(|(s, _)| s),
            "end": bounds.as_ref().map(|(_, e)| e),
            "limit": limit,
            "providers": {"items": breakdown.providers.items.into_iter().map(breakdown_item_json).collect::<Vec<_>>(), "truncated": breakdown.providers.truncated},
            "models": {"items": breakdown.models.items.into_iter().map(breakdown_item_json).collect::<Vec<_>>(), "truncated": breakdown.models.truncated},
            "accounts": {"items": breakdown.accounts.items.into_iter().map(breakdown_item_json).collect::<Vec<_>>(), "truncated": breakdown.accounts.truncated},
            "apiKeys": {"items": breakdown.api_keys.items.into_iter().map(breakdown_item_json).collect::<Vec<_>>(), "truncated": breakdown.api_keys.truncated},
            "modelDetails": breakdown.model_details.into_iter().map(model_detail_json).collect::<Vec<_>>()
        }))).into_response(),
        Err(error) => log_usage_db_error("usage_breakdown", request_id.as_ref(), error).into_response(),
    }
}

fn breakdown_item_json(item: crate::shared::db_core::UsageBreakdownItem) -> Value {
    json!({"id": item.id, "label": item.label, "missing": item.missing, "requests": item.requests, "promptTokens": item.prompt_tokens, "completionTokens": item.completion_tokens, "cachedTokens": item.cached_tokens, "totalTokens": item.total_tokens, "cost": item.cost, "lastUsed": item.last_used})
}

fn model_detail_json(item: crate::shared::db_core::UsageModelProviderDetail) -> Value {
    json!({
        "model": item.model,
        "providerId": item.provider_id,
        "providerLabel": item.provider_label,
        "providerMissing": item.provider_missing,
        "requestedModel": item.requested_model,
        "requests": item.requests,
        "promptTokens": item.prompt_tokens,
        "completionTokens": item.completion_tokens,
        "cachedTokens": item.cached_tokens,
        "totalTokens": item.total_tokens,
        "cost": item.cost,
        "lastUsed": item.last_used,
    })
}

pub(crate) async fn usage_get_route(
    State(state): State<ProductionState>,
    request_id: Option<Extension<RequestId>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let request_id = request_id.map(|Extension(id)| id);
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => {
            log_usage_api_error("usage_stats", request_id.as_ref(), error);
            return error.into_response();
        }
    };
    let bounds = match period_bounds(&uri, state.clock.now()) {
        Ok(bounds) => bounds,
        Err(error) => return error.into_response(),
    };
    match db
        .query_usage_period(bounds.as_ref().map(|(s, e)| (s.as_str(), e.as_str())))
        .await
    {
        Ok(summary) => {
            let daily: Vec<Value> = summary
                .daily
                .into_iter()
                .map(|d| json!({ "dateKey": d.date_key, "data": d.data }))
                .collect();
            let history: Vec<Value> = summary
                .history
                .into_iter()
                .map(usage_history_json)
                .collect();
            (
                StatusCode::OK,
                Json(json!({
                    "totalRequests": summary.total_requests,
                    "totalPromptTokens": summary.total_prompt_tokens,
                    "totalCompletionTokens": summary.total_completion_tokens,
                    "totalCachedTokens": summary.total_cached_tokens,
                    "totalCost": summary.total_cost,
                    "daily": daily,
                    "history": history,
                })),
            )
                .into_response()
        }
        Err(error) => log_usage_db_error("usage_stats", request_id.as_ref(), error).into_response(),
    }
}

pub(crate) async fn usage_stats_route(
    State(state): State<ProductionState>,
    request_id: Option<Extension<RequestId>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    usage_get_route(State(state), request_id, headers, uri).await
}

pub(crate) async fn usage_history_route(
    State(state): State<ProductionState>,
    request_id: Option<Extension<RequestId>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let request_id = request_id.map(|Extension(id)| id);
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => {
            log_usage_api_error("usage_history", request_id.as_ref(), error);
            return error.into_response();
        }
    };
    let params = (|| {
        let bounds = period_bounds(&uri, state.clock.now())?;
        let page = page_param(&uri, "page", 1)?;
        let page_size = page_param(&uri, "pageSize", 100)?;
        if page_size > 100 {
            return Err(ApiError::InvalidInput);
        }
        let offset = (page - 1)
            .checked_mul(page_size)
            .ok_or(ApiError::InvalidInput)?;
        Ok::<_, ApiError>((bounds, page, page_size, offset))
    })();
    let (bounds, page, page_size, offset) = match params {
        Ok(params) => params,
        Err(error) => return error.into_response(),
    };
    match db
        .query_usage_history_page(
            bounds.as_ref().map(|(s, e)| (s.as_str(), e.as_str())),
            page_size,
            offset,
        )
        .await
    {
        Ok((total, records)) => {
            let history: Vec<Value> = records.into_iter().map(usage_history_json).collect();
            let total_pages = total / page_size + i64::from(total % page_size != 0);
            (StatusCode::OK, Json(json!({ "history": history, "pagination": {"page": page, "pageSize": page_size, "total": total, "totalPages": total_pages} }))).into_response()
        }
        Err(error) => {
            log_usage_db_error("usage_history", request_id.as_ref(), error).into_response()
        }
    }
}

fn detail_date(uri: &Uri, name: &str) -> Result<Option<String>, ApiError> {
    let Some(date) = query_param(uri, name) else {
        return Ok(None);
    };
    let bytes = date.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
    {
        return Err(ApiError::InvalidInput);
    }
    let year: u32 = date[0..4].parse().map_err(|_| ApiError::InvalidInput)?;
    let month: u32 = date[5..7].parse().map_err(|_| ApiError::InvalidInput)?;
    let day: u32 = date[8..10].parse().map_err(|_| ApiError::InvalidInput)?;
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(ApiError::InvalidInput),
    };
    if year == 0 || day == 0 || day > max_day {
        return Err(ApiError::InvalidInput);
    }
    Ok(Some(date))
}

fn detail_params(uri: &Uri) -> Result<(RequestDetailFilters, i64, i64, i64), ApiError> {
    let page = page_param(uri, "page", 1)?;
    let page_size = page_param(uri, "pageSize", 100)?;
    if page_size > 100 {
        return Err(ApiError::InvalidInput);
    }
    let offset = (page - 1)
        .checked_mul(page_size)
        .ok_or(ApiError::InvalidInput)?;
    let status = query_param(uri, "status")
        .map(|value| {
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ApiError::InvalidInput);
            }
            value
                .parse::<i64>()
                .ok()
                .filter(|v| (100..=599).contains(v))
                .ok_or(ApiError::InvalidInput)
        })
        .transpose()?;
    let start = detail_date(uri, "startDate")?;
    let end = detail_date(uri, "endDate")?;
    if matches!((&start, &end), (Some(start), Some(end)) if start > end) {
        return Err(ApiError::InvalidInput);
    }
    let filters = RequestDetailFilters {
        provider: query_param(uri, "provider"),
        model: query_param(uri, "model"),
        status,
        start: start.map(|date| format!("{date}T00:00:00Z")),
        end: end.map(|date| format!("{date}T23:59:59Z")),
    };
    Ok((filters, page, page_size, offset))
}

pub(crate) async fn usage_request_details_options_route(
    State(state): State<ProductionState>,
    request_id: Option<Extension<RequestId>>,
    headers: HeaderMap,
) -> Response {
    let request_id = request_id.map(|Extension(id)| id);
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => {
            log_usage_api_error("usage_request_details", request_id.as_ref(), error);
            return error.into_response();
        }
    };
    match db.list_request_detail_options().await {
        Ok((providers, models)) => (
            StatusCode::OK,
            Json(json!({"providers": providers, "models": models})),
        )
            .into_response(),
        Err(error) => {
            log_usage_db_error("usage_request_details", request_id.as_ref(), error).into_response()
        }
    }
}

pub(crate) async fn usage_request_details_route(
    State(state): State<ProductionState>,
    request_id: Option<Extension<RequestId>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let request_id = request_id.map(|Extension(id)| id);
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (filters, page, page_size, offset) = match detail_params(&uri) {
        Ok(params) => params,
        Err(error) => return error.into_response(),
    };
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => {
            log_usage_api_error("usage_request_details", request_id.as_ref(), error);
            return error.into_response();
        }
    };
    match db
        .list_request_details_sanitized_page(&filters, page_size, offset)
        .await
    {
        Ok((total, records)) => {
            let details: Vec<Value> = records
                .into_iter()
                .map(|d| {
                    json!({
                        "id": d.id,
                        "timestamp": d.timestamp,
                        "provider": d.provider,
                        "model": d.model,
                        "connectionId": d.connection_id,
                        "status": d.status,
                        "data": d.data,
                    })
                })
                .collect();
            let total_pages = total / page_size + i64::from(total % page_size != 0);
            (StatusCode::OK, Json(json!({
                "details": details,
                "pagination": {"page": page, "pageSize": page_size, "total": total, "totalPages": total_pages}
            }))).into_response()
        }
        Err(error) => {
            log_usage_db_error("usage_request_details", request_id.as_ref(), error).into_response()
        }
    }
}

fn pricing_map_json(rates: &BTreeMap<String, PricingRate>) -> Value {
    let mut map = Map::new();
    for (model, rate) in rates {
        let mut obj = Map::new();
        obj.insert("input".to_owned(), json!(rate.input));
        obj.insert("output".to_owned(), json!(rate.output));
        if let Some(cached) = rate.cached {
            obj.insert("cached".to_owned(), json!(cached));
        }
        map.insert(model.clone(), Value::Object(obj));
    }
    Value::Object(map)
}

pub(crate) async fn pricing_get_route(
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
    match db.list_pricing().await {
        Ok((effective, overrides)) => (
            StatusCode::OK,
            Json(json!({
                "rates": pricing_map_json(&effective),
                "overrides": pricing_map_json(&overrides),
            })),
        )
            .into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn pricing_patch_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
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
        let updates = match obj.get("rates") {
            Some(Value::Object(inner)) if obj.len() == 1 => inner,
            _ => obj,
        };
        db.patch_pricing(updates).await.map_err(map_db_error)?;
        let (effective, overrides) = db.list_pricing().await.map_err(map_db_error)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "rates": pricing_map_json(&effective),
                    "overrides": pricing_map_json(&overrides),
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn pricing_delete_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let query_model = request.uri().query().and_then(|q| {
        url::form_urlencoded::parse(q.as_bytes())
            .find(|(k, _)| k == "model")
            .map(|(_, v)| v.into_owned())
    });
    let result = async {
        let model = if let Some(m) = query_model {
            Some(m)
        } else if let Some(value) = optional_request_json(request).await? {
            let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
            obj.get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        } else {
            None
        };
        let deleted = db
            .delete_pricing(model.as_deref())
            .await
            .map_err(map_db_error)?;
        let (effective, overrides) = db.list_pricing().await.map_err(map_db_error)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "deleted": deleted,
                    "rates": pricing_map_json(&effective),
                    "overrides": pricing_map_json(&overrides),
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn pricing_sync_get_route(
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
    match state.pricing_sync.status(&db).await {
        Ok(status) => (StatusCode::OK, Json(status)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn pricing_sync_post_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let now = state.clock.now();
    match state.pricing_sync.sync_now(&db, &state.outbound, now).await {
        Ok(status) => (StatusCode::OK, Json(status)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}
