//! SSE upstream-to-client streaming relay and asynchronous usage logging.

use std::{sync::Arc, time::Instant};

use axum::{
    body::Body,
    http::{
        HeaderName, HeaderValue, StatusCode,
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
    features::privacy::{RedactionMap, StreamRestorer},
    outbound::{OutboundByteStream, OutboundError},
    shared::{
        console_log::{LogEntry, console_log, format_duration_ms},
        http::{ActiveRequestGuard, UsageLiveTracker, next_detail_id},
    },
    stream::{SseFrame, SseLineParser, sse_comment_bytes},
};

use super::{
    admission::{self, Ownership},
    executor_io::{
        PRIVACY_HEADER, build_usage_meta, elapsed_ms, with_privacy, with_restore_detail,
    },
    response_meta::{finish_reason, response_detail},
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
    pub(crate) privacy_detail: Option<Value>,
    /// Value of `X-Routrix-Privacy`, set when the firewall scanned the request.
    pub(crate) privacy_header: Option<String>,
    /// Original values of the placeholders sent upstream. The stream restorer reads it.
    pub(crate) redaction_map: Arc<RedactionMap>,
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
    /// Last finish reason seen in a client-format frame.
    finish_reason: Option<String>,
    /// Milliseconds from admission to the first upstream chunk.
    first_byte_ms: Option<u64>,
    disconnected: bool,
    /// The `[DONE]` frame was forwarded to the client. A later client close is not an error.
    done_forwarded: bool,
    /// Client closed after `[DONE]`; keep draining upstream (usage) without sending.
    client_gone: bool,
    stream_error_status: Option<i64>,
    raw_json_buf: Vec<u8>,
    tool_schema_trace: Option<SseToolArgsTraceAccumulator>,
    /// Puts the original values back into the frames the client receives. It lives and dies
    /// with the stream, so the map is dropped when the relay ends or the client leaves.
    restorer: StreamRestorer,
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
}

pub(super) fn stream_gateway_response(
    mut upstream_stream: OutboundByteStream,
    owner: Option<Ownership>,
    mut ctx: StreamResponseContext,
) -> Response {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::convert::Infallible>>(32);
    let relay_owner = owner.clone();
    let privacy_header = ctx.privacy_header.take();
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
            ..StreamRelayState::new(
                StreamRestorer::new(Arc::clone(&ctx.redaction_map), ctx.client_format),
                &ctx.request_id,
            )
        };
        relay_upstream_chunks(&mut upstream_stream, &tx, &ctx, &mut relay).await;
        if !relay.disconnected && relay.stream_error_status.is_none() {
            finalize_stream_tail(&tx, &ctx, &mut relay).await;
        } else if !relay.disconnected {
            // The upstream broke: the text already received still goes out in full.
            flush_restorer(&tx, &mut relay).await;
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
    if let Some(value) = privacy_header.and_then(|text| HeaderValue::from_str(&text).ok()) {
        resp.headers_mut()
            .insert(HeaderName::from_static(PRIVACY_HEADER), value);
    }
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

/// The `privacy` detail of the stream, with the restore counts. The response headers went
/// out before the first frame, so these counts exist only here.
fn stream_privacy_detail(ctx: &StreamResponseContext, relay: &StreamRelayState) -> Option<Value> {
    let mut privacy = with_restore_detail(
        ctx.privacy_detail.clone(),
        relay.restorer.stats(),
        &ctx.redaction_map,
    );
    let unparsed = relay.restorer.unparsed_frames();
    if let Some(restore) = privacy
        .as_mut()
        .and_then(|p| p.get_mut("restore"))
        .and_then(Value::as_object_mut)
    {
        restore.insert("unparsedFrames".to_owned(), json!(unparsed));
    }
    privacy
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
            detail_data: with_privacy(
                json!({
                    "request": {
                        "requestedModel": ctx.requested_model,
                        "resolvedModel": ctx.upstream_model,
                        "headers": ctx.req_headers_json
                    },
                    "provider": { "response": { "headers": ctx.resp_headers_json, "disconnected": relay.disconnected } },
                    "response": response_detail(
                        u16::try_from(final_status).unwrap_or(500),
                        true,
                        relay.finish_reason.as_deref(),
                        (relay.prompt_tokens, relay.completion_tokens, relay.cached_tokens),
                        ctx.started,
                        relay.first_byte_ms,
                    )
                }),
                stream_privacy_detail(ctx, relay),
            ),
        })
        .await
}

