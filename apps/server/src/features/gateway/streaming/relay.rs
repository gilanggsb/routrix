//! Relay state and the upstream read loop.

use std::{convert::Infallible, sync::Arc};

use bytes::Bytes;
use tokio::sync::mpsc::Sender;

use crate::{
    features::privacy::StreamRestorer,
    outbound::{OutboundByteStream, OutboundError},
    stream::SseLineParser,
};

use super::{
    super::{
        executor_io::elapsed_ms,
        stream_peek::Replay,
        translate::{SseToolArgsTraceAccumulator, StreamFailure, StreamTranslatorState},
    },
    StreamResponseContext,
    emit::emit_translated_sse_frames,
    fail::{fail, parser_failure},
    json_body::relay_json_body,
    send::flush_restorer,
};

pub(super) struct StreamRelayState {
    pub(super) parser: SseLineParser,
    pub(super) translator_state: StreamTranslatorState,
    pub(super) prompt_tokens: i64,
    pub(super) completion_tokens: i64,
    pub(super) cached_tokens: i64,
    /// Last finish reason seen in a client-format frame.
    pub(super) finish_reason: Option<String>,
    /// Milliseconds from admission to the first upstream chunk.
    pub(super) first_byte_ms: Option<u64>,
    pub(super) disconnected: bool,
    /// The terminal marker (`[DONE]`, `message_stop`, `response.completed`) was
    /// forwarded to the client. A later client close is not an error.
    pub(super) done_forwarded: bool,
    /// Client closed after the terminal marker; keep draining upstream (usage) without sending.
    pub(super) client_gone: bool,
    /// The upstream marked its answer as finished.
    pub(super) upstream_finished: bool,
    pub(super) failure: Option<StreamFailure>,
    pub(super) raw_json_buf: Vec<u8>,
    /// Upstream items already read while the stream was held back.
    replay: Replay,
    pub(super) tool_schema_trace: Option<SseToolArgsTraceAccumulator>,
    /// Puts the original values back into the frames the client receives. It lives and dies
    /// with the stream, so the map is dropped when the relay ends or the client leaves.
    pub(super) restorer: StreamRestorer,
}

impl StreamRelayState {
    /// The response is complete; whatever goes wrong afterwards does not fail it.
    pub(super) fn answered(&self) -> bool {
        self.upstream_finished || self.done_forwarded
    }

    pub(super) fn for_context(ctx: &StreamResponseContext, replay: Replay) -> Self {
        Self {
            parser: SseLineParser::with_max_event_bytes(ctx.max_event_bytes),
            translator_state: StreamTranslatorState::for_request(&ctx.request_id),
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_tokens: 0,
            finish_reason: None,
            first_byte_ms: replay.first_byte_ms(ctx.started),
            disconnected: false,
            done_forwarded: false,
            client_gone: false,
            upstream_finished: false,
            failure: None,
            raw_json_buf: Vec::new(),
            replay,
            tool_schema_trace: ctx
                .upstream_is_sse
                .then(|| {
                    SseToolArgsTraceAccumulator::new_if_enabled(
                        ctx.upstream_format,
                        ctx.client_format,
                    )
                })
                .flatten(),
            restorer: StreamRestorer::new(Arc::clone(&ctx.redaction_map), ctx.client_format),
        }
    }
}

/// Returns true when the upstream stream ended by itself.
pub(super) async fn relay_upstream_chunks(
    upstream_stream: &mut OutboundByteStream,
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) -> bool {
    while relay.failure.is_none() || ctx.client_format == ctx.upstream_format {
        let next = match relay.replay.pop_front() {
            Some(item) => Some(item),
            None => tokio::select! {
                _ = tx.closed(), if !relay.done_forwarded => {
                    relay.disconnected = true;
                    break;
                }
                chunk = upstream_stream.rx.recv() => chunk,
            },
        };
        let Some(item) = next else {
            return true;
        };
        let chunk = match item {
            Ok(c) => c,
            Err(error) => {
                let failure = match error {
                    OutboundError::Timeout => StreamFailure::IdleTimeout,
                    OutboundError::ResponseTooLarge => StreamFailure::ResponseTooLarge,
                    _ => StreamFailure::UpstreamDisconnected,
                };
                fail(tx, ctx, relay, failure).await;
                break;
            }
        };
        relay
            .first_byte_ms
            .get_or_insert_with(|| elapsed_ms(ctx.started));
        if !ctx.upstream_is_sse {
            relay.raw_json_buf.extend_from_slice(&chunk);
            if relay.raw_json_buf.len() > 2 * 1024 * 1024 {
                fail(tx, ctx, relay, StreamFailure::ResponseTooLarge).await;
                break;
            }
            continue;
        }
        let frames = match relay.parser.feed(&chunk) {
            Ok(frames) => frames,
            Err(error) => {
                fail(tx, ctx, relay, parser_failure(&error)).await;
                break;
            }
        };
        if !emit_translated_sse_frames(tx, frames, ctx, relay).await {
            relay.disconnected = true;
            break;
        }
    }
    false
}

pub(super) async fn finalize_stream_tail(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) {
    if !ctx.upstream_is_sse {
        return relay_json_body(tx, ctx, relay).await;
    }
    match relay.parser.finish() {
        Ok(mut tail_frames) => {
            tail_frames.extend(relay.translator_state.missing_done_frame());
            if !tail_frames.is_empty()
                && !emit_translated_sse_frames(tx, tail_frames, ctx, relay).await
            {
                relay.disconnected = true;
                return;
            }
        }
        Err(error) => fail(tx, ctx, relay, parser_failure(&error)).await,
    }
    // The upstream ended, with or without `[DONE]`: release any held tail.
    flush_restorer(tx, ctx, relay).await;
}
