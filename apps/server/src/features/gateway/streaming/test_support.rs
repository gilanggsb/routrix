//! Shared helpers for the stream relay tests.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use axum::http::StatusCode;
use bytes::Bytes;
use serde_json::json;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;

use super::super::{stream_peek::Replay, translate::FormatLabel};
use super::{StreamResponseContext, stream_gateway_response};
use crate::{
    db::Database,
    features::privacy::RedactionMap,
    outbound::{OutboundByteStream, OutboundError},
    shared::{
        console_log::{LogEntry, console_log},
        http::UsageLiveTracker,
    },
};

pub(super) struct Harness {
    pub(super) db: Arc<Database>,
    pub(super) root: PathBuf,
    pub(super) request_id: String,
}

pub(super) async fn harness(name: &str) -> Harness {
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

pub(super) fn start_stream(
    h: &Harness,
) -> (
    mpsc::Sender<Result<Bytes, OutboundError>>,
    impl tokio_stream::Stream<Item = Result<Bytes, axum::Error>> + Unpin,
) {
    start_stream_with_map(h, Arc::default())
}

/// A map holding `<RTX_EMAIL_1>` for the value `ann@corp.co.id`.
pub(super) fn email_map() -> Arc<RedactionMap> {
    use crate::{
        features::privacy::{
            Category, FieldPath, Finding,
            policy::{Mode, PrivacyPolicy},
            redact::redact_request,
        },
        translate::{ContentPart, NormalizedChatRequest, NormalizedMessage},
    };
    let value = "ann@corp.co.id";
    let mut req = NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "user".into(),
            content: ContentPart::from_text(value.into()),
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
    let policy = PrivacyPolicy {
        mode: Mode::Redact,
        categories: Default::default(),
        ..Default::default()
    };
    let map = redact_request(&mut req, &findings, &policy);
    assert_eq!(map.redacted_count(), 1, "test map must hold one value");
    Arc::new(map)
}

pub(super) fn start_stream_with_map(
    h: &Harness,
    redaction_map: Arc<RedactionMap>,
) -> (
    mpsc::Sender<Result<Bytes, OutboundError>>,
    impl tokio_stream::Stream<Item = Result<Bytes, axum::Error>> + Unpin,
) {
    start_stream_in_format(h, redaction_map, FormatLabel::OpenAi)
}

/// Same format on both sides, so frames pass through the translator unchanged.
pub(super) fn start_stream_in_format(
    h: &Harness,
    redaction_map: Arc<RedactionMap>,
    format: FormatLabel,
) -> (
    mpsc::Sender<Result<Bytes, OutboundError>>,
    impl tokio_stream::Stream<Item = Result<Bytes, axum::Error>> + Unpin,
) {
    start_stream_from(StreamResponseContext {
        redaction_map,
        ..context(h, format, format)
    })
}

pub(super) fn start_stream_from(
    ctx: StreamResponseContext,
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
    let resp = stream_gateway_response(upstream, None, ctx, Replay::default());
    (up_tx, resp.into_body().into_data_stream())
}

/// An SSE upstream with nothing redacted and no monitoring.
pub(super) fn context(
    h: &Harness,
    upstream_format: FormatLabel,
    client_format: FormatLabel,
) -> StreamResponseContext {
    let live_usage = Arc::new(UsageLiveTracker::new());
    let guard = live_usage.begin("prov-1".to_owned(), "m".to_owned(), None, 0);
    StreamResponseContext {
        db: Arc::clone(&h.db),
        live_usage,
        active_guard: Some(guard),
        monitoring: None,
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
        privacy_detail: None,
        privacy_header: None,
        redaction_map: Arc::default(),
        resp_headers_json: json!({}),
        upstream_is_sse: true,
        max_event_bytes: TEST_MAX_EVENT_BYTES,
        request_id: h.request_id.clone(),
        started: Instant::now(),
    }
}

pub(super) async fn final_log(h: &Harness) -> LogEntry {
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

pub(super) async fn usage_status(h: &Harness) -> (i64, i64) {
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

pub(super) const CHUNK: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n";
pub(super) const USAGE: &str =
    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":7}}\n\n";

pub(super) fn text_chunk(text: &str) -> Bytes {
    Bytes::from(format!(
        "data: {}\n\n",
        json!({"choices":[{"delta":{"content":text}}]})
    ))
}

pub(super) async fn read_until(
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

pub(super) const TEST_MAX_EVENT_BYTES: usize = 4096;

pub(super) const ALL: [FormatLabel; 3] = [
    FormatLabel::OpenAi,
    FormatLabel::Claude,
    FormatLabel::OpenAiResponses,
];

pub(super) const FINISH: &str =
    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n";

pub(super) type Item = Result<Vec<u8>, OutboundError>;

pub(super) fn ok(text: &str) -> Item {
    Ok(text.as_bytes().to_vec())
}

/// Relays `items` to the end and returns the client body and the recorded status.
pub(super) async fn relay(
    upstream: FormatLabel,
    client: FormatLabel,
    upstream_is_sse: bool,
    items: Vec<Item>,
) -> (String, i64) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let h = harness(&format!("relay-{}", NEXT.fetch_add(1, Ordering::Relaxed))).await;
    let (up_tx, mut body) = start_stream_from(StreamResponseContext {
        upstream_is_sse,
        ..context(&h, upstream, client)
    });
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

pub(super) fn count(body: &str, needle: &str) -> usize {
    body.matches(needle).count()
}

/// Exactly one error frame in the client protocol, followed by one `[DONE]`
/// for OpenAI clients.
pub(super) fn assert_one_error(client: FormatLabel, body: &str, code: &str) {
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
