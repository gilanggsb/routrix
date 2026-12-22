//! SSE upstream-to-client streaming relay and asynchronous usage logging.

use std::{collections::VecDeque, sync::Arc, time::Instant};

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
        console_log::{LogEntry, console_log, format_duration_ms},
        http::{
            ActiveRequestGuard, UsageLiveTracker,
            monitoring::{MonitoringGuard, RequestOutcome},
            next_detail_id,
        },
    },
    stream::{SseFrame, SseLineParser, StreamError},
};

use super::{
    admission::{self, Ownership},
    executor_io::{build_usage_meta, elapsed_ms},
    monitoring::{has_content, is_upstream_failure, output_tokens},
    stream_peek::Replay,
    translate::{
        FormatLabel, SseToolArgsTraceAccumulator, StreamFailure, StreamTranslatorState, done_frame,
        error_frame, extract_sse_usage_tokens, extract_usage_tokens_with_cached,
        render_json_as_sse_frames, translate_response, translate_sse_event,
    },
};

pub(crate) struct StreamResponseContext {
    pub(crate) db: Arc<Database>,
    pub(crate) live_usage: Arc<UsageLiveTracker>,
    pub(crate) active_guard: Option<ActiveRequestGuard>,
    pub(super) monitoring: Option<MonitoringGuard>,
    pub(crate) client_format: FormatLabel,
    pub(crate) upstream_format: FormatLabel,
    pub(crate) provider: String,
    pub(crate) provider_name: String,
    pub(crate) upstream_model: String,
    pub(crate) connection_id: String,
    pub(crate) requested_model: String,
    pub(crate) api_key_id: Option<String>,
    pub(crate) api_key_name: Option<String>,
    pub(crate) endpoint: &'static str,
    pub(crate) now_secs: u64,
    pub(crate) timestamp: String,
    pub(crate) date_key: String,
    pub(crate) req_headers_json: Value,
    pub(crate) resp_headers_json: Value,
    pub(crate) upstream_is_sse: bool,
    pub(crate) max_event_bytes: usize,
    pub(crate) request_id: String,
    pub(crate) started: Instant,
}

#[derive(Default)]
struct StreamRelayState {
    parser: SseLineParser,
    translator_state: StreamTranslatorState,
    prompt_tokens: i64,
    completion_tokens: i64,
    cached_tokens: i64,
    disconnected: bool,
    /// The terminal marker (`[DONE]`, `message_stop`, `response.completed`) was
    /// forwarded to the client. A later client close is not an error.
    done_forwarded: bool,
    /// Client closed after the terminal marker; keep draining upstream (usage) without sending.
    client_gone: bool,
    /// The upstream marked its answer as finished.
    upstream_finished: bool,
    failure: Option<StreamFailure>,
    raw_json_buf: Vec<u8>,
    /// Upstream items already read while the stream was held back.
    replay: VecDeque<Result<Bytes, OutboundError>>,
    tool_schema_trace: Option<SseToolArgsTraceAccumulator>,
}

impl StreamRelayState {
    /// The response is complete; whatever goes wrong afterwards does not fail it.
    fn answered(&self) -> bool {
        self.upstream_finished || self.done_forwarded
    }
}

