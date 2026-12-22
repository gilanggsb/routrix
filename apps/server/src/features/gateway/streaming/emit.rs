//! Translates upstream SSE frames to the client format and sends them.

use std::convert::Infallible;

use bytes::Bytes;
use serde_json::Value;
use tokio::sync::mpsc::Sender;

use crate::stream::SseFrame;

use super::{
    super::{
        response_meta::finish_reason,
        translate::{extract_sse_usage_tokens, translate_sse_event},
    },
    StreamResponseContext,
    relay::StreamRelayState,
    send::send_restored,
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
    frame: &SseFrame,
) {
    if !frame.is_done()
        && let Ok(up_val) = serde_json::from_str::<Value>(&frame.data)
    {
        apply_usage(
            relay,
            extract_sse_usage_tokens(ctx.upstream_format, &up_val),
        );
    }
    if let Some(acc) = relay.tool_schema_trace.as_mut() {
        acc.observe_before(frame);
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
        let upstream_done = frame.is_done();
        observe_upstream_frame(ctx, relay, &frame);
        for out_frame in translate_sse_event(
            ctx.upstream_format,
            ctx.client_format,
            &frame,
            &mut relay.translator_state,
        ) {
            observe_client_frame(ctx, relay, &out_frame);
            if !send_restored(tx, relay, out_frame).await {
                return false;
            }
        }
        if upstream_done && !relay.client_gone {
            relay.done_forwarded = true;
        }
    }
    true
}
