//! SSE upstream-to-client streaming relay and asynchronous usage logging.

use std::{sync::Arc, time::Instant};

use axum::{
    body::Body,
    http::{
        HeaderValue, StatusCode,
        header::{CACHE_CONTROL, CONNECTION, CONTENT_TYPE},
    },
    response::Response,
};
use bytes::Bytes;
use serde_json::{Value, json};
use tokio::sync::mpsc::Sender;
use tokio_stream::wrappers::ReceiverStream;

use crate::{
    db::{Database, DbError, UsageRecordInput},
    outbound::{OutboundByteStream, OutboundError},
    shared::{
        console_log::{LogEntry, console_log},
        http::{ActiveRequestGuard, UsageLiveTracker, next_detail_id},
    },
    stream::{SseFrame, SseLineParser},
};

use super::{
    admission::{self, Ownership},
    executor_io::{build_usage_meta, elapsed_ms},
    translate::{
        FormatLabel, StreamTranslatorState, extract_sse_usage_tokens,
        extract_usage_tokens_with_cached, render_json_as_sse_frames, translate_response,
        translate_sse_event,
    },
};

pub(crate) struct StreamResponseContext {
    pub(crate) db: Arc<Database>,
    pub(crate) live_usage: Arc<UsageLiveTracker>,
    pub(crate) active_guard: Option<ActiveRequestGuard>,
    pub(crate) client_format: FormatLabel,
    pub(crate) upstream_format: FormatLabel,
    pub(crate) provider: String,
    pub(crate) upstream_model: String,
    pub(crate) connection_id: String,
    pub(crate) requested_model: String,
    pub(crate) api_key_id: Option<String>,
    pub(crate) endpoint: &'static str,
    pub(crate) now_secs: u64,
    pub(crate) timestamp: String,
    pub(crate) date_key: String,
    pub(crate) req_headers_json: Value,
    pub(crate) resp_headers_json: Value,
    pub(crate) upstream_is_sse: bool,
    pub(crate) request_id: String,
    pub(crate) started: Instant,
}

struct StreamRelayState {
    parser: SseLineParser,
    translator_state: StreamTranslatorState,
    prompt_tokens: i64,
    completion_tokens: i64,
    cached_tokens: i64,
    disconnected: bool,
    stream_error_status: Option<i64>,
    raw_json_buf: Vec<u8>,
}

impl Default for StreamRelayState {
    fn default() -> Self {
        Self {
            parser: SseLineParser::new(),
            translator_state: StreamTranslatorState::default(),
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_tokens: 0,
            disconnected: false,
            stream_error_status: None,
            raw_json_buf: Vec::new(),
        }
    }
}

pub(super) fn stream_gateway_response(
    mut upstream_stream: OutboundByteStream,
    owner: Option<Ownership>,
    mut ctx: StreamResponseContext,
) -> Response {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::convert::Infallible>>(32);
    let relay_owner = owner.clone();
    tokio::spawn(async move {
        let guard = ctx.active_guard.take();
        let mut relay = StreamRelayState::default();
        relay_upstream_chunks(&mut upstream_stream, &tx, &ctx, &mut relay).await;
        if !relay.disconnected && relay.stream_error_status.is_none() {
            finalize_stream_tail(&tx, &ctx, &mut relay).await;
        }
        upstream_stream.finish_cleanup().await;
        drop(relay_owner);
        let usage_result = record_stream_usage(&ctx, &relay).await;
        if let Err(error) = &usage_result {
            console_log().push_stderr(
                LogEntry::error(
                    "gateway",
                    format!("stream usage accounting persistence failed: {error}"),
                )
                .request_id(ctx.request_id.clone())
                .provider(ctx.provider.clone())
                .model(ctx.upstream_model.clone())
                .duration_ms(elapsed_ms(ctx.started)),
            );
            if !relay.disconnected {
                let _ = tx
                    .send(Ok(Bytes::from_static(
                        b"event: error\ndata: {\"error\":\"usage accounting persistence failed\",\"code\":\"usage_persistence_failed\"}\n\n",
                    )))
                    .await;
            }
        }
        let stream_ok =
            usage_result.is_ok() && !relay.disconnected && relay.stream_error_status.is_none();
        let duration_ms = elapsed_ms(ctx.started);
        let entry = if stream_ok {
            LogEntry::info("gateway", format!("done 200 {duration_ms}ms")).status(200)
        } else {
            let reason = if relay.disconnected {
                "client disconnected"
            } else {
                "stream failed"
            };
            let entry = LogEntry::error("gateway", format!("error {reason} {duration_ms}ms"));
            match relay
                .stream_error_status
                .and_then(|s| u16::try_from(s).ok())
            {
                Some(status) => entry.status(status),
                None => entry,
            }
        };
        console_log().push(
            entry
                .request_id(ctx.request_id.clone())
                .provider(ctx.provider.clone())
                .model(ctx.upstream_model.clone())
                .duration_ms(duration_ms),
        );
        if let Some(guard) = guard {
            if stream_ok {
                guard.finish_success();
            } else {
                guard.finish_error();
            }
        } else {
            ctx.live_usage.notify_update();
        }
    });

    let body = Body::from_stream(ReceiverStream::new(rx));
    let mut resp = Response::new(body);
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("keep-alive"));
    match owner {
        Some(owner) => admission::attach(resp, owner),
        None => resp,
    }
}

