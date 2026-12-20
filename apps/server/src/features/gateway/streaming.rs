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
        console_log::{LogEntry, console_log, format_duration_ms},
        http::{
            ActiveRequestGuard, UsageLiveTracker,
            monitoring::{MonitoringGuard, RequestOutcome},
            next_detail_id,
        },
    },
    stream::{SseFrame, SseLineParser},
};

use super::{
    admission::{self, Ownership},
    executor_io::{build_usage_meta, elapsed_ms},
    monitoring::{has_content, is_upstream_failure, output_tokens},
    translate::{
        FormatLabel, SseToolArgsTraceAccumulator, StreamTranslatorState, extract_sse_usage_tokens,
        extract_usage_tokens_with_cached, render_json_as_sse_frames, translate_response,
        translate_sse_event,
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
    pub(crate) request_id: String,
    pub(crate) started: Instant,
}

struct StreamRelayState {
    parser: SseLineParser,
    translator_state: StreamTranslatorState,
    prompt_tokens: i64,
    completion_tokens: i64,
    cached_tokens: i64,
    first_content_at: Option<Instant>,
    disconnected: bool,
    /// The `[DONE]` frame was forwarded to the client. A later client close is not an error.
    done_forwarded: bool,
    /// Client closed after `[DONE]`; keep draining upstream (usage) without sending.
    client_gone: bool,
    stream_error_status: Option<i64>,
    monitoring_application_failed: bool,
    raw_json_buf: Vec<u8>,
    tool_schema_trace: Option<SseToolArgsTraceAccumulator>,
}

impl Default for StreamRelayState {
    fn default() -> Self {
        Self {
            parser: SseLineParser::new(),
            translator_state: StreamTranslatorState::default(),
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_tokens: 0,
            first_content_at: None,
            disconnected: false,
            done_forwarded: false,
            client_gone: false,
            stream_error_status: None,
            monitoring_application_failed: false,
            raw_json_buf: Vec::new(),
            tool_schema_trace: None,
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
        let mut relay = StreamRelayState {
            tool_schema_trace: ctx
                .upstream_is_sse
                .then(|| {
                    SseToolArgsTraceAccumulator::new_if_enabled(
                        ctx.upstream_format,
                        ctx.client_format,
                    )
                })
                .flatten(),
            ..StreamRelayState::default()
        };
        relay_upstream_chunks(&mut upstream_stream, &tx, &ctx, &mut relay).await;
        if !relay.disconnected && relay.stream_error_status.is_none() {
            finalize_stream_tail(&tx, &ctx, &mut relay).await;
        }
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
            if !relay.disconnected {
                let _ = send_frame(&tx, &ctx, &mut relay, Bytes::from_static(
                    b"event: error\ndata: {\"error\":\"usage accounting persistence failed\",\"code\":\"usage_persistence_failed\"}\n\n",
                ), false).await;
            }
        }
        let stream_ok =
            usage_result.is_ok() && !relay.disconnected && relay.stream_error_status.is_none();
        let duration_ms = elapsed_ms(ctx.started);
        let entry = if stream_ok {
            LogEntry::info(
                "gateway",
                format!("200 · {}", format_duration_ms(duration_ms)),
            )
            .status(200)
        } else if relay.disconnected && relay.stream_error_status.is_none() && usage_result.is_ok()
        {
            LogEntry::warn("gateway", "client disconnected before completion").status(499)
        } else {
            let reason = if relay.disconnected {
                "client disconnected"
            } else {
                "stream failed"
            };
            let entry = LogEntry::error("gateway", reason);
            match relay
                .stream_error_status
                .and_then(|s| u16::try_from(s).ok())
            {
                Some(status) => entry
                    .status(status)
                    .detail(format!("upstream stream error with HTTP {status}")),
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
            monitoring.complete(if relay.monitoring_application_failed {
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
        let reported = output_tokens(ctx.upstream_format, &up_json);
        relay.prompt_tokens = p;
        relay.completion_tokens = c;
        relay.cached_tokens = cached;
        for frame in render_json_as_sse_frames(ctx.client_format, &client_json) {
            let content = ctx.monitoring.is_some()
                && serde_json::from_str::<Value>(&frame.data)
                    .ok()
                    .is_some_and(|value| {
                        has_content(ctx.client_format, frame.event.as_deref(), &value)
                    });
            if !send_frame(tx, ctx, relay, Bytes::from(frame.to_sse_bytes()), content).await {
                relay.disconnected = true;
                break;
            }
        }
        // Relaying synthesized frames does not measure the upstream's generation time.
        if let (Some(monitoring), Some(tokens)) = (&ctx.monitoring, reported) {
            monitoring.stream_usage(tokens, None);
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
        let upstream_done = frame.is_done();
        let upstream_json = (!upstream_done)
            .then(|| serde_json::from_str::<Value>(&frame.data).ok())
            .flatten();
        if ctx.monitoring.is_some() {
            // Keep application failures separate from transport and usage status.
            relay.monitoring_application_failed |= is_upstream_failure(
                ctx.upstream_format,
                frame.event.as_deref(),
                upstream_json.as_ref(),
            );
        }
        if let Some(up_val) = upstream_json.as_ref() {
            observe_usage(ctx, relay, output_tokens(ctx.upstream_format, up_val));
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
            if relay.client_gone {
                continue;
            }
            if !send_frame(
                tx,
                ctx,
                relay,
                Bytes::from(out_frame.to_sse_bytes()),
                content,
            )
            .await
            {
                if !relay.done_forwarded {
                    return false;
                }
                relay.client_gone = true;
            }
        }
        if upstream_done && !relay.client_gone {
            relay.done_forwarded = true;
        }
    }
    true
}

fn observe_usage(ctx: &StreamResponseContext, relay: &StreamRelayState, reported: Option<u64>) {
    if let (Some(monitoring), Some(tokens)) = (&ctx.monitoring, reported) {
        monitoring.stream_usage(tokens, relay.first_content_at.map(|first| first.elapsed()));
    }
}

async fn send_frame(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
    bytes: Bytes,
    content: bool,
) -> bool {
    let Ok(permit) = tx.reserve().await else {
        return false;
    };
    if let Some(monitoring) = &ctx.monitoring {
        if content {
            relay.first_content_at.get_or_insert_with(Instant::now);
        }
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
        let (up_tx, up_rx) = mpsc::channel(8);
        let upstream = OutboundByteStream {
            status: StatusCode::OK,
            headers: Default::default(),
            final_url: String::new(),
            rx: up_rx,
            cleanup: None,
            cleanup_owner: None,
        };
        let live_usage = Arc::new(UsageLiveTracker::new());
        let guard = live_usage.begin("prov-1".to_owned(), "m".to_owned(), None, 0);
        let resp = stream_gateway_response(
            upstream,
            None,
            StreamResponseContext {
                db: Arc::clone(&h.db),
                live_usage,
                active_guard: Some(guard),
                monitoring,
                client_format: format,
                upstream_format: format,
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
                upstream_is_sse: true,
                request_id: h.request_id.clone(),
                started: Instant::now(),
            },
        );
        (up_tx, resp.into_body().into_data_stream())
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
                "data: {\"error\":null}",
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
            assert_eq!(returned, format!("{payload}\n\n").into_bytes());
            assert_eq!(usage_status(&h).await, (200, 0));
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
}