/// Sends one client-format frame through the restorer. The restorer may hold text back or
/// add flushed tails, so zero or more frames go out. Returns false when the client left
/// before `[DONE]`.
async fn send_restored(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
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
async fn flush_restorer(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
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
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
    relay: &mut StreamRelayState,
    frame: &SseFrame,
) -> bool {
    send_bytes(tx, relay, frame.to_sse_bytes()).await
}

async fn send_bytes(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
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

async fn emit_translated_sse_frames(
    tx: &Sender<Result<Bytes, std::convert::Infallible>>,
    frames: Vec<SseFrame>,
    ctx: &StreamResponseContext,
    relay: &mut StreamRelayState,
) -> bool {
    for frame in frames {
        let upstream_done = frame.is_done();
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
            if !out_frame.is_done()
                && let Ok(val) = serde_json::from_str::<Value>(&out_frame.data)
            {
                if let Some(reason) = finish_reason(&val) {
                    relay.finish_reason = Some(reason);
                }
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
    ) -> (
        mpsc::Sender<Result<Bytes, OutboundError>>,
        impl tokio_stream::Stream<Item = Result<Bytes, axum::Error>> + Unpin,
    ) {
        start_stream_with_map(h, Arc::default())
    }

    /// A map holding `<RTX_EMAIL_1>` for the value `ann@corp.co.id`.
    fn email_map() -> Arc<RedactionMap> {
        use crate::{
            features::privacy::{
                Category, FieldPath, Finding,
                policy::{Mode, PrivacyPolicy},
                redact::redact_request,
            },
            translate::{NormalizedChatRequest, NormalizedMessage},
        };
        let value = "ann@corp.co.id";
        let mut req = NormalizedChatRequest {
            model: "m".into(),
            system: None,
            messages: vec![NormalizedMessage {
                role: "user".into(),
                content: value.into(),
                reasoning_content: None,
                tool_calls: Vec::new(),
                tool_call_id: None,
            }],
            tools: Vec::new(),
            stream: true,
            temperature: None,
            max_tokens: None,
        };
        let findings = [Finding {
            category: Category::Email,
            rule_id: "test".into(),
            field: FieldPath::new().key("messages").index(0).key("content"),
            range: 0..value.len(),
        }];
        let mut policy = PrivacyPolicy::default();
        policy.mode = Mode::Redact;
        policy.categories.clear();
        let map = redact_request(&mut req, &findings, &policy);
        assert_eq!(map.redacted_count(), 1, "test map must hold one value");
        Arc::new(map)
    }

    fn start_stream_with_map(
        h: &Harness,
        redaction_map: Arc<RedactionMap>,
    ) -> (
        mpsc::Sender<Result<Bytes, OutboundError>>,
        impl tokio_stream::Stream<Item = Result<Bytes, axum::Error>> + Unpin,
    ) {
        start_stream_in_format(h, redaction_map, FormatLabel::OpenAi)
    }

    /// Same format on both sides, so frames pass through the translator unchanged.
    fn start_stream_in_format(
        h: &Harness,
        redaction_map: Arc<RedactionMap>,
        format: FormatLabel,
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
                privacy_detail: None,
                privacy_header: None,
                redaction_map,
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
        let (up_tx, mut body) = start_stream(&h);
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
        let (up_tx, mut body) = start_stream(&h);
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

    fn text_chunk(text: &str) -> Bytes {
        Bytes::from(format!(
            "data: {}\n\n",
            json!({"choices":[{"delta":{"content":text}}]})
        ))
    }

    async fn read_until(
        body: &mut (impl tokio_stream::Stream<Item = Result<Bytes, axum::Error>> + Unpin),
        needle: &str,
    ) -> String {
        let mut seen = String::new();
        while !seen.contains(needle) {
            let chunk = body.next().await.unwrap().unwrap();
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
        seen
    }

    #[tokio::test]
    async fn restore_holds_a_split_placeholder_and_sends_the_value() {
        let h = harness("restore-split").await;
        let (up_tx, mut body) = start_stream_with_map(&h, email_map());
        up_tx.send(Ok(text_chunk("mail <RTX_EM"))).await.unwrap();
        up_tx.send(Ok(text_chunk("AIL_1> ok"))).await.unwrap();
        up_tx.send(Ok(Bytes::from(USAGE))).await.unwrap();
        up_tx
            .send(Ok(Bytes::from("data: [DONE]\n\n")))
            .await
            .unwrap();
        let seen = read_until(&mut body, "[DONE]").await;
        assert!(seen.contains("ann@corp.co.id"));
        assert!(!seen.contains("RTX_"));
        drop(up_tx);
        final_log(&h).await;
        // Usage is read before restore and does not change.
        assert_eq!(usage_status(&h).await, (200, 7));
        let data: String = sqlx::query_scalar("SELECT data FROM requestDetails LIMIT 1")
            .fetch_one(&h.db.pool)
            .await
            .unwrap();
        assert!(!data.contains("ann@corp.co.id"));
        let _ = std::fs::remove_dir_all(&h.root);
    }

    const PRIVACY_COMMENT: &str = ": x-routrix-privacy redacted=1;restored=1;unresolved=0\n\n";

    #[tokio::test]
    async fn stream_ends_with_privacy_comment() {
        let h = harness("comment-end").await;
        let (up_tx, mut body) = start_stream_with_map(&h, email_map());
        up_tx.send(Ok(text_chunk("mail <RTX_EM"))).await.unwrap();
        up_tx.send(Ok(text_chunk("AIL_1> ok"))).await.unwrap();
        up_tx
            .send(Ok(Bytes::from("data: [DONE]\n\n")))
            .await
            .unwrap();
        let seen = read_until(&mut body, "[DONE]").await;
        assert_eq!(seen.matches(": x-routrix-privacy").count(), 1);
        // The comment is the last thing before the final frame.
        assert!(
            seen.ends_with(&format!("{PRIVACY_COMMENT}data: [DONE]\n\n")),
            "comment is not right before [DONE]"
        );
        // The stream still parses like before: the comment makes no frame.
        let frames = SseLineParser::new().feed(seen.as_bytes()).unwrap();
        assert!(frames.iter().all(|frame| !frame.data.contains("x-routrix")));
        assert!(frames.last().unwrap().is_done());
        drop(up_tx);
        final_log(&h).await;
        let _ = std::fs::remove_dir_all(&h.root);
    }

    #[tokio::test]
    async fn privacy_comment_before_failed_and_incomplete() {
        for kind in ["response.failed", "response.incomplete"] {
            let h = harness(&format!("comment-{kind}")).await;
            let (up_tx, mut body) =
                start_stream_in_format(&h, email_map(), FormatLabel::OpenAiResponses);
            let frame = format!(
                "event: {kind}\ndata: {}\n\n",
                json!({ "type": kind, "response": { "status": "failed" } })
            );
            up_tx.send(Ok(Bytes::from(frame))).await.unwrap();
            let seen = read_until(&mut body, kind).await;
            assert_eq!(seen.matches(": x-routrix-privacy").count(), 1, "{kind}");
            assert!(
                seen.contains(&format!("unresolved=0\n\nevent: {kind}\n")),
                "{kind}: comment is not right before the final frame"
            );
            drop(up_tx);
            final_log(&h).await;
            let _ = std::fs::remove_dir_all(&h.root);
        }
    }

    #[tokio::test]
    async fn no_comment_when_nothing_redacted() {
        let h = harness("comment-none").await;
        let (up_tx, mut body) = start_stream(&h);
        up_tx.send(Ok(text_chunk("hello"))).await.unwrap();
        up_tx
            .send(Ok(Bytes::from("data: [DONE]\n\n")))
            .await
            .unwrap();
        let seen = read_until(&mut body, "[DONE]").await;
        assert!(!seen.contains("x-routrix-privacy"));
        drop(up_tx);
        final_log(&h).await;
        let _ = std::fs::remove_dir_all(&h.root);
    }

    #[tokio::test]
    async fn no_comment_when_the_stream_stops_without_a_final_frame() {
        let h = harness("comment-cut").await;
        let (up_tx, mut body) = start_stream_with_map(&h, email_map());
        up_tx
            .send(Ok(text_chunk("mail <RTX_EMAIL_1>")))
            .await
            .unwrap();
        drop(up_tx);
        let mut seen = String::new();
        while let Some(chunk) = body.next().await {
            seen.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
        }
        assert!(seen.contains("ann@corp.co.id"));
        assert!(!seen.contains("x-routrix-privacy"));
        final_log(&h).await;
        let _ = std::fs::remove_dir_all(&h.root);
    }

    #[tokio::test]
    async fn client_leaving_before_the_final_frame_sends_no_comment() {
        let h = harness("comment-leave").await;
        let map = email_map();
        let (up_tx, mut body) = start_stream_with_map(&h, Arc::clone(&map));
        up_tx
            .send(Ok(text_chunk("mail <RTX_EMAIL_1>")))
            .await
            .unwrap();
        let _ = body.next().await.unwrap().unwrap();
        drop(body);
        // The relay must end without a panic, even with the final frame still coming.
        let _ = up_tx.send(Ok(Bytes::from("data: [DONE]\n\n"))).await;
        let entry = final_log(&h).await;
        assert_eq!(entry.status, Some(499));
        drop(up_tx);
        let _ = std::fs::remove_dir_all(&h.root);
    }

    #[tokio::test]
    async fn client_disconnect_drops_map() {
        let h = harness("drop-map").await;
        let map = email_map();
        let (up_tx, mut body) = start_stream_with_map(&h, Arc::clone(&map));
        up_tx.send(Ok(text_chunk("mail <RTX_EM"))).await.unwrap();
        up_tx.send(Ok(text_chunk("AIL_1> ok"))).await.unwrap();
        let _ = body.next().await.unwrap().unwrap();
        drop(body);
        let entry = final_log(&h).await;
        assert_eq!(entry.status, Some(499));
        // The relay task owns the other references. When it ends, only the test holds one.
        for _ in 0..200 {
            if Arc::strong_count(&map) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(
            Arc::strong_count(&map),
            1,
            "map still held after disconnect"
        );
        drop(up_tx);
        let _ = std::fs::remove_dir_all(&h.root);
    }
}