async fn relay_upstream_chunks(
    upstream_stream: &mut OutboundByteStream,
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) {
    loop {
        let next = tokio::select! {
            _ = tx.closed() => {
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

async fn finalize_stream_tail(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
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
                }
            }
            Err(_) => relay.stream_error_status = Some(502),
        }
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
        for frame in render_json_as_sse_frames(ctx.client_format, &client_json) {
            if tx
                .send(Ok(Bytes::from(frame.to_sse_bytes())))
                .await
                .is_err()
            {
                relay.disconnected = true;
                break;
            }
        }
    } else {
        relay.stream_error_status = Some(502);
    }
}

async fn record_stream_usage(
    ctx: &StreamResponseContext,
    relay: &StreamRelayState,
) -> Result<(), DbError> {
    let final_status = if relay.disconnected {
        499
    } else {
        relay.stream_error_status.unwrap_or(200)
    };
    let cost = ctx
        .db
        .calculate_usage_cost(
            &ctx.provider,
            &ctx.upstream_model,
            relay.prompt_tokens,
            relay.completion_tokens,
        )
        .await
        .unwrap_or(0.0);
    let detail_id = next_detail_id("stream", ctx.now_secs);
    ctx.db
        .record_usage_and_detail(&UsageRecordInput {
            timestamp: ctx.timestamp.clone(),
            date_key: ctx.date_key.clone(),
            provider: Some(ctx.provider.clone()),
            model: Some(ctx.upstream_model.clone()),
            connection_id: Some(ctx.connection_id.clone()),
            api_key_id: ctx.api_key_id.clone(),
            endpoint: Some(ctx.endpoint.to_owned()),
            prompt_tokens: relay.prompt_tokens,
            completion_tokens: relay.completion_tokens,
            cached_tokens: relay.cached_tokens,
            cost,
            meta: build_usage_meta(&ctx.requested_model, &ctx.upstream_model),
            detail_id,
            status: final_status,
            detail_data: json!({
                "request": {
                    "requestedModel": ctx.requested_model,
                    "resolvedModel": ctx.upstream_model,
                    "headers": ctx.req_headers_json
                },
                "provider": { "response": { "headers": ctx.resp_headers_json, "disconnected": relay.disconnected } }
            }),
        })
        .await
}

async fn emit_translated_sse_frames(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
    frames: Vec<SseFrame>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) -> bool {
    for frame in frames {
        if !frame.is_done()
            && let Ok(up_val) = serde_json::from_str::<Value>(&frame.data)
        {
            let (p, c, cached) = extract_sse_usage_tokens(ctx.upstream_format, &up_val);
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
        for out_frame in translate_sse_event(
            ctx.upstream_format,
            ctx.client_format,
            &frame,
            &mut relay.translator_state,
        ) {
            if !out_frame.is_done()
                && let Ok(val) = serde_json::from_str::<Value>(&out_frame.data)
            {
                let (p, c, cached) = extract_sse_usage_tokens(ctx.client_format, &val);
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
            if tx
                .send(Ok(Bytes::from(out_frame.to_sse_bytes())))
                .await
                .is_err()
            {
                return false;
            }
        }
    }
    true
}
