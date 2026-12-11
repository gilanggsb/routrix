use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

use crate::shared::{
    db_core::{PricingRate, UsageHistoryRecord},
    http::{
        ApiError, ProductionState, authenticate_production, authorize_mutation,
        clear_cookie_on_denied, map_db_error, optional_request_json, request_json,
    },
};

fn usage_history_json(h: UsageHistoryRecord) -> Value {
    json!({
        "id": h.id,
        "timestamp": h.timestamp,
        "provider": h.provider,
        "model": h.model,
        "connectionId": h.connection_id,
        "apiKeyId": h.api_key_id,
        "endpoint": h.endpoint,
        "promptTokens": h.prompt_tokens,
        "completionTokens": h.completion_tokens,
        "cost": h.cost,
    })
}

pub(crate) async fn usage_get_route(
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
    match db.query_usage_summary().await {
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
                    "totalCost": summary.total_cost,
                    "daily": daily,
                    "history": history,
                })),
            )
                .into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn usage_stats_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    usage_get_route(State(state), headers).await
}

pub(crate) async fn usage_history_route(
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
    match db.query_usage_summary().await {
        Ok(summary) => {
            let history: Vec<Value> = summary
                .history
                .into_iter()
                .map(usage_history_json)
                .collect();
            (StatusCode::OK, Json(json!({ "history": history }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn usage_request_details_route(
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
    match db.list_request_details_sanitized(100).await {
        Ok(records) => {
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
            (StatusCode::OK, Json(json!({ "details": details }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

fn pricing_map_json(rates: &BTreeMap<String, PricingRate>) -> Value {
    let mut map = Map::new();
    for (model, rate) in rates {
        map.insert(
            model.clone(),
            json!({ "input": rate.input, "output": rate.output }),
        );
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
