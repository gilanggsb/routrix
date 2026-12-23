//! Tells the client why its stream failed and closes what is left open.

use std::convert::Infallible;

use bytes::Bytes;
use tokio::sync::mpsc::Sender;

use crate::stream::StreamError;

use super::{
    super::translate::{FormatLabel, StreamFailure, done_frame, error_frame},
    StreamResponseContext,
    emit::emit_translated_sse_frames,
    relay::StreamRelayState,
    send::{flush_restorer, send_restored},
};

pub(super) fn parser_failure(error: &StreamError) -> StreamFailure {
    match error {
        StreamError::EventTooLarge => StreamFailure::ResponseTooLarge,
        _ => StreamFailure::InvalidStream,
    }
}

/// Records why the stream failed and tells the client once. A response that is
/// already complete, or already failed, is left alone.
pub(super) async fn fail(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
    failure: StreamFailure,
) {
    if relay.answered() || relay.failure.is_some() {
        return;
    }
    relay.failure = Some(failure);
    // The text already received still goes out in full.
    flush_restorer(tx, ctx, relay).await;
    if relay.disconnected {
        return;
    }
    let frame = error_frame(ctx.client_format, failure, &relay.translator_state);
    if !send_restored(tx, ctx, relay, frame).await {
        relay.disconnected = true;
    }
}

/// Fails a stream that ended unfinished, then adds the terminal marker the
/// client still needs.
pub(super) async fn close_client_stream(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) {
    if relay.disconnected {
        return;
    }
    fail(tx, ctx, relay, StreamFailure::UpstreamDisconnected).await;
    if !relay.disconnected {
        flush_restorer(tx, ctx, relay).await;
    }
    if relay.disconnected || relay.done_forwarded || relay.client_gone {
        return;
    }
    let delivered = if relay.failure.is_some() {
        // Claude and Responses clients end with the error frame itself.
        ctx.client_format != FormatLabel::OpenAi
            || send_restored(tx, ctx, relay, done_frame()).await
    } else if ctx.upstream_is_sse
        && (ctx.client_format == FormatLabel::OpenAi || ctx.upstream_format == FormatLabel::OpenAi)
    {
        // An OpenAI upstream may finish with only `finish_reason`.
        emit_translated_sse_frames(tx, vec![done_frame()], ctx, relay).await
    } else {
        true
    };
    if !delivered {
        relay.disconnected = true;
    }
}
