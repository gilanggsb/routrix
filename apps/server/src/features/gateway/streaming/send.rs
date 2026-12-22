//! Sends frames to the client through the restorer.

use std::convert::Infallible;

use bytes::Bytes;
use tokio::sync::mpsc::Sender;

use crate::stream::{SseFrame, sse_comment_bytes};

use super::relay::StreamRelayState;

/// Sends one client-format frame through the restorer. The restorer may hold text back or
/// add flushed tails, so zero or more frames go out. Returns false when the client left
/// before `[DONE]`.
pub(super) async fn send_restored(
    tx: &Sender<Result<Bytes, Infallible>>,
    relay: &mut StreamRelayState,
    frame: SseFrame,
) -> bool {
    if relay.client_gone {
        return true;
    }
    let is_final = relay.restorer.is_final_frame(&frame);
    let mut outs = relay.restorer.on_frame(frame);
    // The final frame is the last one out. The comment goes right before it, after any tail.
    let last = if is_final { outs.pop() } else { None };
    for out in &outs {
        if !send_frame(tx, relay, out).await {
            return false;
        }
    }
    if let Some(last) = last {
        if let Some(comment) = relay.restorer.privacy_comment()
            && !send_bytes(tx, relay, sse_comment_bytes(&comment)).await
        {
            return false;
        }
        return send_frame(tx, relay, &last).await;
    }
    true
}

/// Releases every held tail at the end of the upstream stream.
pub(super) async fn flush_restorer(
    tx: &Sender<Result<Bytes, Infallible>>,
    relay: &mut StreamRelayState,
) {
    // After `[DONE]` the client already has its last frame; a tail would arrive behind it.
    if relay.client_gone || relay.done_forwarded {
        return;
    }
    for out in relay.restorer.finish() {
        if !send_frame(tx, relay, &out).await {
            relay.disconnected = true;
            return;
        }
    }
}

/// Sends one frame. A close after `[DONE]` is not an error: the relay keeps draining.
async fn send_frame(
    tx: &Sender<Result<Bytes, Infallible>>,
    relay: &mut StreamRelayState,
    frame: &SseFrame,
) -> bool {
    send_bytes(tx, relay, frame.to_sse_bytes()).await
}

async fn send_bytes(
    tx: &Sender<Result<Bytes, Infallible>>,
    relay: &mut StreamRelayState,
    bytes: Vec<u8>,
) -> bool {
    if tx.send(Ok(Bytes::from(bytes))).await.is_err() {
        if !relay.done_forwarded {
            return false;
        }
        relay.client_gone = true;
    }
    true
}