pub(super) fn stream_gateway_response(
    mut upstream_stream: OutboundByteStream,
    owner: Option<Ownership>,
    mut ctx: StreamResponseContext,
    replay: Replay,
) -> Response {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::convert::Infallible>>(32);
    let relay_owner = owner.clone();
    tokio::spawn(async move {
        let guard = ctx.active_guard.take();
        let mut relay = StreamRelayState {
            parser: SseLineParser::with_max_event_bytes(ctx.max_event_bytes),
            tool_schema_trace: ctx
                .upstream_is_sse
                .then(|| {
                    SseToolArgsTraceAccumulator::new_if_enabled(
                        ctx.upstream_format,
                        ctx.client_format,
                    )
                })
                .flatten(),
            replay,
            ..StreamRelayState::default()
        };
        let reached_eof = relay_upstream_chunks(&mut upstream_stream, &tx, &ctx, &mut relay).await;
        // After a broken read, the parser holds a partial event that must not be forwarded.
        if reached_eof && !relay.disconnected && relay.failure.is_none() {
            finalize_stream_tail(&tx, &ctx, &mut relay).await;
        }
        close_client_stream(&tx, &ctx, &mut relay).await;
        if let Some(acc) = relay.tool_schema_trace.take() {
            acc.finish_and_emit();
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
                .api_key_name_opt(ctx.api_key_name.as_deref())
                .provider(ctx.provider.clone())
                .provider_name(ctx.provider_name.clone())
                .model(ctx.upstream_model.clone())
                .requested_model(ctx.requested_model.clone())
                .duration_ms(elapsed_ms(ctx.started)),
            );
            if !relay.disconnected && relay.failure.is_none() {
                let _ = send_frame(&tx, &ctx, Bytes::from_static(
                    b"event: error\ndata: {\"error\":\"usage accounting persistence failed\",\"code\":\"usage_persistence_failed\"}\n\n",
                ), false).await;
            }
        }
        let stream_ok = usage_result.is_ok() && !relay.disconnected && relay.failure.is_none();
        let duration_ms = elapsed_ms(ctx.started);
        let entry = if stream_ok {
            LogEntry::info(
                "gateway",
                format!("200 · {}", format_duration_ms(duration_ms)),
            )
            .status(200)
        } else if relay.disconnected && relay.failure.is_none() && usage_result.is_ok() {
            LogEntry::warn("gateway", "client disconnected before completion").status(499)
        } else {
            let reason = if relay.disconnected {
                "client disconnected"
            } else {
                "stream failed"
            };
            let entry = LogEntry::error("gateway", reason);
            match relay.failure.and_then(|failure| {
                u16::try_from(failure.status())
                    .ok()
                    .map(|status| (status, failure.code()))
            }) {
                Some((status, code)) => entry
                    .status(status)
                    .detail(format!("upstream stream error with HTTP {status} ({code})")),
                None => entry,
            }
        };
        console_log().push(
            entry
                .request_id(ctx.request_id.clone())
                .api_key_name_opt(ctx.api_key_name.as_deref())
                .provider(ctx.provider.clone())
                .provider_name(ctx.provider_name.clone())
                .model(ctx.upstream_model.clone())
                .requested_model(ctx.requested_model.clone())
                .duration_ms(duration_ms),
        );
        if let Some(monitoring) = ctx.monitoring.take() {
            if let Some(failure) = relay.failure
                && let Ok(status) = u16::try_from(failure.status())
            {
                monitoring.failure(status, Some(failure.code()));
            }
            monitoring.complete(if relay.failure.is_some() {
                RequestOutcome::Error
            } else if relay.disconnected {
                RequestOutcome::Cancelled
            } else if stream_ok {
                RequestOutcome::Completed
            } else {
                RequestOutcome::Error
            });
        }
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

fn parser_failure(error: &StreamError) -> StreamFailure {
    match error {
        StreamError::EventTooLarge => StreamFailure::ResponseTooLarge,
        _ => StreamFailure::InvalidStream,
    }
}

/// Records why the stream failed and tells the client once. A response that is
/// already complete, or already failed, is left alone.
async fn fail(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
    failure: StreamFailure,
) {
    if relay.answered() || relay.failure.is_some() {
        return;
    }
    relay.failure = Some(failure);
    let frame = error_frame(ctx.client_format, failure, &relay.translator_state);
    if !send_frame(tx, ctx, Bytes::from(frame.to_sse_bytes()), false).await {
        relay.disconnected = true;
    }
}

/// Fails a stream that ended unfinished, then adds the terminal marker the
/// client still needs.
async fn close_client_stream(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) {
    if relay.disconnected {
        return;
    }
    fail(tx, ctx, relay, StreamFailure::UpstreamDisconnected).await;
    if relay.disconnected || relay.done_forwarded || relay.client_gone {
        return;
    }
    let delivered = if relay.failure.is_some() {
        // Claude and Responses clients end with the error frame itself.
        ctx.client_format != FormatLabel::OpenAi
            || send_frame(tx, ctx, Bytes::from(done_frame().to_sse_bytes()), false).await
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

async fn finalize_stream_tail(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) {
    if ctx.upstream_is_sse {
        match relay.parser.finish() {
            Ok(mut tail_frames) => {
                tail_frames.extend(relay.translator_state.missing_done_frame());
                if !tail_frames.is_empty()
                    && !emit_translated_sse_frames(tx, tail_frames, ctx, relay).await
                {
                    relay.disconnected = true;
                }
            }
            Err(error) => fail(tx, ctx, relay, parser_failure(&error)).await,
        }
        return;
    }

    match read_json_body(ctx.upstream_format, ctx.client_format, &relay.raw_json_buf) {
        Ok((up_json, client_json)) => {
            let (p, c, cached) = extract_usage_tokens_with_cached(ctx.client_format, &client_json);
            let reported = output_tokens(ctx.upstream_format, &up_json);
            relay.prompt_tokens = p;
            relay.completion_tokens = c;
            relay.cached_tokens = cached;
            for frame in render_json_as_sse_frames(ctx.client_format, &client_json) {
                let terminal = is_client_terminal(ctx.client_format, &frame);
                let content = ctx.monitoring.is_some()
                    && serde_json::from_str::<Value>(&frame.data)
                        .ok()
                        .is_some_and(|value| {
                            has_content(ctx.client_format, frame.event.as_deref(), &value)
                        });
                if !send_frame(tx, ctx, Bytes::from(frame.to_sse_bytes()), content).await {
                    relay.disconnected = true;
                    break;
                }
                relay.done_forwarded |= terminal;
            }
            // Relaying synthesized frames does not measure the upstream's generation time.
            if let (Some(monitoring), Some(tokens)) = (&ctx.monitoring, reported) {
                monitoring.stream_usage(tokens, None);
            }
            relay.upstream_finished = true;
        }
        Err(failure) => fail(tx, ctx, relay, failure).await,
    }
}

/// Reads the whole JSON body an upstream sent for a stream request: its own
/// JSON and the client's, or why it is no answer.
pub(super) fn read_json_body(
    upstream_format: FormatLabel,
    client_format: FormatLabel,
    body: &[u8],
) -> Result<(Value, Value), StreamFailure> {
    let up_json =
        serde_json::from_slice::<Value>(body).map_err(|_| StreamFailure::InvalidStream)?;
    if is_upstream_failure(upstream_format, None, Some(&up_json)) {
        return Err(StreamFailure::UpstreamError);
    }
    let client_json = translate_response(upstream_format, client_format, &up_json)
        .map_err(|_| StreamFailure::InvalidStream)?;
    Ok((up_json, client_json))
}

async fn record_stream_usage(
    ctx: &StreamResponseContext,
    relay: &StreamRelayState,
) -> Result<(), DbError> {
    let final_status = match relay.failure {
        Some(failure) => failure.status(),
        None if relay.disconnected => 499,
        None => 200,
    };
    let cost = ctx
        .db
        .calculate_usage_cost(
            &ctx.provider,
            &ctx.upstream_model,
            relay.prompt_tokens,
            relay.completion_tokens,
            relay.cached_tokens,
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
        let upstream_json = (!frame.is_done())
            .then(|| serde_json::from_str::<Value>(&frame.data).ok())
            .flatten();
        if let Some(up_val) = upstream_json.as_ref() {
            observe_usage(ctx, output_tokens(ctx.upstream_format, up_val));
            let (p, c, cached) = extract_sse_usage_tokens(ctx.upstream_format, up_val);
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
        if !relay.answered()
            && relay.failure.is_none()
            && is_upstream_failure(
                ctx.upstream_format,
                frame.event.as_deref(),
                upstream_json.as_ref(),
            )
        {
            // Translation would drop the error, so replace it. Same-format
            // clients get the upstream frame unchanged below.
            if ctx.client_format != ctx.upstream_format {
                fail(tx, ctx, relay, StreamFailure::UpstreamError).await;
                return !relay.disconnected;
            }
            relay.failure = Some(StreamFailure::UpstreamError);
        }
        // Kept for a failure frame on a same-format Responses stream.
        if ctx.upstream_format == FormatLabel::OpenAiResponses
            && let Some(id) = upstream_json
                .as_ref()
                .and_then(|value| value.pointer("/response/id"))
                .and_then(Value::as_str)
        {
            relay.translator_state.response_id = Some(id.to_owned());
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
            if let Some(acc) = relay.tool_schema_trace.as_mut() {
                acc.observe_after(&out_frame);
            }
            let mut content = false;
            if !out_frame.is_done()
                && let Ok(val) = serde_json::from_str::<Value>(&out_frame.data)
            {
                content = ctx.monitoring.is_some()
                    && has_content(ctx.client_format, out_frame.event.as_deref(), &val);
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
            let terminal = is_client_terminal(ctx.client_format, &out_frame);
            // OpenAI clients get exactly one `[DONE]`.
            if relay.client_gone || (out_frame.is_done() && relay.done_forwarded) {
                continue;
            }
            if !send_frame(tx, ctx, Bytes::from(out_frame.to_sse_bytes()), content).await {
                if !relay.done_forwarded {
                    return false;
                }
                relay.client_gone = true;
            } else {
                relay.done_forwarded |= terminal;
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

fn event_kind<'a>(frame: &'a SseFrame, value: &'a Value) -> Option<&'a str> {
    frame
        .event
        .as_deref()
        .or_else(|| value.get("type").and_then(Value::as_str))
}

/// Whether `frame` ends a stream for a client of `format`.
fn is_client_terminal(format: FormatLabel, frame: &SseFrame) -> bool {
    if frame.is_done() {
        return true;
    }
    if format == FormatLabel::OpenAi {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(&frame.data) else {
        return false;
    };
    match format {
        FormatLabel::Claude => event_kind(frame, &value) == Some("message_stop"),
        _ => matches!(
            event_kind(frame, &value),
            Some("response.completed" | "response.incomplete")
        ),
    }
}

/// Whether the upstream marked its answer as finished. OpenAI upstreams may
/// send `finish_reason` without `[DONE]`.
pub(super) fn is_upstream_terminal(format: FormatLabel, frame: &SseFrame) -> bool {
    if format != FormatLabel::OpenAi {
        return is_client_terminal(format, frame);
    }
    frame.is_done()
        || serde_json::from_str::<Value>(&frame.data)
            .ok()
            .as_ref()
            .and_then(|value| value.get("choices")?.as_array())
            .is_some_and(|choices| {
                choices
                    .iter()
                    .any(|choice| choice.get("finish_reason").is_some_and(Value::is_string))
            })
}

fn observe_usage(ctx: &StreamResponseContext, reported: Option<u64>) {
    if let (Some(monitoring), Some(tokens)) = (&ctx.monitoring, reported) {
        monitoring.stream_usage(tokens, Some(monitoring.since_attempt()));
    }
}

async fn send_frame(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
    ctx: &StreamResponseContext,
    bytes: Bytes,
    content: bool,
) -> bool {
    let Ok(permit) = tx.reserve().await else {
        return false;
    };
    if let Some(monitoring) = &ctx.monitoring {
        monitoring.stream_progress(bytes.len(), content);
    }
    permit.send(Ok(bytes));
    true
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        time::Duration,
    };

    use tokio::sync::mpsc;
    use tokio_stream::StreamExt;

    use super::*;
    use crate::shared::console_log::LogLevel;

    struct Harness {
        db: Arc<Database>,
        root: PathBuf,
        request_id: String,
    }

    async fn harness(name: &str) -> Harness {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "routrix-stream-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = std::fs::remove_dir_all(&root);
        let db = Database::open(&root).await.unwrap();
        let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
        db.migrate(&keys).await.unwrap();
        Harness {
            db: Arc::new(db),
            root,
            request_id: format!("req-{name}-{}", std::process::id()),
        }
    }

    fn start_stream(
        h: &Harness,
        format: FormatLabel,
        monitoring: Option<MonitoringGuard>,
    ) -> (
        mpsc::Sender<Result<Bytes, OutboundError>>,
        impl tokio_stream::Stream<Item = Result<Bytes, axum::Error>> + Unpin,
    ) {
        start_stream_with(h, format, format, true, monitoring)
    }

    fn start_stream_with(
        h: &Harness,
        upstream_format: FormatLabel,
        client_format: FormatLabel,
        upstream_is_sse: bool,
        monitoring: Option<MonitoringGuard>,
    ) -> (
        mpsc::Sender<Result<Bytes, OutboundError>>,
        impl tokio_stream::Stream<Item = Result<Bytes, axum::Error>> + Unpin,
    ) {
        let (up_tx, up_rx) = mpsc::channel(8);
        let upstream = OutboundByteStream {
            status: StatusCode::OK,
            headers: Default::default(),
            final_url: String::new(),
            rx: up_rx,
            cleanup: None,
            cleanup_owner: None,
        };
        let ctx = context(
            h,
            upstream_format,
            client_format,
            upstream_is_sse,
            monitoring,
        );
        let resp = stream_gateway_response(upstream, None, ctx, Replay::new());
        (up_tx, resp.into_body().into_data_stream())
    }

    fn context(
        h: &Harness,
        upstream_format: FormatLabel,
        client_format: FormatLabel,
        upstream_is_sse: bool,
        monitoring: Option<MonitoringGuard>,
    ) -> StreamResponseContext {
        let live_usage = Arc::new(UsageLiveTracker::new());
        let guard = live_usage.begin("prov-1".to_owned(), "m".to_owned(), None, 0);
        StreamResponseContext {
            db: Arc::clone(&h.db),
            live_usage,
            active_guard: Some(guard),
            monitoring,
            client_format,
            upstream_format,
            provider: "prov-1".to_owned(),
            provider_name: "Prov".to_owned(),
            upstream_model: "m".to_owned(),
            connection_id: "conn-1".to_owned(),
            requested_model: "m".to_owned(),
            api_key_id: None,
            api_key_name: None,
            endpoint: "/v1/chat/completions",
            now_secs: 1,
            timestamp: "2026-12-10T01:00:00Z".to_owned(),
            date_key: "2026-12-10".to_owned(),
            req_headers_json: json!({}),
            resp_headers_json: json!({}),
            upstream_is_sse,
            max_event_bytes: TEST_MAX_EVENT_BYTES,
            request_id: h.request_id.clone(),
            started: Instant::now(),
        }
    }

    async fn final_log(h: &Harness) -> LogEntry {
        for _ in 0..200 {
            let found = console_log().snapshot().into_iter().find(|e| {
                e.request_id.as_deref() == Some(h.request_id.as_str()) && e.duration_ms.is_some()
            });
            if let Some(entry) = found {
                return entry;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("no final log line");
    }

    async fn usage_status(h: &Harness) -> (i64, i64) {
        let status: i64 = sqlx::query_scalar("SELECT status FROM requestDetails LIMIT 1")
            .fetch_one(&h.db.pool)
            .await
            .unwrap();
        let tokens: i64 = sqlx::query_scalar("SELECT completionTokens FROM usageHistory LIMIT 1")
            .fetch_one(&h.db.pool)
            .await
            .unwrap();
        (status, tokens)
    }

    const CHUNK: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n";
    const USAGE: &str =
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":7}}\n\n";

    #[tokio::test]
    async fn client_close_after_done_is_success() {
        let h = harness("after-done").await;
        let (up_tx, mut body) = start_stream(&h, FormatLabel::OpenAi, None);
        up_tx.send(Ok(Bytes::from(CHUNK))).await.unwrap();
        up_tx.send(Ok(Bytes::from(USAGE))).await.unwrap();
        up_tx
            .send(Ok(Bytes::from("data: [DONE]\n\n")))
            .await
            .unwrap();
        let mut seen = String::new();
        while !seen.contains("[DONE]") {
            let chunk = body.next().await.unwrap().unwrap();
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
        drop(body);
        // Usage that arrives after [DONE] must still be counted.
        up_tx
            .send(Ok(Bytes::from(
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":9}}\n\n",
            )))
            .await
            .unwrap();
        drop(up_tx);
        let entry = final_log(&h).await;
        assert_eq!(entry.level, LogLevel::Info);
        assert_eq!(entry.status, Some(200));
        assert_eq!(usage_status(&h).await, (200, 9));
        let _ = std::fs::remove_dir_all(&h.root);
    }

    #[tokio::test]
    async fn client_close_before_done_is_warn_with_499() {
        let h = harness("before-done").await;
        let (up_tx, mut body) = start_stream(&h, FormatLabel::OpenAi, None);
        up_tx.send(Ok(Bytes::from(CHUNK))).await.unwrap();
        up_tx.send(Ok(Bytes::from(USAGE))).await.unwrap();
        let _ = body.next().await.unwrap().unwrap();
        drop(body);
        let entry = final_log(&h).await;
        assert_eq!(entry.level, LogLevel::Warn);
        assert_eq!(entry.status, Some(499));
        assert_eq!(usage_status(&h).await.0, 499);
        drop(up_tx);
        let _ = std::fs::remove_dir_all(&h.root);
    }

    const TEST_MAX_EVENT_BYTES: usize = 4096;
    const ALL: [FormatLabel; 3] = [
        FormatLabel::OpenAi,
        FormatLabel::Claude,
        FormatLabel::OpenAiResponses,
    ];
    const FINISH: &str = "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n";

    type Item = Result<Vec<u8>, OutboundError>;

    fn ok(text: &str) -> Item {
        Ok(text.as_bytes().to_vec())
    }

    /// Relays `items` to the end and returns the client body and the recorded status.
    async fn relay(
        upstream: FormatLabel,
        client: FormatLabel,
        upstream_is_sse: bool,
        items: Vec<Item>,
    ) -> (String, i64) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let h = harness(&format!("relay-{}", NEXT.fetch_add(1, Ordering::Relaxed))).await;
        let (up_tx, mut body) = start_stream_with(&h, upstream, client, upstream_is_sse, None);
        for item in items {
            // The relay stops reading after a failure.
            let _ = up_tx.send(item.map(Bytes::from)).await;
        }
        drop(up_tx);
        let mut seen = Vec::new();
        while let Some(chunk) = body.next().await {
            seen.extend_from_slice(&chunk.unwrap());
        }
        let status = usage_status(&h).await.0;
        h.db.close().await;
        let _ = std::fs::remove_dir_all(&h.root);
        (String::from_utf8(seen).unwrap(), status)
    }

    fn count(body: &str, needle: &str) -> usize {
        body.matches(needle).count()
    }

    /// Exactly one error frame in the client protocol, followed by one `[DONE]`
    /// for OpenAI clients.
    fn assert_one_error(client: FormatLabel, body: &str, code: &str) {
        assert_eq!(count(body, &format!("\"code\":\"{code}\"")), 1, "{body}");
        match client {
            FormatLabel::OpenAi => {
                assert_eq!(count(body, "\"error\":{"), 1, "{body}");
                assert_eq!(count(body, "data: [DONE]"), 1, "{body}");
                assert!(body.ends_with("data: [DONE]\n\n"), "{body}");
            }
            FormatLabel::Claude => {
                assert_eq!(count(body, "event: error\n"), 1, "{body}");
                assert_eq!(count(body, "[DONE]"), 0, "{body}");
                assert_eq!(count(body, "message_stop"), 0, "{body}");
            }
            FormatLabel::OpenAiResponses => {
                assert_eq!(count(body, "event: response.failed\n"), 1, "{body}");
                assert_eq!(count(body, "\"status\":\"failed\""), 1, "{body}");
                assert_eq!(count(body, "[DONE]"), 0, "{body}");
                assert_eq!(count(body, "response.completed"), 0, "{body}");
            }
        }
    }

    #[tokio::test]
    async fn broken_upstreams_send_one_error_in_every_protocol() {
        let huge = format!("data: {}", "a".repeat(TEST_MAX_EVENT_BYTES + 1));
        let cases: [(Option<Item>, &str, i64); 6] = [
            (Some(Err(OutboundError::Timeout)), "idle_timeout", 504),
            (
                Some(Err(OutboundError::HttpFailed)),
                "upstream_disconnected",
                502,
            ),
            (
                Some(Err(OutboundError::ResponseTooLarge)),
                "response_too_large",
                502,
            ),
            (Some(ok(&huge)), "response_too_large", 502),
            (Some(Ok(vec![0xff, b'\n'])), "invalid_stream", 502),
            (None, "upstream_disconnected", 502),
        ];
        for (failure, code, status) in cases {
            for client in ALL {
                for upstream in [FormatLabel::OpenAi, client] {
                    let mut items = vec![ok(CHUNK)];
                    items.extend(failure.clone());
                    let (body, recorded) = relay(upstream, client, true, items).await;
                    assert_one_error(client, &body, code);
                    assert_eq!(recorded, status, "{code}: {body}");
                }
            }
        }
    }

    #[tokio::test]
    async fn broken_json_upstreams_send_one_error() {
        let large = vec![b' '; 2 * 1024 * 1024 + 1];
        for (item, code) in [
            (ok("not json"), "invalid_stream"),
            (
                ok("{\"error\":{\"message\":\"private-detail\"}}"),
                "upstream_error",
            ),
            (Ok(large), "response_too_large"),
        ] {
            for client in ALL {
                let (body, status) =
                    relay(FormatLabel::OpenAi, client, false, vec![item.clone()]).await;
                assert_one_error(client, &body, code);
                assert_eq!(status, 502);
            }
        }
    }

    fn error_frame_of(format: FormatLabel) -> &'static str {
        match format {
            FormatLabel::OpenAi => "data: {\"error\":{\"message\":\"private-detail\"}}\n\n",
            FormatLabel::Claude => {
                "event: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"private-detail\"}}\n\n"
            }
            FormatLabel::OpenAiResponses => {
                "event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"private-detail\"}}}\n\n"
            }
        }
    }

    #[tokio::test]
    async fn upstream_error_frames_are_translated_without_upstream_text() {
        for upstream in ALL {
            for client in ALL.into_iter().filter(|client| *client != upstream) {
                let items = vec![
                    ok(error_frame_of(upstream)),
                    ok(CHUNK),
                    Err(OutboundError::HttpFailed),
                ];
                let (body, status) = relay(upstream, client, true, items).await;
                assert_one_error(client, &body, "upstream_error");
                assert!(!body.contains("private-detail"), "{body}");
                assert_eq!(status, 502);
            }
        }
    }

    #[tokio::test]
    async fn usage_on_a_translated_error_frame_is_recorded() {
        let h = harness("error-usage").await;
        let (up_tx, mut body) = start_stream_with(
            &h,
            FormatLabel::OpenAiResponses,
            FormatLabel::OpenAi,
            true,
            None,
        );
        up_tx
            .send(Ok(Bytes::from(
                "event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"x\"},\"usage\":{\"input_tokens\":3,\"output_tokens\":7}}}\n\n",
            )))
            .await
            .unwrap();
        drop(up_tx);
        while body.next().await.is_some() {}
        assert_eq!(usage_status(&h).await, (502, 7));
        let _ = std::fs::remove_dir_all(&h.root);
    }

    #[tokio::test]
    async fn forwarded_upstream_error_is_not_doubled() {
        for format in ALL {
            let frame = error_frame_of(format);
            let items = vec![ok(frame), Err(OutboundError::HttpFailed)];
            let (body, status) = relay(format, format, true, items).await;
            let done = if format == FormatLabel::OpenAi {
                "data: [DONE]\n\n"
            } else {
                ""
            };
            assert_eq!(body, format!("{frame}{done}"));
            assert_eq!(status, 502);
        }
    }

    #[tokio::test]
    async fn responses_failure_reuses_the_response_id() {
        let created = "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_up\"}}\n\n";
        for (upstream, first) in [
            (FormatLabel::OpenAiResponses, created),
            (
                FormatLabel::OpenAi,
                "data: {\"id\":\"resp_up\",\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            ),
        ] {
            let (body, _) = relay(
                upstream,
                FormatLabel::OpenAiResponses,
                true,
                vec![ok(first)],
            )
            .await;
            let failed = body
                .split("event: response.failed\ndata: ")
                .nth(1)
                .unwrap_or_else(|| panic!("no failure: {body}"));
            let failed: Value = serde_json::from_str(failed.trim()).unwrap();
            assert_eq!(failed["type"], "response.failed");
            assert_eq!(failed["response"]["id"], "resp_up");
            assert_eq!(failed["response"]["status"], "failed");
            assert_eq!(failed["response"]["error"]["code"], "upstream_disconnected");
            assert!(failed["response"]["error"]["message"].is_string());
        }
    }

    #[tokio::test]
    async fn finish_reason_without_done_is_success() {
        for client in ALL {
            for end in [None, Some(Err(OutboundError::Timeout))] {
                let mut items = vec![ok(CHUNK), ok(FINISH), ok(USAGE)];
                items.extend(end);
                let (body, status) = relay(FormatLabel::OpenAi, client, true, items).await;
                assert_eq!(status, 200, "{body}");
                assert!(!body.contains("\"error\""), "{body}");
                let marker = match client {
                    FormatLabel::OpenAi => "data: [DONE]\n\n",
                    FormatLabel::Claude => "event: message_stop\n",
                    FormatLabel::OpenAiResponses => "event: response.completed\n",
                };
                assert_eq!(count(&body, marker), 1, "{body}");
                if client == FormatLabel::OpenAi {
                    // The late usage chunk is forwarded before the added `[DONE]`.
                    assert!(body.ends_with(&format!("{USAGE}{marker}")), "{body}");
                }
            }
        }
    }

    #[tokio::test]
    async fn response_incomplete_is_a_normal_finish() {
        let incomplete = "event: response.incomplete\ndata: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"max_output_tokens\"}}}\n\n";
        for (client, expected) in [
            (FormatLabel::OpenAi, "\"finish_reason\":\"length\""),
            (FormatLabel::Claude, "\"stop_reason\":\"max_tokens\""),
            (FormatLabel::OpenAiResponses, incomplete),
        ] {
            let (body, status) = relay(
                FormatLabel::OpenAiResponses,
                client,
                true,
                vec![ok(incomplete)],
            )
            .await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains(expected), "{body}");
            assert!(!body.contains("\"error\""), "{body}");
            if client == FormatLabel::OpenAi {
                assert_eq!(count(&body, "data: [DONE]"), 1, "{body}");
            }
        }
    }

    #[tokio::test]
    async fn failure_after_the_terminal_marker_is_silent() {
        for (format, terminal) in [
            (FormatLabel::OpenAi, "data: [DONE]\n\n"),
            (
                FormatLabel::Claude,
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
            ),
            (
                FormatLabel::OpenAiResponses,
                "event: response.completed\ndata: {\"type\":\"response.completed\"}\n\n",
            ),
        ] {
            let items = vec![ok(terminal), Err(OutboundError::HttpFailed)];
            let (body, status) = relay(format, format, true, items).await;
            assert_eq!(body, terminal);
            assert_eq!(status, 200);
        }
    }

    #[tokio::test]
    async fn client_close_after_translated_done_is_success() {
        let h = harness("translated-done").await;
        let (up_tx, mut body) =
            start_stream_with(&h, FormatLabel::Claude, FormatLabel::OpenAi, true, None);
        up_tx
            .send(Ok(Bytes::from(
                "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
            )))
            .await
            .unwrap();
        let mut seen = String::new();
        while !seen.contains("[DONE]") {
            let chunk = body.next().await.unwrap().unwrap();
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
        drop(body);
        drop(up_tx);
        assert_eq!(final_log(&h).await.status, Some(200));
        let _ = std::fs::remove_dir_all(&h.root);
    }

    #[tokio::test]
    async fn usage_persistence_frame_is_not_sent_after_an_error_frame() {
        let h = harness("persist-after-error").await;
        let (up_tx, mut body) = start_stream(&h, FormatLabel::OpenAi, None);
        h.db.close().await;
        up_tx.send(Err(OutboundError::HttpFailed)).await.unwrap();
        let mut seen = String::new();
        while let Some(chunk) = body.next().await {
            seen.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
        }
        assert_one_error(FormatLabel::OpenAi, &seen, "upstream_disconnected");
        assert!(!seen.contains("usage_persistence_failed"), "{seen}");
        let _ = std::fs::remove_dir_all(&h.root);
    }

    #[tokio::test]
    async fn gateway_monitoring_hooks_sse_application_failure_at_clean_eof() {
        use crate::shared::http::monitoring::{MonitoringRequest, MonitoringTracker};

        for (name, format, payload, expected_status) in [
            (
                "data-only-error-envelope",
                FormatLabel::OpenAi,
                "data: {\"error\":{\"message\":\"private application failure\"}}",
                "error",
            ),
            (
                "data-only-null-error",
                FormatLabel::OpenAi,
                "data: {\"error\":null}\n\ndata: [DONE]",
                "completed",
            ),
            (
                "named-error",
                FormatLabel::OpenAi,
                "event: error\ndata: private application failure",
                "error",
            ),
            (
                "typed-error",
                FormatLabel::Claude,
                "data: {\"type\":\"error\",\"error\":{\"message\":\"private application failure\"}}",
                "error",
            ),
            (
                "named-failed",
                FormatLabel::OpenAiResponses,
                "event: response.failed\ndata: {\"response\":{\"error\":\"private application failure\"}}",
                "error",
            ),
            (
                "typed-failed",
                FormatLabel::OpenAiResponses,
                "data: {\"type\":\"response.failed\",\"response\":{\"error\":\"private application failure\"}}",
                "error",
            ),
        ] {
            let h = harness(name).await;
            let monitoring = MonitoringTracker::new();
            let guard = monitoring.begin(MonitoringRequest::default());
            let (up_tx, mut body) = start_stream(&h, format, Some(guard));
            up_tx
                .send(Ok(Bytes::from_static(payload.as_bytes())))
                .await
                .unwrap();
            drop(up_tx);
            let mut returned = Vec::new();
            while let Some(frame) = body.next().await {
                returned.extend_from_slice(&frame.unwrap());
            }
            // A failed OpenAI stream still ends with the `[DONE]` the upstream omitted.
            let (done, status) = match expected_status {
                "error" if format == FormatLabel::OpenAi => ("data: [DONE]\n\n", 502),
                "error" => ("", 502),
                _ => ("", 200),
            };
            assert_eq!(returned, format!("{payload}\n\n{done}").into_bytes());
            assert_eq!(usage_status(&h).await, (status, 0));
            let snapshot = serde_json::to_value(monitoring.snapshot()).unwrap();
            assert_eq!(snapshot["activeRequests"], json!([]));
            assert!(!snapshot.to_string().contains("private application failure"));
            let recent = snapshot["recentRequests"].as_array().unwrap();
            assert_eq!(recent.len(), 1, "{name}");
            assert_eq!(recent[0]["status"], expected_status, "{name}");
            assert_eq!(recent[0]["stage"], expected_status, "{name}");
            h.db.close().await;
            std::fs::remove_dir_all(&h.root).unwrap();
        }
    }

    #[tokio::test]
    async fn eof_after_finish_reason_closes_the_claude_stream_once() {
        let items = vec![ok(CHUNK), ok(FINISH), ok(USAGE)];
        let (body, status) = relay(FormatLabel::OpenAi, FormatLabel::Claude, true, items).await;
        for event in ["content_block_stop", "message_delta", "message_stop"] {
            assert_eq!(count(&body, &format!("event: {event}\n")), 1, "{body}");
        }
        assert_eq!(status, 200);
    }

    #[tokio::test]
    async fn eof_without_finish_reason_does_not_complete_the_claude_answer() {
        let (body, status) = relay(
            FormatLabel::OpenAi,
            FormatLabel::Claude,
            true,
            vec![ok(CHUNK)],
        )
        .await;
        assert!(body.contains("event: content_block_delta"), "{body}");
        for event in ["content_block_stop", "message_delta", "message_stop"] {
            assert_eq!(count(&body, &format!("event: {event}\n")), 0, "{body}");
        }
        assert_one_error(FormatLabel::Claude, &body, "upstream_disconnected");
        assert_eq!(status, 502);
    }

    #[tokio::test]
    async fn holding_more_than_the_limit_fails_the_stream_with_502() {
        let (tx, mut rx) = mpsc::channel(32);
        let h = harness("held-limit").await;
        let ctx = context(&h, FormatLabel::OpenAi, FormatLabel::Claude, true, None);
        let mut relay = StreamRelayState::default();
        relay.translator_state.limit_held_bytes(1);
        let frames = SseLineParser::new()
            .feed(
                b"data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            )
            .unwrap();
        assert!(emit_translated_sse_frames(&tx, frames, &ctx, &mut relay).await);
        close_client_stream(&tx, &ctx, &mut relay).await;
        drop(tx);
        let mut body = String::new();
        while let Some(chunk) = rx.recv().await {
            body.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
        }
        assert_one_error(FormatLabel::Claude, &body, "response_too_large");
        assert_eq!(relay.failure.map(StreamFailure::status), Some(502));
        let _ = std::fs::remove_dir_all(&h.root);
    }
}
