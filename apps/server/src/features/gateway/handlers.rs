//! HTTP route handlers for dashboard chat, `/v1/*` gateway dispatch, and web-fetch.

use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

use crate::{
    outbound::OutboundRequest,
    routes,
    shared::console_log::{LogEntry, console_log},
    shared::http::{
        ApiError, ProductionState, authenticate_v1_api_key, authorize_mutation, format_epoch_utc,
        gateway_body_bytes, gateway_request_json, map_db_error, map_outbound_error, req_json_str,
        request_json, require_json,
    },
};

use super::{
    dashboard_tools::{
        Answer, ApprovalAnswer, DashboardChat, ToolAccess, privacy_access_enabled, run_tool_loop,
        usage_access_enabled,
    },
    executor::execute_gateway_chat,
    translate::FormatLabel,
};

/// Marks a dashboard chat request as a model test.
const MODEL_TEST_HEADER: &str = "x-routrix-model-test";

/// Removes the approval answer from the request. A turn answers one approval at most.
fn take_answer(body: &mut Map<String, Value>) -> Result<Option<Answer>, ApiError> {
    let parse =
        |value| serde_json::from_value::<ApprovalAnswer>(value).map_err(|_| ApiError::InvalidInput);
    match (body.remove("approveError"), body.remove("approvePrivacy")) {
        (None, None) => Ok(None),
        (Some(value), None) => Ok(Some(Answer::ErrorBody(parse(value)?))),
        (None, Some(value)) => Ok(Some(Answer::Privacy(parse(value)?))),
        (Some(_), Some(_)) => Err(ApiError::InvalidInput),
    }
}

pub(crate) async fn production_chat_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let session = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated.claims.id().to_vec(),
        Err(error) => return error.into_response(),
    };
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let (mut value, ingress) = match gateway_request_json(request).await {
        Ok(val) => val,
        Err(error) => return error.into_response(),
    };
    let Some(obj) = value.as_object_mut() else {
        return ApiError::InvalidInput.into_response();
    };
    if !obj.contains_key("messages") {
        // Synthetic dashboard smoke payload (`{requireLogin, modelAlias}`) stays fail-closed 503 when unconfigured.
        return ApiError::Unavailable.into_response();
    }
    let requested_api_key_id = obj
        .remove("apiKeyId")
        .and_then(|v| v.as_str().map(str::trim).map(str::to_owned))
        .filter(|s| !s.is_empty());
    let api_key_record = match requested_api_key_id {
        Some(key_id) => match db.get_active_api_key_access_record(&key_id).await {
            Ok(Some(record)) => Some(record),
            Ok(None) => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "Selected API key is inactive or not found." })),
                )
                    .into_response();
            }
            Err(error) => return map_db_error(error).into_response(),
        },
        None => None,
    };
    // Never forwarded upstream. The server still checks the global opt-ins below.
    let attach_usage = obj.remove("attachUsage").and_then(|v| v.as_bool()) == Some(true);
    let attach_privacy = obj.remove("attachPrivacy").and_then(|v| v.as_bool()) == Some(true);
    // Never forwarded upstream either.
    let answer = match take_answer(obj) {
        Ok(answer) => answer,
        Err(error) => return error.into_response(),
    };
    if attach_usage || attach_privacy {
        let settings = match db.get_settings_projected().await {
            Ok(settings) => settings,
            Err(error) => return map_db_error(error).into_response(),
        };
        let access = ToolAccess {
            usage: usage_access_enabled(&settings, attach_usage),
            privacy: privacy_access_enabled(&settings, attach_privacy),
        };
        if access.usage || access.privacy {
            let chat = DashboardChat {
                state,
                db,
                keys,
                api_key: api_key_record,
                headers,
                ingress,
                session,
            };
            return run_tool_loop(chat, value, answer, access).await;
        }
    }
    if answer.is_some() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Tool access is off, so the approval was rejected." })),
        )
            .into_response();
    }
    // A model test from the providers page keeps its result with the model.
    let tested = headers
        .contains_key(MODEL_TEST_HEADER)
        .then(|| {
            value
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .flatten();
    let response = execute_gateway_chat(
        &state,
        &db,
        keys.as_ref(),
        api_key_record.as_ref(),
        FormatLabel::OpenAi,
        &headers,
        ingress,
        value,
        routes::DASHBOARD_CHAT_COMPLETIONS,
    )
    .await;
    if let Some(model) = tested {
        // Only the status is kept: an upstream error body may echo a secret.
        let status = response.status();
        let error = (!status.is_success()).then(|| {
            let reason = status.canonical_reason().unwrap_or("error");
            format!("{} {}", status.as_u16(), reason.to_ascii_lowercase())
        });
        let (_, now) = format_epoch_utc(state.clock.now());
        if let Err(error) = db.record_model_test(&model, &now, error.as_deref()).await {
            // The test itself ran; only keeping its result failed.
            console_log().push_stderr(LogEntry::warn(
                "gateway",
                format!("model test result was not saved: {error}"),
            ));
        }
    }
    response
}

pub(crate) async fn v1_chat_completions_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    v1_dispatch_route(
        state,
        headers,
        request,
        FormatLabel::OpenAi,
        routes::V1_CHAT_COMPLETIONS,
    )
    .await
}

