//! Translates upstream SSE frames to the client format and sends them.

use std::convert::Infallible;

use bytes::Bytes;
use serde_json::Value;
use tokio::sync::mpsc::Sender;

use crate::stream::SseFrame;

use super::{
    super::{
        monitoring::{is_upstream_failure, output_tokens},
        response_meta::finish_reason,
        translate::{FormatLabel, StreamFailure, extract_sse_usage_tokens, translate_sse_event},
    },
    StreamResponseContext,
    fail::fail,
    relay::StreamRelayState,
    send::send_restored,
    terminal::is_upstream_terminal,
};

/// Keeps the last non-zero token counts of a frame.
fn apply_usage(relay: &mut StreamRelayState, (p, c, cached): (i64, i64, i64)) {
    if p > 0 {
        relay.prompt_tokens = p;
    }
    if c > 0 {
        relay.completion_tokens = c;
    }
    if cached > 0 {
        relay.cached_tokens = cached;
    }
}

fn observe_upstream_frame(
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
    value: Option<&Value>,
) {
    let Some(value) = value else {
        return;
    };
    if let (Some(monitoring), Some(tokens)) =
        (&ctx.monitoring, output_tokens(ctx.upstream_format, value))
    {
        monitoring.stream_usage(tokens, Some(monitoring.since_attempt()));
    }
    apply_usage(relay, extract_sse_usage_tokens(ctx.upstream_format, value));
    // Kept for a failure frame on a same-format Responses stream.
    if ctx.upstream_format == FormatLabel::OpenAiResponses
        && let Some(id) = value.pointer("/response/id").and_then(Value::as_str)
    {
        relay.translator_state.response_id = Some(id.to_owned());
    }
}

fn observe_client_frame(
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
    out_frame: &SseFrame,
) {
    if let Some(acc) = relay.tool_schema_trace.as_mut() {
        acc.observe_after(out_frame);
    }
    if !out_frame.is_done()
        && let Ok(val) = serde_json::from_str::<Value>(&out_frame.data)
    {
        if let Some(reason) = finish_reason(&val) {
            relay.finish_reason = Some(reason);
        }
        apply_usage(relay, extract_sse_usage_tokens(ctx.client_format, &val));
    }
}

pub(super) async fn emit_translated_sse_frames(
    tx: &Sender<Result<Bytes, Infallible>>,
    frames: Vec<SseFrame>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) -> bool {
    for frame in frames {
        let value = (!frame.is_done())
            .then(|| serde_json::from_str::<Value>(&frame.data).ok())
            .flatten();
        observe_upstream_frame(ctx, relay, value.as_ref());
        if !relay.answered()
            && relay.failure.is_none()
            && is_upstream_failure(ctx.upstream_format, frame.event.as_deref(), value.as_ref())
        {
            // Translation would drop the error, so replace it. Same-format
            // clients get the upstream frame unchanged below.
            if ctx.client_format != ctx.upstream_format {
                fail(tx, ctx, relay, StreamFailure::UpstreamError).await;
                return !relay.disconnected;
            }
            relay.failure = Some(StreamFailure::UpstreamError);
        }
        let finished = relay.failure.is_none() && is_upstream_terminal(ctx.upstream_format, &frame);
        if let Some(acc) = relay.tool_schema_trace.as_mut() {
            acc.observe_before(&frame);
        }
        for out_frame in translate_sse_event(
            ctx.upstream_format,
            ctx.client_format,
            &frame,
            &mut relay.translator_state,
        ) {
            observe_client_frame(ctx, relay, &out_frame);
            if !send_restored(tx, ctx, relay, out_frame).await {
                return false;
            }
        }
        if relay.translator_state.exceeded() {
            fail(tx, ctx, relay, StreamFailure::ResponseTooLarge).await;
            return !relay.disconnected;
        }
        relay.upstream_finished |= finished;
    }
    true
}
