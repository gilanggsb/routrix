//! Outbound upstream request construction, response decoding, and usage recording.

use std::{sync::Arc, time::Instant};

use axum::{
    Json,
    http::{HeaderName, HeaderValue, StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    db::{DbError, ExecutionCandidate, UsageRecordInput},
    outbound::{OutboundByteStream, OutboundError, OutboundProxyConfig, OutboundRequest},
    shared::{
        console_log::{LogEntry, console_log, format_duration_ms},
        http::{ActiveRequestGuard, ApiError, headers_to_json, map_outbound_error, next_detail_id},
        security::{scrub_inline_error_secrets, scrub_inline_secrets_in_value},
    },
    stream::collect_sse_frames,
};

use crate::features::privacy::{
    PrivacyReport, RedactionMap, RestoreStats, RuleSet, known::KnownCredentials, mask_text,
    restore_client_json,
};

use super::{
    admission,
    executor::ExecutionContext,
    response_meta::{finish_reason, response_detail},
    streaming::{StreamResponseContext, stream_gateway_response},
    translate::{
        FormatLabel, NormalizedChatRequest, aggregate_sse_to_client_json,
        extract_usage_tokens_with_cached, maybe_emit_request_trace, render_request,
        translate_response,
    },
};

pub(super) const PRIVACY_HEADER: &str = "x-routrix-privacy";

pub(super) async fn build_upstream_request(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    normalized: &NormalizedChatRequest,
    raw_request_body: &Value,
    upstream_url: String,
) -> Result<OutboundRequest, Response> {
    let mut prepared_req = normalized.clone();
    prepared_req.model = candidate.upstream_model.clone();
    let translated_req = render_request(candidate.format, &prepared_req);
    maybe_emit_request_trace(
        ctx.client_format,
        candidate.format,
        raw_request_body,
        &prepared_req,
        &translated_req,
    );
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

/// Adds the `privacy` object to a request detail when the firewall scanned the request.
pub(super) fn with_privacy(mut data: Value, privacy: Option<Value>) -> Value {
    if let (Some(privacy), Some(obj)) = (privacy, data.as_object_mut()) {
        obj.insert("privacy".to_owned(), privacy);
    }
    data
}

/// Records the detail of a request the firewall blocked and builds the 400 response.
/// The body names categories only.
pub(super) async fn record_privacy_block(
    ctx: &ExecutionContext<'_>,
    report: &PrivacyReport,
) -> Response {
    record_privacy_rejection(ctx, report, StatusCode::BAD_REQUEST).await;
    (
        StatusCode::BAD_REQUEST,
        Json(json!({
            "error": "sensitive data blocked",
            "code": "privacy_blocked",
            "types": report.blocked_types,
        })),
    )
        .into_response()
}

/// Records the detail of a request rejected because a privacy guard failed and builds the
/// 500 response. The body holds the request id so the client can quote it to the admin,
/// who finds the same id in the console log and `guardError` in the request detail.
pub(super) async fn record_privacy_guard_failure(
    ctx: &ExecutionContext<'_>,
    report: &PrivacyReport,
) -> Response {
    record_privacy_rejection(ctx, report, StatusCode::INTERNAL_SERVER_ERROR).await;
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({
            "error": "privacy check failed",
            "code": "privacy_internal_error",
            "requestId": ctx.request_id,
        })),
    )
        .into_response()
}

/// Stores the usage row and detail of a request that never reached a provider.
async fn record_privacy_rejection(
    ctx: &ExecutionContext<'_>,
    report: &PrivacyReport,
    status: StatusCode,
) {
    let detail_id = next_detail_id("req", ctx.now_secs);
    if let Err(error) = ctx
        .db
        .record_usage_and_detail(&UsageRecordInput {
            timestamp: ctx.timestamp.clone(),
            date_key: ctx.date_key.clone(),
            provider: None,
            model: Some(ctx.requested_model.clone()),
            connection_id: None,
            api_key_id: ctx.api_key_id.clone(),
            endpoint: Some(ctx.endpoint.to_owned()),
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_tokens: 0,
            cost: 0.0,
            meta: None,
            detail_id,
            status: i64::from(status.as_u16()),
            detail_data: with_privacy(
                json!({
                    "request": {
                        "requestId": ctx.request_id,
                        "requestedModel": ctx.requested_model,
                        "headers": ctx.req_headers_json
                    },
                    "response": response_detail(
                        status.as_u16(),
                        ctx.normalized_request.stream,
                        None,
                        (0, 0, 0),
                        ctx.started,
                        None,
                    )
                }),
                Some(report.to_detail_json()),
            ),
        })
        .await
    {
        console_log().push_stderr(
            LogEntry::error(
                "gateway",
                format!("privacy block detail persistence failed: {error}"),
            )
            .request_id(ctx.request_id.clone())
            .api_key_name_opt(ctx.api_key_name.as_deref()),
        );
    }
    ctx.state.live_usage.notify_update();
}

/// Adds the `restore` counts to the `privacy` detail when this request was redacted.
pub(super) fn with_restore_detail(
    privacy: Option<Value>,
    restore: RestoreStats,
    map: &RedactionMap,
) -> Option<Value> {
    let mut privacy = privacy?;
    if !map.is_empty()
        && let Some(object) = privacy.as_object_mut()
    {
        object.insert("restore".to_owned(), restore.to_detail_json());
    }
    Some(privacy)
}

/// Sets `X-Routrix-Privacy` when the firewall scanned the request.
pub(super) fn with_privacy_header(
    mut response: Response,
    report: Option<&PrivacyReport>,
    restore: RestoreStats,
) -> Response {
    if let Some(report) = report
        && let Ok(value) = HeaderValue::from_str(&report.header_value_with(restore))
    {
        response
            .headers_mut()
            .insert(HeaderName::from_static(PRIVACY_HEADER), value);
    }
    response
}

