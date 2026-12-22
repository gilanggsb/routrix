//! Handling of a candidate that answered 2xx: stream relay or buffered JSON with usage record.

use std::sync::Arc;

use axum::{
    Json,
    http::{StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    db::{DbError, ExecutionCandidate, UsageRecordInput},
    features::privacy::{PrivacyReport, RestoreStats, restore_client_json},
    outbound::OutboundByteStream,
    shared::{
        console_log::{LogEntry, console_log, format_duration_ms},
        http::{ActiveRequestGuard, ApiError, headers_to_json, next_detail_id},
    },
};

use super::{
    super::{
        admission,
        executor::ExecutionContext,
        response_meta::{finish_reason, response_detail},
        streaming::{StreamResponseContext, stream_gateway_response},
        translate::extract_usage_tokens_with_cached,
    },
    build_usage_meta, elapsed_ms,
    privacy_record::{with_privacy_header, with_restore_detail},
    upstream::decode_non_streaming_response,
    with_privacy,
};

pub(crate) async fn finish_successful_candidate(
    ctx: &ExecutionContext<'_>,
    candidate: ExecutionCandidate,
    byte_stream: OutboundByteStream,
    guard: ActiveRequestGuard,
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
        let stream_ctx = stream_context(ctx, candidate, guard, resp_headers_json, upstream_is_sse);
        return stream_gateway_response(byte_stream, permit, stream_ctx);
    }

    let mut client_json = match decode_non_streaming_response(
        byte_stream,
        candidate.format,
        ctx.client_format,
        upstream_is_sse,
    )
    .await
    {
        Ok(json) => json,
        Err(_) => return reject_undecodable(ctx, &candidate, guard, permit),
    };

    // Usage counts are numbers, so restoring text first does not change them. The stats go
    // to the request detail and the response header.
    let restore = restore_client_json(&mut client_json, &ctx.redaction_map);
    if let Err(error) =
        record_success_usage(ctx, &candidate, &client_json, resp_headers_json, restore).await
    {
        return reject_usage_failure(ctx, &candidate, guard, permit, &error);
    }
    guard.finish_success();
    log_success(ctx, &candidate);
    let response = with_privacy_header(
        (StatusCode::OK, Json(client_json)).into_response(),
        ctx.privacy.as_ref(),
        restore,
    );
    attach_permit(response, permit)
}

fn attach_permit(response: Response, permit: Option<admission::Ownership>) -> Response {
    match permit {
        Some(owner) => admission::attach(response, owner),
        None => response,
    }
}

fn stream_context(
    ctx: &ExecutionContext<'_>,
    candidate: ExecutionCandidate,
    guard: ActiveRequestGuard,
    resp_headers_json: Value,
    upstream_is_sse: bool,
) -> StreamResponseContext {
    StreamResponseContext {
        db: Arc::clone(ctx.db),
        live_usage: Arc::clone(&ctx.state.live_usage),
        active_guard: Some(guard),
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
        privacy_detail: ctx.privacy_detail(),
        privacy_header: ctx.privacy.as_ref().map(PrivacyReport::header_value),
        redaction_map: Arc::clone(&ctx.redaction_map),
        resp_headers_json,
        upstream_is_sse,
        request_id: ctx.request_id.clone(),
        started: ctx.started,
    }
}

/// The 2xx body could not be decoded: end the guard, log it, and answer 502.
fn reject_undecodable(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    guard: ActiveRequestGuard,
    permit: Option<admission::Ownership>,
) -> Response {
    guard.finish_error();
    console_log().push(
        LogEntry::error("gateway", "invalid upstream response")
            .detail("upstream response body could not be decoded")
            .request_id(ctx.request_id.clone())
            .api_key_name_opt(ctx.api_key_name.as_deref())
            .provider(candidate.provider.clone())
            .provider_name(candidate.provider_display_name())
            .model(candidate.upstream_model.clone())
            .requested_model(ctx.requested_model.clone())
            .status(502)
            .duration_ms(elapsed_ms(ctx.started)),
    );
    attach_permit(ApiError::BadGateway.into_response(), permit)
}

/// The usage record could not be stored: end the guard, log it, and answer 503.
fn reject_usage_failure(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    guard: ActiveRequestGuard,
    permit: Option<admission::Ownership>,
    error: &DbError,
) -> Response {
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
    attach_permit(err_response, permit)
}

fn log_success(ctx: &ExecutionContext<'_>, candidate: &ExecutionCandidate) {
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
}

async fn record_success_usage(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    client_json: &Value,
    resp_headers_json: Value,
    restore: RestoreStats,
) -> Result<(), DbError> {
    let tokens = extract_usage_tokens_with_cached(ctx.client_format, client_json);
    let (prompt_tokens, completion_tokens, cached_tokens) = tokens;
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
    let input = success_usage_input(
        ctx,
        candidate,
        client_json,
        resp_headers_json,
        restore,
        (tokens, cost),
    );
    let result = ctx.db.record_usage_and_detail(&input).await;
    ctx.state.live_usage.notify_update();
    result
}

fn success_usage_input(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    client_json: &Value,
    resp_headers_json: Value,
    restore: RestoreStats,
    ((prompt_tokens, completion_tokens, cached_tokens), cost): ((i64, i64, i64), f64),
) -> UsageRecordInput {
    let detail_id = next_detail_id("req", ctx.now_secs);
    UsageRecordInput {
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
        detail_data: with_privacy(
            json!({
                "request": {
                    "requestedModel": ctx.requested_model,
                    "resolvedModel": candidate.upstream_model,
                    "headers": ctx.req_headers_json
                },
                "provider": { "response": { "headers": resp_headers_json, "status": 200 } },
                "response": response_detail(
                    200,
                    false,
                    finish_reason(client_json).as_deref(),
                    (prompt_tokens, completion_tokens, cached_tokens),
                    ctx.started,
                    None,
                )
            }),
            with_restore_detail(ctx.privacy_detail(), restore, &ctx.redaction_map),
        ),
    }
}
