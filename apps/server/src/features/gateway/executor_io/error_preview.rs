//! Detail record and masked body preview of an upstream client error.

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::{
    db::{ExecutionCandidate, UsageRecordInput},
    features::{
        privacy::{RuleSet, known::KnownCredentials, mask_text},
        providers::custom_headers::redact_secrets,
    },
    outbound::OutboundByteStream,
    shared::{
        console_log::{LogEntry, console_log},
        http::{headers_to_json, next_detail_id},
        security::{scrub_inline_error_secrets, scrub_inline_secrets_in_value},
    },
};

use super::{
    super::{executor::ExecutionContext, response_meta::response_detail},
    build_usage_meta, with_privacy,
};

const MAX_ERROR_BODY_PREVIEW_BYTES: usize = 4096;

pub(crate) async fn record_client_error_detail(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    secrets: &[String],
    byte_stream: OutboundByteStream,
) -> Option<String> {
    let status = byte_stream.status;
    let resp_headers_json = headers_to_json(&byte_stream.headers);
    let body_preview = collect_error_body_preview(
        byte_stream,
        MAX_ERROR_BODY_PREVIEW_BYTES,
        &ctx.rules,
        &ctx.known,
        secrets,
    )
    .await;
    // Preview is already scrubbed by `collect_error_body_preview`.
    let body_text = body_preview.as_ref().map(|body| match body {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    });
    let provider_response = provider_response_json(&resp_headers_json, status, body_preview);
    let input = client_error_usage_input(ctx, candidate, status, provider_response);
    if let Err(error) = ctx.db.record_usage_and_detail(&input).await {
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

fn provider_response_json(
    resp_headers_json: &Value,
    status: StatusCode,
    body_preview: Option<Value>,
) -> Value {
    let mut provider_response = json!({
        "headers": resp_headers_json,
        "status": status.as_u16()
    });
    if let Some(body) = body_preview
        && let Some(obj) = provider_response.as_object_mut()
    {
        obj.insert("body".to_owned(), body);
    }
    provider_response
}

fn client_error_usage_input(
    ctx: &ExecutionContext<'_>,
    candidate: &ExecutionCandidate,
    status: StatusCode,
    provider_response: Value,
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
    }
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

/// Runs the preview masking again on a stored body, with today's rules.
pub(crate) fn remask_preview(value: &mut Value, rules: &RuleSet, known: &KnownCredentials) {
    match value {
        Value::String(text) => *text = mask_text(&scrub_inline_error_secrets(text), rules, known),
        other => {
            scrub_inline_secrets_in_value(other);
            mask_value_strings(other, rules, known);
        }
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

/// Reads up to `read_limit` bytes, then ends the stream. The flag tells if the read was cut.
async fn read_capped(mut stream: OutboundByteStream, read_limit: usize) -> (Vec<u8>, bool) {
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
    (buf, read_cut)
}

/// Builds the stored preview of an upstream error body. Secrets and personal data are
/// masked before the byte cut, so a value on the boundary is never stored in part.
/// This runs in every privacy mode, `off` included.
async fn collect_error_body_preview(
    stream: OutboundByteStream,
    max_bytes: usize,
    rules: &RuleSet,
    known: &KnownCredentials,
    secrets: &[String],
) -> Option<Value> {
    let (mut buf, read_cut) = read_capped(stream, max_bytes + PREVIEW_MASK_MARGIN_BYTES).await;
    if read_cut {
        buf.truncate(buf.len().saturating_sub(PREVIEW_TAIL_GUARD_BYTES));
    }
    // Custom header secrets first: the known-credential matcher does not hold them.
    let raw_text = redact_secrets(&String::from_utf8_lossy(&buf), secrets);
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
