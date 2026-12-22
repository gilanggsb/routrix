//! Outbound upstream request construction, response decoding, and usage recording.

use std::{sync::Arc, time::Instant};

use axum::{
    Json,
    body::HttpBody,
    http::{StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    db::{DbError, ExecutionCandidate, UsageRecordInput},
    outbound::{OutboundByteStream, OutboundError, OutboundProxyConfig, OutboundRequest},
    shared::{
        console_log::{LogEntry, console_log, format_duration_ms},
        http::{
            ActiveRequestGuard, ApiError, headers_to_json, map_outbound_error,
            monitoring::MonitoringGuard, next_detail_id,
        },
        security::{scrub_inline_error_secrets, scrub_inline_secrets_in_value},
    },
    stream::collect_sse_frames,
};

use super::{
    admission,
    executor::ExecutionContext,
    monitoring::{is_upstream_failure, output_tokens},
    streaming::{StreamResponseContext, stream_gateway_response},
    translate::{
        FormatLabel, aggregate_sse_to_client_json, extract_usage_tokens_with_cached,
        translate_request, translate_response,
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

pub(super) fn build_usage_meta(requested_model: &str, upstream_model: &str) -> Option<String> {
    (requested_model != upstream_model)
        .then(|| json!({ "requestedModel": requested_model }).to_string())
}

const MAX_ERROR_BODY_PREVIEW_BYTES: usize = 4096;

pub(super) async fn record_client_error_detail(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    byte_stream: OutboundByteStream,
) -> Option<String> {
    let status = byte_stream.status;
    let resp_headers_json = headers_to_json(&byte_stream.headers);
    let body_preview = collect_error_body_preview(byte_stream, MAX_ERROR_BODY_PREVIEW_BYTES).await;
    // Preview is already scrubbed by `collect_error_body_preview`.
    let body_text = body_preview.as_ref().map(|body| match body {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    });
    let mut provider_response = json!({
        "headers": resp_headers_json,
        "status": status.as_u16()
    });
    if let Some(body) = body_preview
        && let Some(obj) = provider_response.as_object_mut()
    {
        obj.insert("body".to_owned(), body);
    }
    let detail_id = next_detail_id("req", ctx.now_secs);
    if let Err(error) = ctx
        .db
        .record_usage_and_detail(&UsageRecordInput {
            timestamp: ctx.timestamp.clone(),
            date_key: ctx.date_key.clone(),
            provider: Some(candidate.provider.clone()),
            model: Some(candidate.upstream_model.clone()),
            connection_id: Some(candidate.connection_id.clone()),
            api_key_id: ctx.api_key_id.clone(),
            endpoint: Some(ctx.endpoint.to_owned()),
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_tokens: 0,
            cost: 0.0,
            meta: build_usage_meta(&ctx.requested_model, &candidate.upstream_model),
            detail_id,
            status: i64::from(status.as_u16()),
            detail_data: json!({
                "request": {
                    "requestedModel": ctx.requested_model,
                    "resolvedModel": candidate.upstream_model,
                    "headers": ctx.req_headers_json
                },
                "provider": { "response": provider_response }
            }),
        })
        .await
    {
        console_log().push_stderr(
            LogEntry::error(
                "gateway",
                format!("client error detail persistence failed: {error}"),
            )
            .request_id(ctx.request_id.clone())
            .api_key_name_opt(ctx.api_key_name.as_deref()),
        );
    }
    ctx.state.live_usage.notify_update();
    body_text
}

async fn collect_error_body_preview(
    mut stream: OutboundByteStream,
    max_bytes: usize,
) -> Option<Value> {
    let mut buf = Vec::new();
    let mut truncated = false;
    while let Some(item) = stream.rx.recv().await {
        let Ok(chunk) = item else {
            break;
        };
        if buf.len() >= max_bytes {
            truncated = true;
            break;
        }
        let remaining = max_bytes - buf.len();
        if chunk.len() > remaining {
            buf.extend_from_slice(&chunk[..remaining]);
            truncated = true;
            break;
        }
        buf.extend_from_slice(&chunk);
    }
    stream.finish_cleanup().await;
    let raw_text = String::from_utf8_lossy(&buf);
    let trimmed = raw_text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !truncated && let Ok(mut parsed) = serde_json::from_str::<Value>(trimmed) {
        scrub_inline_secrets_in_value(&mut parsed);
        return Some(parsed);
    }
    let scrubbed = scrub_inline_error_secrets(trimmed);
    Some(if truncated {
        Value::String(format!("{scrubbed}…[truncated]"))
    } else {
        Value::String(scrubbed)
    })
}

pub(super) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn finish_successful_candidate(
    ctx: &ExecutionContext<'_>,
    candidate: ExecutionCandidate,
    byte_stream: OutboundByteStream,
    guard: ActiveRequestGuard,
    client_wants_stream: bool,
    permit: Option<admission::Ownership>,
    monitoring: &mut Option<MonitoringGuard>,
) -> Response {
    let upstream_is_sse = byte_stream
        .headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));
    let resp_headers_json = headers_to_json(&byte_stream.headers);

    if client_wants_stream {
        if let Some(guard) = monitoring.as_ref() {
            guard.start_stream();
        }
        let response = stream_gateway_response(
            byte_stream,
            permit,
            StreamResponseContext {
                db: Arc::clone(ctx.db),
                live_usage: Arc::clone(&ctx.state.live_usage),
                active_guard: Some(guard),
                monitoring: monitoring.take(),
                client_format: ctx.client_format,
                upstream_format: candidate.format,
                provider_name: candidate.provider_display_name(),
                provider: candidate.provider,
                upstream_model: candidate.upstream_model,
                connection_id: candidate.connection_id,
                requested_model: ctx.requested_model.clone(),
                api_key_id: ctx.api_key_id.clone(),
                api_key_name: ctx.api_key_name.clone(),
                endpoint: ctx.endpoint,
                now_secs: ctx.now_secs,
                timestamp: ctx.timestamp.clone(),
                date_key: ctx.date_key.clone(),
                req_headers_json: ctx.req_headers_json.clone(),
                resp_headers_json,
                upstream_is_sse,
                max_event_bytes: ctx.state.stream_limits.max_event_bytes,
                request_id: ctx.request_id.clone(),
                started: ctx.started,
            },
        );
        return response;
    }

    let (client_json, output_tokens) = match decode_non_streaming_response(
        byte_stream,
        candidate.format,
        ctx.client_format,
        upstream_is_sse,
        ctx.state.stream_limits.max_event_bytes,
    )
    .await
    {
        Ok(json) => json,
        Err(detail) => {
            guard.finish_error();
            console_log().push(
                LogEntry::error("gateway", "invalid upstream response")
                    .detail(detail)
                    .request_id(ctx.request_id.clone())
                    .api_key_name_opt(ctx.api_key_name.as_deref())
                    .provider(candidate.provider.clone())
                    .provider_name(candidate.provider_display_name())
                    .model(candidate.upstream_model.clone())
                    .requested_model(ctx.requested_model.clone())
                    .status(502)
                    .duration_ms(elapsed_ms(ctx.started)),
            );
            return match permit {
                Some(owner) => admission::attach(ApiError::BadGateway.into_response(), owner),
                None => ApiError::BadGateway.into_response(),
            };
        }
    };

    if let Err(error) = record_success_usage(ctx, &candidate, &client_json, resp_headers_json).await
    {
        guard.finish_error();
        console_log().push_stderr(
            LogEntry::error(
                "gateway",
                format!("usage accounting persistence failed: {error}"),
            )
            .request_id(ctx.request_id.clone())
            .api_key_name_opt(ctx.api_key_name.as_deref())
            .provider(candidate.provider.clone())
            .provider_name(candidate.provider_display_name())
            .model(candidate.upstream_model.clone())
            .requested_model(ctx.requested_model.clone())
            .status(503)
            .duration_ms(elapsed_ms(ctx.started)),
        );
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
    guard.finish_success();
    let duration_ms = elapsed_ms(ctx.started);
    console_log().push(
        LogEntry::info(
            "gateway",
            format!("200 · {}", format_duration_ms(duration_ms)),
        )
        .request_id(ctx.request_id.clone())
        .api_key_name_opt(ctx.api_key_name.as_deref())
        .provider(candidate.provider.clone())
        .provider_name(candidate.provider_display_name())
        .model(candidate.upstream_model.clone())
        .requested_model(ctx.requested_model.clone())
        .status(200)
        .duration_ms(duration_ms),
    );
    let response = (StatusCode::OK, Json(client_json)).into_response();
    if let Some(monitoring) = monitoring.as_ref() {
        monitoring.response_size(response.body().size_hint().exact());
        if let Some(tokens) = output_tokens {
            monitoring.stream_usage(tokens, None);
        }
    }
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
    let (prompt_tokens, completion_tokens, cached_tokens) =
        extract_usage_tokens_with_cached(ctx.client_format, client_json);
    let cost = ctx
        .db
        .calculate_usage_cost(
            &candidate.provider,
            &candidate.upstream_model,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
        )
        .await
        .unwrap_or(0.0);
    let detail_id = next_detail_id("req", ctx.now_secs);
    let result = ctx
        .db
        .record_usage_and_detail(&UsageRecordInput {
            timestamp: ctx.timestamp.clone(),
            date_key: ctx.date_key.clone(),
            provider: Some(candidate.provider.clone()),
            model: Some(candidate.upstream_model.clone()),
            connection_id: Some(candidate.connection_id.clone()),
            api_key_id: ctx.api_key_id.clone(),
            endpoint: Some(ctx.endpoint.to_owned()),
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            cost,
            meta: build_usage_meta(&ctx.requested_model, &candidate.upstream_model),
            detail_id,
            status: 200,
            detail_data: json!({
                "request": {
                    "requestedModel": ctx.requested_model,
                    "resolvedModel": candidate.upstream_model,
                    "headers": ctx.req_headers_json
                },
                "provider": { "response": { "headers": resp_headers_json, "status": 200 } }
            }),
        })
        .await;
    ctx.state.live_usage.notify_update();
    result
}

async fn decode_non_streaming_response(
    byte_stream: OutboundByteStream,
    upstream_format: FormatLabel,
    client_format: FormatLabel,
    upstream_is_sse: bool,
    max_event_bytes: usize,
) -> Result<(Value, Option<u64>), &'static str> {
    const UNDECODABLE: &str = "upstream response body could not be decoded";
    const REPORTED_ERROR: &str = "upstream reported an error in a successful response";
    if upstream_is_sse {
        let frames = collect_sse_frames(byte_stream, max_event_bytes)
            .await
            .map_err(|_| UNDECODABLE)?;
        if frames.iter().any(|frame| {
            let value = serde_json::from_str::<Value>(&frame.data).ok();
            is_upstream_failure(upstream_format, frame.event.as_deref(), value.as_ref())
        }) {
            return Err(REPORTED_ERROR);
        }
        // Translated/aggregated usage can contain default zeros; use only upstream reports.
        let tokens = frames
            .iter()
            .rev()
            .filter_map(|frame| serde_json::from_str::<Value>(&frame.data).ok())
            .find_map(|value| output_tokens(upstream_format, &value));
        let json = aggregate_sse_to_client_json(upstream_format, client_format, &frames)
            .map_err(|_| UNDECODABLE)?;
        Ok((json, tokens))
    } else {
        let raw_body = collect_stream_bytes(byte_stream, 4 * 1024 * 1024)
            .await
            .map_err(|_| UNDECODABLE)?;
        let upstream_json = serde_json::from_slice::<Value>(&raw_body).map_err(|_| UNDECODABLE)?;
        if is_upstream_failure(upstream_format, None, Some(&upstream_json)) {
            return Err(REPORTED_ERROR);
        }
        let tokens = output_tokens(upstream_format, &upstream_json);
        let json = translate_response(upstream_format, client_format, &upstream_json)
            .map_err(|_| UNDECODABLE)?;
        Ok((json, tokens))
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
