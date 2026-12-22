//! Outbound upstream request construction and non-streaming response decoding.

use axum::response::{IntoResponse, Response};
use serde_json::Value;

use crate::{
    db::ExecutionCandidate,
    outbound::{OutboundByteStream, OutboundError, OutboundProxyConfig, OutboundRequest},
    shared::http::{ApiError, map_outbound_error},
    stream::collect_sse_frames,
};

use super::super::{
    executor::ExecutionContext,
    translate::{
        FormatLabel, NormalizedChatRequest, aggregate_sse_to_client_json, maybe_emit_request_trace,
        render_request, translate_response,
    },
};

pub(crate) async fn build_upstream_request(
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

pub(super) async fn decode_non_streaming_response(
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
