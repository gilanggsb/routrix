//! Outbound upstream request construction, response decoding, and usage recording.

use std::sync::Arc;

use axum::{
    Json,
    http::{HeaderMap, StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    db::{DbError, ExecutionCandidate, UsageRecordInput},
    outbound::{OutboundByteStream, OutboundError, OutboundProxyConfig, OutboundRequest},
    shared::http::{ApiError, headers_to_json, map_outbound_error, next_detail_id},
    stream::collect_sse_frames,
};

use super::{
    admission,
    executor::ExecutionContext,
    streaming::{StreamResponseContext, stream_gateway_response},
    translate::{
        FormatLabel, aggregate_sse_to_client_json, extract_usage_tokens, translate_request,
        translate_response,
    },
};

pub(super) async fn build_upstream_request(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    request_body: &Value,
    upstream_url: String,
) -> Result<OutboundRequest, Response> {
    let mut prepared_req = request_body.clone();
    if let Some(obj) = prepared_req.as_object_mut() {
        obj.insert(
            "model".to_owned(),
            Value::String(candidate.upstream_model.clone()),
        );
    }
    let translated_req = translate_request(ctx.client_format, candidate.format, &prepared_req)
        .map_err(|_| ApiError::InvalidInput.into_response())?;
    let encoded_body =
        serde_json::to_vec(&translated_req).map_err(|_| ApiError::InvalidInput.into_response())?;

    let mut headers = vec![("Content-Type".to_owned(), "application/json".to_owned())];
    if let Some(key) = &candidate.api_key {
        if candidate.format == FormatLabel::Claude {
            headers.push(("x-api-key".to_owned(), key.clone()));
            headers.push(("anthropic-version".to_owned(), "2023-06-01".to_owned()));
        } else {
            headers.push(("Authorization".to_owned(), format!("Bearer {key}")));
        }
    }

    let mut req = OutboundRequest::post(upstream_url, encoded_body).with_headers(headers);
    if let Some(proxy_cfg) = candidate.proxy.as_ref() {
        let proxy_target = ctx
            .state
            .outbound
            .validate_target(&proxy_cfg.url)
            .await
            .map_err(|e| map_outbound_error(e).into_response())?;
        let outbound_proxy = OutboundProxyConfig::with_basic_auth(
            proxy_target,
            proxy_cfg.username.as_deref(),
            proxy_cfg.password.as_deref(),
        )
        .map_err(|e| map_outbound_error(e).into_response())?;
        req = req.with_proxy(outbound_proxy);
    }
    Ok(req)
}

pub(super) async fn record_client_error_detail(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    status: StatusCode,
    resp_headers: &HeaderMap,
) {
    let detail_id = next_detail_id("req", ctx.now_secs);
    if let Err(error) = ctx
        .db
        .record_usage_and_detail(&UsageRecordInput {
            timestamp: ctx.timestamp.clone(),
            date_key: ctx.date_key.clone(),
            provider: Some(candidate.provider.clone()),
            model: Some(ctx.requested_model.clone()),
            connection_id: Some(candidate.connection_id.clone()),
            api_key_id: ctx.api_key_id.clone(),
            endpoint: Some(ctx.endpoint.to_owned()),
            prompt_tokens: 0,
            completion_tokens: 0,
            cost: 0.0,
            detail_id,
            status: i64::from(status.as_u16()),
            detail_data: json!({
                "request": { "headers": ctx.req_headers_json },
                "provider": { "response": { "headers": headers_to_json(resp_headers), "status": status.as_u16() } }
            }),
        })
        .await
    {
        eprintln!("gateway client error detail persistence failed: {error}");
    }
}

pub(super) async fn finish_successful_candidate(
    ctx: &ExecutionContext<'_>,
    candidate: ExecutionCandidate,
    byte_stream: OutboundByteStream,
    client_wants_stream: bool,
    permit: Option<admission::Ownership>,
) -> Response {
    let upstream_is_sse = byte_stream
        .headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));
    let resp_headers_json = headers_to_json(&byte_stream.headers);

    if client_wants_stream {
        let response = stream_gateway_response(
            byte_stream,
            permit,
            StreamResponseContext {
                db: Arc::clone(ctx.db),
                client_format: ctx.client_format,
                upstream_format: candidate.format,
                provider: candidate.provider,
                upstream_model: candidate.upstream_model,
                connection_id: candidate.connection_id,
                requested_model: ctx.requested_model.clone(),
                api_key_id: ctx.api_key_id.clone(),
                endpoint: ctx.endpoint,
                now_secs: ctx.now_secs,
                timestamp: ctx.timestamp.clone(),
                date_key: ctx.date_key.clone(),
                req_headers_json: ctx.req_headers_json.clone(),
                resp_headers_json,
                upstream_is_sse,
            },
        );
        return response;
    }

    let client_json = match decode_non_streaming_response(
        byte_stream,
        candidate.format,
        ctx.client_format,
        upstream_is_sse,
    )
    .await
    {
        Ok(json) => json,
        Err(_) => {
            return match permit {
                Some(owner) => admission::attach(ApiError::BadGateway.into_response(), owner),
                None => ApiError::BadGateway.into_response(),
            };
        }
    };

    if let Err(error) = record_success_usage(ctx, &candidate, &client_json, resp_headers_json).await
    {
        eprintln!("gateway usage accounting persistence failed: {error}");
        let err_response = (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": "usage accounting persistence failed",
                "code": "usage_persistence_failed"
            })),
        )
            .into_response();
        return match permit {
            Some(owner) => admission::attach(err_response, owner),
            None => err_response,
        };
    }
    let response = (StatusCode::OK, Json(client_json)).into_response();
    match permit {
        Some(owner) => admission::attach(response, owner),
        None => response,
    }
}