const MAX_ERROR_BODY_PREVIEW_BYTES: usize = 4096;

pub(super) async fn record_client_error_detail(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    byte_stream: OutboundByteStream,
) -> Option<String> {
    let status = byte_stream.status;
    let resp_headers_json = headers_to_json(&byte_stream.headers);
    let body_preview = collect_error_body_preview(
        byte_stream,
        MAX_ERROR_BODY_PREVIEW_BYTES,
        &ctx.rules,
        &ctx.known,
    )
    .await;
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
            detail_data: with_privacy(
                json!({
                    "request": {
                        "requestedModel": ctx.requested_model,
                        "resolvedModel": candidate.upstream_model,
                        "headers": ctx.req_headers_json
                    },
                    "provider": { "response": provider_response },
                    "response": response_detail(
                        status.as_u16(),
                        ctx.normalized_request.stream,
                        None,
                        (0, 0, 0),
                        ctx.started,
                        None,
                    )
                }),
                ctx.privacy_detail(),
            ),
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

/// Extra bytes read past the preview limit so a value that straddles the limit is masked
/// whole before the cut. Also the tail that is dropped when the read itself was cut.
const PREVIEW_MASK_MARGIN_BYTES: usize = 8192;
const PREVIEW_TAIL_GUARD_BYTES: usize = 512;

/// Masks every string inside a parsed JSON value.
fn mask_value_strings(value: &mut Value, rules: &RuleSet, known: &KnownCredentials) {
    match value {
        Value::String(text) => *text = mask_text(text, rules, known),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|v| mask_value_strings(v, rules, known)),
        Value::Object(map) => map
            .values_mut()
            .for_each(|v| mask_value_strings(v, rules, known)),
        _ => {}
    }
}

/// Largest char boundary of `text` that is at most `max` bytes.
fn floor_char_boundary(text: &str, max: usize) -> usize {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// End of the text without its last, possibly partial, token. Tokens are split on
/// whitespace and on quote or bracket characters that never sit inside a value.
fn whole_token_end(text: &str) -> usize {
    text.char_indices()
        .rev()
        .find(|(_, c)| {
            c.is_whitespace()
                || matches!(
                    c,
                    '"' | '\'' | ',' | ';' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}'
                )
        })
        .map_or(0, |(i, _)| i)
}

/// Builds the stored preview of an upstream error body. Secrets and personal data are
/// masked before the byte cut, so a value on the boundary is never stored in part.
/// This runs in every privacy mode, `off` included.
async fn collect_error_body_preview(
    mut stream: OutboundByteStream,
    max_bytes: usize,
    rules: &RuleSet,
    known: &KnownCredentials,
) -> Option<Value> {
    let read_limit = max_bytes + PREVIEW_MASK_MARGIN_BYTES;
    let mut buf = Vec::new();
    let mut read_cut = false;
    while let Some(item) = stream.rx.recv().await {
        let Ok(chunk) = item else {
            break;
        };
        if buf.len() >= read_limit {
            read_cut = true;
            break;
        }
        let remaining = read_limit - buf.len();
        if chunk.len() > remaining {
            buf.extend_from_slice(&chunk[..remaining]);
            read_cut = true;
            break;
        }
        buf.extend_from_slice(&chunk);
    }
    stream.finish_cleanup().await;
    if read_cut {
        buf.truncate(buf.len().saturating_sub(PREVIEW_TAIL_GUARD_BYTES));
    }
    let raw_text = String::from_utf8_lossy(&buf);
    let mut trimmed = raw_text.trim();
    if read_cut {
        // The tail may hold a value that was cut in half. Drop the last token whole.
        trimmed = trimmed[..whole_token_end(trimmed)].trim_end();
    }
    if trimmed.is_empty() {
        return None;
    }
    let too_long = read_cut || buf.len() > max_bytes;
    if !too_long && let Ok(mut parsed) = serde_json::from_str::<Value>(trimmed) {
        scrub_inline_secrets_in_value(&mut parsed);
        mask_value_strings(&mut parsed, rules, known);
        return Some(parsed);
    }
    let masked = mask_text(&scrub_inline_error_secrets(trimmed), rules, known);
    if masked.len() <= max_bytes && !read_cut && !too_long {
        return Some(Value::String(masked));
    }
    let end = floor_char_boundary(&masked, max_bytes);
    Some(Value::String(format!("{}…[truncated]", &masked[..end])))
}

pub(super) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(super) async fn finish_successful_candidate(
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
        let response = stream_gateway_response(
            byte_stream,
            permit,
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
            },
        );
        return response;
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
        Err(_) => {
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
            return match permit {
                Some(owner) => admission::attach(ApiError::BadGateway.into_response(), owner),
                None => ApiError::BadGateway.into_response(),
            };
        }
    };

    // Usage counts are numbers, so restoring text first does not change them. The stats go
    // to the request detail and the response header.
    let restore = restore_client_json(&mut client_json, &ctx.redaction_map);
    if let Err(error) =
        record_success_usage(ctx, &candidate, &client_json, resp_headers_json, restore).await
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
    let response = with_privacy_header(
        (StatusCode::OK, Json(client_json)).into_response(),
        ctx.privacy.as_ref(),
        restore,
    );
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
    restore: RestoreStats,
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

#[cfg(test)]
mod whole_token_end_tests {
    use super::whole_token_end;

    #[test]
    fn drops_only_the_last_partial_token() {
        assert_eq!(whole_token_end("alpha beta gam"), 10);
        assert_eq!(whole_token_end("{\"a\":\"b@c"), 5);
        assert_eq!(whole_token_end("single"), 0);
        assert_eq!(whole_token_end("tail é"), 4);
    }
}