pub(crate) async fn v1_messages_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    v1_dispatch_route(
        state,
        headers,
        request,
        FormatLabel::Claude,
        routes::V1_MESSAGES,
    )
    .await
}

pub(crate) async fn v1_responses_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    v1_dispatch_route(
        state,
        headers,
        request,
        FormatLabel::OpenAiResponses,
        routes::V1_RESPONSES,
    )
    .await
}

async fn v1_dispatch_route(
    state: ProductionState,
    headers: HeaderMap,
    request: Request,
    client_format: FormatLabel,
    endpoint: &'static str,
) -> Response {
    let (db, keys, key_record) = match authenticate_v1_api_key(&state, &headers).await {
        Ok(tuple) => tuple,
        Err(error) => return error.into_response(),
    };
    let (body, ingress) = match gateway_request_json(request).await {
        Ok(val) => val,
        Err(error) => return error.into_response(),
    };
    execute_gateway_chat(
        &state,
        &db,
        keys.as_ref(),
        Some(&key_record),
        client_format,
        &headers,
        ingress,
        body,
        endpoint,
    )
    .await
}

pub(crate) async fn dispatch_v1_in_process(
    state: &ProductionState,
    headers: &HeaderMap,
    client_format: FormatLabel,
    body: Value,
    endpoint: &'static str,
) -> Response {
    let (db, keys, key_record) = match authenticate_v1_api_key(state, headers).await {
        Ok(tuple) => tuple,
        Err(error) => return error.into_response(),
    };
    let body_len = serde_json::to_vec(&body).map_or(0, |b| b.len());
    let ingress = crate::shared::http::monitoring::IngressMetadata::from_headers(
        headers,
        body_len,
        std::time::Instant::now(),
    );
    execute_gateway_chat(
        state,
        &db,
        keys.as_ref(),
        Some(&key_record),
        client_format,
        headers,
        ingress,
        body,
        endpoint,
    )
    .await
}

pub(crate) async fn v1_root_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_v1_api_key(&state, &headers).await {
        return error.into_response();
    }
    (
        StatusCode::OK,
        Json(json!({
            "object": "gateway",
            "status": "ok",
            "endpoints": routes::V1_ADVERTISED_ENDPOINTS
        })),
    )
        .into_response()
}

pub(crate) async fn v1_messages_count_tokens_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authenticate_v1_api_key(&state, &headers).await {
        return error.into_response();
    }
    if let Err(error) = require_json(request.headers()) {
        return error.into_response();
    }
    let bytes = match gateway_body_bytes(request).await {
        Ok(bytes) => bytes,
        Err(error) => return error.into_response(),
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return ApiError::InvalidInput.into_response();
    };
    if !value.is_object() {
        return ApiError::InvalidInput.into_response();
    }
    let input_tokens = super::token_estimate::estimate_input_tokens(&bytes, &value);
    (
        StatusCode::OK,
        Json(json!({ "input_tokens": input_tokens })),
    )
        .into_response()
}

pub(crate) async fn v1_responses_compact_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let (db, keys, key_record) = match authenticate_v1_api_key(&state, &headers).await {
        Ok(tuple) => tuple,
        Err(error) => return error.into_response(),
    };
    let (mut body, ingress) = match gateway_request_json(request).await {
        Ok(val) => val,
        Err(error) => return error.into_response(),
    };
    let Some(obj) = body.as_object_mut() else {
        return ApiError::InvalidInput.into_response();
    };
    obj.insert("stream".to_owned(), Value::Bool(false));
    execute_gateway_chat(
        &state,
        &db,
        keys.as_ref(),
        Some(&key_record),
        FormatLabel::OpenAiResponses,
        &headers,
        ingress,
        body,
        routes::V1_RESPONSES_COMPACT,
    )
    .await
}

pub(crate) async fn v1_web_fetch_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authenticate_v1_api_key(&state, &headers).await {
        return error.into_response();
    }
    let result = async {
        let value = request_json(request).await?;
        let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
        let url = req_json_str(obj, "url")?;
        let resp = state
            .outbound
            .execute(OutboundRequest::get(url).with_max_response_bytes(512 * 1024))
            .await
            .map_err(map_outbound_error)?;
        let content_type = resp
            .headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "status": resp.status.as_u16(),
                    "finalUrl": resp.final_url,
                    "contentType": content_type,
                    "body": String::from_utf8_lossy(&resp.body).into_owned(),
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}