async fn record_success_usage(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    client_json: &Value,
    resp_headers_json: Value,
) -> Result<(), DbError> {
    let (prompt_tokens, completion_tokens) = extract_usage_tokens(ctx.client_format, client_json);
    let cost = ctx
        .db
        .calculate_usage_cost(
            &candidate.provider,
            &candidate.upstream_model,
            prompt_tokens,
            completion_tokens,
        )
        .await
        .unwrap_or(0.0);
    let detail_id = next_detail_id("req", ctx.now_secs);
    ctx.db
        .record_usage_and_detail(&UsageRecordInput {
            timestamp: ctx.timestamp.clone(),
            date_key: ctx.date_key.clone(),
            provider: Some(candidate.provider.clone()),
            model: Some(ctx.requested_model.clone()),
            connection_id: Some(candidate.connection_id.clone()),
            api_key_id: ctx.api_key_id.clone(),
            endpoint: Some(ctx.endpoint.to_owned()),
            prompt_tokens,
            completion_tokens,
            cost,
            detail_id,
            status: 200,
            detail_data: json!({
                "request": { "headers": ctx.req_headers_json },
                "provider": { "response": { "headers": resp_headers_json, "status": 200 } }
            }),
        })
        .await
}

async fn decode_non_streaming_response(
    byte_stream: OutboundByteStream,
    upstream_format: FormatLabel,
    client_format: FormatLabel,
    upstream_is_sse: bool,
) -> Result<Value, ()> {
    if upstream_is_sse {
        let frames = collect_sse_frames(byte_stream).await.map_err(|_| ())?;
        aggregate_sse_to_client_json(upstream_format, client_format, &frames).map_err(|_| ())
    } else {
        let raw_body = collect_stream_bytes(byte_stream, 4 * 1024 * 1024)
            .await
            .map_err(|_| ())?;
        let upstream_json = serde_json::from_slice::<Value>(&raw_body).map_err(|_| ())?;
        translate_response(upstream_format, client_format, &upstream_json).map_err(|_| ())
    }
}

async fn collect_stream_bytes(
    mut stream: OutboundByteStream,
    max_bytes: usize,
) -> Result<Vec<u8>, OutboundError> {
    let mut out = Vec::new();
    while let Some(item) = stream.rx.recv().await {
        let chunk = match item {
            Ok(chunk) => chunk,
            Err(error) => {
                stream.finish_cleanup().await;
                return Err(error);
            }
        };
        if out.len().saturating_add(chunk.len()) > max_bytes {
            stream.finish_cleanup().await;
            return Err(OutboundError::ResponseTooLarge);
        }
        out.extend_from_slice(&chunk);
    }
    stream.finish_cleanup().await;
    Ok(out)
}

pub(super) fn provider_endpoint_url(base_url: &str, format: FormatLabel) -> String {
    let trimmed = base_url.trim_end_matches('/');
    let suffix = match format {
        FormatLabel::OpenAi => "/chat/completions",
        FormatLabel::Claude => "/messages",
        FormatLabel::OpenAiResponses => "/responses",
    };
    if trimmed.ends_with(suffix) {
        trimmed.to_owned()
    } else {
        format!("{trimmed}{suffix}")
    }
}
