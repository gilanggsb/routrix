//! Outbound upstream request construction and non-streaming response decoding.

use axum::response::{IntoResponse, Response};
use serde_json::Value;

use crate::{
    db::ExecutionCandidate,
    features::providers::custom_headers::resolve_headers,
    outbound::{OutboundByteStream, OutboundError, OutboundProxyConfig, OutboundRequest},
    shared::{
        console_log::{LogEntry, console_log},
        http::{ApiError, map_outbound_error, model_caps::supports_vision},
    },
    stream::collect_sse_frames,
};

use super::super::{
    executor::ExecutionContext,
    monitoring::{is_upstream_failure, output_tokens},
    translate::{
        ContentPart, FormatLabel, NormalizedChatRequest, NormalizedMessage,
        aggregate_sse_to_client_json, maybe_emit_request_trace, render_request, translate_response,
    },
};

pub(crate) async fn build_upstream_request(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    normalized: &NormalizedChatRequest,
    raw_request_body: &Value,
    upstream_url: String,
) -> Result<(OutboundRequest, Vec<String>), Response> {
    let prepared_req = prepare_request(normalized, &candidate.upstream_model);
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

    let (_, keys) = ctx
        .state
        .persistence()
        .map_err(IntoResponse::into_response)?;
    let custom = resolve_headers(ctx.db, keys.as_ref(), &candidate.headers)
        .await
        .map_err(IntoResponse::into_response)?;
    let mut req = OutboundRequest::post(upstream_url, encoded_body)
        .with_headers(headers)
        .with_custom_headers(custom.headers);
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
    Ok((req, custom.secrets))
}

const IMAGE_OMITTED: &str = "[image omitted: model has no vision support]";

/// The request for one attempt. A model without vision gets a copy whose images
/// are text placeholders; the shared request keeps its images for the next candidate.
fn prepare_request(normalized: &NormalizedChatRequest, model: &str) -> NormalizedChatRequest {
    let image_count = normalized
        .messages
        .iter()
        .flat_map(|message| &message.content)
        .filter(|part| matches!(part, ContentPart::Image(_)))
        .count();
    if image_count == 0 || supports_vision(model) {
        let mut prepared = normalized.clone();
        prepared.model = model.to_owned();
        return prepared;
    }
    console_log().push(LogEntry::info(
        "gateway",
        format!("{image_count} image(s) replaced by a placeholder: {model} has no vision support"),
    ));
    NormalizedChatRequest {
        model: model.to_owned(),
        system: normalized.system.clone(),
        messages: normalized
            .messages
            .iter()
            .map(|message| NormalizedMessage {
                role: message.role.clone(),
                content: message.content.iter().map(omit_image).collect(),
                reasoning_content: message.reasoning_content.clone(),
                tool_calls: message.tool_calls.clone(),
                tool_call_id: message.tool_call_id.clone(),
            })
            .collect(),
        tools: normalized.tools.clone(),
        stream: normalized.stream,
        temperature: normalized.temperature,
        max_tokens: normalized.max_tokens,
    }
}

fn omit_image(part: &ContentPart) -> ContentPart {
    match part {
        ContentPart::Text(text) => ContentPart::Text(text.clone()),
        ContentPart::Image(_) => ContentPart::Text(IMAGE_OMITTED.to_owned()),
    }
}

pub(super) async fn decode_non_streaming_response(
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

pub(crate) fn provider_endpoint_url(base_url: &str, format: FormatLabel) -> String {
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
