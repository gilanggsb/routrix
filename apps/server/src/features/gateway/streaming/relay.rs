//! Relay state and the upstream read loop.

use std::{convert::Infallible, sync::Arc};

use bytes::Bytes;
use serde_json::Value;
use tokio::sync::mpsc::Sender;

use crate::{
    features::privacy::StreamRestorer,
    outbound::{OutboundByteStream, OutboundError},
    stream::SseLineParser,
};

use super::{
    super::{
        executor_io::elapsed_ms,
        response_meta::finish_reason,
        translate::{
            SseToolArgsTraceAccumulator, StreamTranslatorState, extract_usage_tokens_with_cached,
            render_json_as_sse_frames, translate_response,
        },
    },
    StreamResponseContext,
    emit::emit_translated_sse_frames,
    send::{flush_restorer, send_restored},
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
    /// The `[DONE]` frame was forwarded to the client. A later client close is not an error.
    pub(super) done_forwarded: bool,
    /// Client closed after `[DONE]`; keep draining upstream (usage) without sending.
    pub(super) client_gone: bool,
    pub(super) stream_error_status: Option<i64>,
    pub(super) raw_json_buf: Vec<u8>,
    pub(super) tool_schema_trace: Option<SseToolArgsTraceAccumulator>,
    /// Puts the original values back into the frames the client receives. It lives and dies
    /// with the stream, so the map is dropped when the relay ends or the client leaves.
    pub(super) restorer: StreamRestorer,
}

impl StreamRelayState {
    fn new(restorer: StreamRestorer, request_id: &str) -> Self {
        Self {
            parser: SseLineParser::new(),
            translator_state: StreamTranslatorState::for_request(request_id),
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_tokens: 0,
            finish_reason: None,
            first_byte_ms: None,
            disconnected: false,
            done_forwarded: false,
            client_gone: false,
            stream_error_status: None,
            raw_json_buf: Vec::new(),
            tool_schema_trace: None,
            restorer,
        }
    }

    pub(super) fn for_context(ctx: &StreamResponseContext) -> Self {
        Self {
            tool_schema_trace: ctx
                .upstream_is_sse
                .then(|| {
                    SseToolArgsTraceAccumulator::new_if_enabled(
                        ctx.upstream_format,
                        ctx.client_format,
                    )
                })
                .flatten(),
            ..Self::new(
                StreamRestorer::new(Arc::clone(&ctx.redaction_map), ctx.client_format),
                &ctx.request_id,
            )
        }
    }
}

pub(super) async fn relay_upstream_chunks(
    upstream_stream: &mut OutboundByteStream,
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) {
    loop {
        let next = tokio::select! {
            _ = tx.closed(), if !relay.done_forwarded => {
                relay.disconnected = true;
                break;
            }
            chunk = upstream_stream.rx.recv() => chunk,
        };
        let Some(item) = next else {
            break;
        };
        let chunk = match item {
            Ok(c) => c,
            Err(OutboundError::Timeout) => {
                relay.stream_error_status = Some(504);
                break;
            }
            Err(_) => {
                relay.stream_error_status = Some(502);
                break;
            }
        };
        relay
            .first_byte_ms
            .get_or_insert_with(|| elapsed_ms(ctx.started));
        if !ctx.upstream_is_sse {
            relay.raw_json_buf.extend_from_slice(&chunk);
            if relay.raw_json_buf.len() > 2 * 1024 * 1024 {
                relay.stream_error_status = Some(502);
                break;
            }
            continue;
        }
        let Ok(frames) = relay.parser.feed(&chunk) else {
            relay.stream_error_status = Some(502);
            break;
        };
        if !emit_translated_sse_frames(tx, frames, ctx, relay).await {
            relay.disconnected = true;
            break;
        }
    }
}

pub(super) async fn finalize_stream_tail(
    tx: &Sender<Result<Bytes, Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) {
    if ctx.upstream_is_sse {
        match relay.parser.finish() {
            Ok(tail_frames) => {
                if !tail_frames.is_empty()
                    && !emit_translated_sse_frames(tx, tail_frames, ctx, relay).await
                {
                    relay.disconnected = true;
                    return;
                }
            }
            Err(_) => relay.stream_error_status = Some(502),
        }
        // The upstream ended, with or without `[DONE]`: release any held tail.
        flush_restorer(tx, relay).await;
        return;
    }

    if let Ok(up_json) = serde_json::from_slice::<Value>(&relay.raw_json_buf)
        && let Ok(client_json) =
            translate_response(ctx.upstream_format, ctx.client_format, &up_json)
    {
        let (p, c, cached) = extract_usage_tokens_with_cached(ctx.client_format, &client_json);
        relay.prompt_tokens = p;
        relay.completion_tokens = c;
        relay.cached_tokens = cached;
        relay.finish_reason = finish_reason(&client_json);
        for frame in render_json_as_sse_frames(ctx.client_format, &client_json) {
            if !send_restored(tx, relay, frame).await {
                relay.disconnected = true;
                return;
            }
        }
        flush_restorer(tx, relay).await;
    } else {
        relay.stream_error_status = Some(502);
    }
}
