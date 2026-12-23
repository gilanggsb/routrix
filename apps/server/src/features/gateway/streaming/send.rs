//! Sends frames to the client through the restorer.

use std::convert::Infallible;

use bytes::Bytes;
use serde_json::Value;
use tokio::sync::mpsc::Sender;

use crate::stream::{SseFrame, sse_comment_bytes};

use super::{
    super::{monitoring::has_content, translate::FormatLabel},
    StreamResponseContext,
    relay::StreamRelayState,
    terminal::is_client_terminal,
};

/// Sends one client-format frame through the restorer. The restorer may hold text back or
/// add flushed tails, so zero or more frames go out. Returns false when the client left
/// before the terminal marker.
pub(super) async fn send_restored(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
    frame: SseFrame,
) -> bool {
    // OpenAI clients get exactly one `[DONE]`.
    if relay.client_gone || (frame.is_done() && relay.done_forwarded) {
        return true;
    }
    let is_final = relay.restorer.is_final_frame(&frame);
    let mut outs = relay.restorer.on_frame(frame);
    // The final frame is the last one out. The comment goes right before it, after any tail.
    let last = if is_final { outs.pop() } else { None };
    for out in &outs {
        if !send_frame(tx, ctx, relay, out).await {
            return false;
        }
    }
    if let Some(last) = last {
        if let Some(comment) = relay.restorer.privacy_comment()
            && !send_bytes(tx, ctx, relay, sse_comment_bytes(&comment), false).await
        {
            return false;
        }
        return send_frame(tx, ctx, relay, &last).await;
    }
    true
}

/// Releases every held tail at the end of the upstream stream.
pub(super) async fn flush_restorer(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) {
    // After `[DONE]` the client already has its last frame; a tail would arrive behind it.
    if relay.client_gone || relay.done_forwarded {
        return;
    }
    for out in relay.restorer.finish() {
        if !send_frame(tx, ctx, relay, &out).await {
            relay.disconnected = true;
            return;
        }
    }
}

/// Sends one frame. A close after the terminal marker is not an error: the relay keeps
/// draining.
async fn send_frame(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
    frame: &SseFrame,
) -> bool {
    let content = ctx.monitoring.is_some() && shows_content(ctx.client_format, frame);
    if !send_bytes(tx, ctx, relay, frame.to_sse_bytes(), content).await {
        return false;
    }
    relay.done_forwarded |= !relay.client_gone && is_client_terminal(ctx.client_format, frame);
    true
}

fn shows_content(format: FormatLabel, frame: &SseFrame) -> bool {
    !frame.is_done()
        && serde_json::from_str::<Value>(&frame.data)
            .is_ok_and(|value| has_content(format, frame.event.as_deref(), &value))
}

pub(super) async fn send_bytes(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
    bytes: Vec<u8>,
    content: bool,
) -> bool {
    let Ok(permit) = tx.reserve().await else {
        relay.client_gone = relay.done_forwarded;
        return relay.done_forwarded;
    };
    if let Some(monitoring) = &ctx.monitoring {
        monitoring.stream_progress(bytes.len(), content);
    }
    permit.send(Ok(Bytes::from(bytes)));
    true
}
