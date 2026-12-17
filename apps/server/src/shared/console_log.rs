//! In-memory ring buffer and broadcast channel for live server console logs.

use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
};

use serde::Serialize;
use tokio::sync::broadcast;

use super::{
    http::{Clock, SystemClock, format_epoch_utc},
    security::scrub_inline_error_secrets,
};

pub const CONSOLE_LOG_CAPACITY: usize = 500;
pub const CONSOLE_LOG_BROADCAST_CAPACITY: usize = 256;

/// Severity level for a structured console log entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// Structured server console log line stored in the ring buffer and emitted over SSE.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogEntry {
    pub seq: u64,
    pub ts: String,
    pub level: LogLevel,
    pub source: String,
    pub message: String,
    pub request_id: Option<String>,
    /// Calling API key display name, control chars stripped and length-capped.
    pub api_key_name: Option<String>,
    pub provider: Option<String>,
    pub provider_name: Option<String>,
    pub model: Option<String>,
    /// Model name the client sent (alias or combo), scrubbed and length-capped.
    pub requested_model: Option<String>,
    pub status: Option<u16>,
    pub duration_ms: Option<u64>,
    /// Scrubbed upstream error or cause text; kept only in the in-memory buffer.
    pub detail: Option<String>,
    /// Fixed operation or route label, length-capped; omitted when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    /// Fixed error category label, length-capped; omitted when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

impl LogEntry {
    /// Creates a new log entry with default `seq` and `ts` populated on push.
    pub fn new(level: LogLevel, source: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            seq: 0,
            ts: String::new(),
            level,
            source: source.into(),
            message: message.into(),
            request_id: None,
            api_key_name: None,
            provider: None,
            provider_name: None,
            model: None,
            requested_model: None,
            status: None,
            duration_ms: None,
            detail: None,
            operation: None,
            category: None,
        }
    }

    pub fn info(source: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(LogLevel::Info, source, message)
    }

    pub fn warn(source: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(LogLevel::Warn, source, message)
    }

    pub fn error(source: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(LogLevel::Error, source, message)
    }

    pub fn request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }

    pub fn api_key_name(mut self, api_key_name: impl Into<String>) -> Self {
        self.api_key_name = Some(api_key_name.into());
        self
    }

    /// Sets the key name only when present; `None` leaves the field unset.
    pub fn api_key_name_opt(mut self, api_key_name: Option<&str>) -> Self {
        self.api_key_name = api_key_name.map(str::to_owned);
        self
    }

    pub fn provider(mut self, provider: impl Into<String>) -> Self {
        self.provider = Some(provider.into());
        self
    }

    pub fn provider_name(mut self, provider_name: impl Into<String>) -> Self {
        self.provider_name = Some(provider_name.into());
        self
    }

    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    pub fn requested_model(mut self, requested_model: impl Into<String>) -> Self {
        self.requested_model = Some(requested_model.into());
        self
    }

    pub fn status(mut self, status: u16) -> Self {
        self.status = Some(status);
        self
    }

    pub fn duration_ms(mut self, duration_ms: u64) -> Self {
        self.duration_ms = Some(duration_ms);
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn operation(mut self, operation: impl Into<String>) -> Self {
        self.operation = Some(operation.into());
        self
    }

    pub fn category(mut self, category: impl Into<String>) -> Self {
        self.category = Some(category.into());
        self
    }
}

/// Max characters kept in `LogEntry::requested_model`.
pub const REQUESTED_MODEL_MAX_CHARS: usize = 200;

/// Max characters kept in `LogEntry::api_key_name`.
pub const API_KEY_NAME_MAX_CHARS: usize = 64;

/// Max characters kept in `LogEntry::operation` and `LogEntry::category`.
pub const LABEL_MAX_CHARS: usize = 64;

fn bound_label(label: Option<String>) -> Option<String> {
    label
        .map(|l| {
            l.chars()
                .filter(|c| !c.is_control())
                .take(LABEL_MAX_CHARS)
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .filter(|l| !l.is_empty())
}

/// Max characters kept in `LogEntry::detail`.
pub const DETAIL_MAX_CHARS: usize = 4096;
const DETAIL_TRUNCATED_MARKER: &str = "…[dipotong]";

fn truncate_detail(text: &str) -> String {
    match text.char_indices().nth(DETAIL_MAX_CHARS) {
        Some((idx, _)) => format!("{}{DETAIL_TRUNCATED_MARKER}", &text[..idx]),
        None => text.to_owned(),
    }
}

/// Compact duration for log messages: `949ms`, `1.5s`.
pub fn format_duration_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.1}s", ms as f64 / 1000.0)
    }
}

#[derive(Default)]
struct ConsoleLogInner {
    entries: VecDeque<LogEntry>,
    next_seq: u64,
}

/// Thread-safe ring buffer of recent log entries paired with a broadcast channel.
pub struct ConsoleLog {
    inner: Mutex<ConsoleLogInner>,
    capacity: usize,
    tx: broadcast::Sender<LogEntry>,
}

impl Default for ConsoleLog {
    fn default() -> Self {
        Self::new()
    }
}

impl ConsoleLog {
    pub fn new() -> Self {
        Self::with_capacity(CONSOLE_LOG_CAPACITY, CONSOLE_LOG_BROADCAST_CAPACITY)
    }

    fn with_capacity(capacity: usize, broadcast_capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(broadcast_capacity);
        Self {
            inner: Mutex::new(ConsoleLogInner {
                entries: VecDeque::with_capacity(capacity),
                next_seq: 0,
            }),
            capacity,
            tx,
        }
    }

    /// Redacts secrets, assigns a monotonic sequence number and UTC timestamp,
    /// stores the entry in the ring buffer, and broadcasts it to subscribers.
    pub fn push(&self, mut entry: LogEntry) -> LogEntry {
        entry.message = scrub_inline_error_secrets(&entry.message);
        entry.requested_model = entry
            .requested_model
            .take()
            .map(|m| {
                scrub_inline_error_secrets(&m)
                    .chars()
                    .take(REQUESTED_MODEL_MAX_CHARS)
                    .collect::<String>()
            })
            .filter(|m| !m.is_empty());
        entry.api_key_name = entry
            .api_key_name
            .take()
            .map(|n| {
                n.chars()
                    .filter(|c| !c.is_control())
                    .take(API_KEY_NAME_MAX_CHARS)
                    .collect::<String>()
                    .trim()
                    .to_owned()
            })
            .filter(|n| !n.is_empty());
        entry.operation = bound_label(entry.operation.take());
        entry.category = bound_label(entry.category.take());
        entry.detail = entry
            .detail
            .take()
            .map(|d| truncate_detail(&scrub_inline_error_secrets(&d)))
            .filter(|d| !d.is_empty());
        if entry.ts.is_empty() {
            entry.ts = format_epoch_utc(SystemClock.now()).1;
        }
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.next_seq = guard.next_seq.saturating_add(1);
            entry.seq = guard.next_seq;
            if self.capacity > 0 {
                if guard.entries.len() >= self.capacity {
                    guard.entries.pop_front();
                }
                guard.entries.push_back(entry.clone());
            }
        }
        let _ = self.tx.send(entry.clone());
        entry
    }

    /// Pushes the entry (redacted and broadcast) and mirrors the redacted line to stderr.
    pub fn push_stderr(&self, entry: LogEntry) -> LogEntry {
        let stored = self.push(entry);
        let mut prefix = format!("[{}] {}", stored.level.as_str(), stored.source);
        if let Some(request_id) = &stored.request_id {
            prefix.push_str(&format!(" request_id={request_id}"));
        }
        if let Some(name) = &stored.api_key_name {
            prefix.push_str(&format!(" key={name}"));
        }
        eprintln!("{prefix}: {}", stored.message);
        stored
    }

    pub fn info(&self, source: impl Into<String>, message: impl Into<String>) -> LogEntry {
        self.push(LogEntry::info(source, message))
    }

    pub fn warn(&self, source: impl Into<String>, message: impl Into<String>) -> LogEntry {
        self.push(LogEntry::warn(source, message))
    }

    pub fn error(&self, source: impl Into<String>, message: impl Into<String>) -> LogEntry {
        self.push(LogEntry::error(source, message))
    }

    pub fn snapshot(&self) -> Vec<LogEntry> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.entries.iter().cloned().collect()
    }

    pub fn clear(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.entries.clear();
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LogEntry> {
        self.tx.subscribe()
    }
}

static CONSOLE_LOG: OnceLock<ConsoleLog> = OnceLock::new();

/// Returns the process-wide lazy-initialized `ConsoleLog` instance.
pub fn console_log() -> &'static ConsoleLog {
    CONSOLE_LOG.get_or_init(ConsoleLog::new)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{CONSOLE_LOG_CAPACITY, ConsoleLog, LogEntry, LogLevel, console_log};

    #[test]
    fn buffer_caps_at_500_lines_and_keeps_latest() {
        let log = ConsoleLog::new();
        for i in 1..=501 {
            log.info("test", format!("line {i}"));
        }

        let entries = log.snapshot();
        assert_eq!(entries.len(), CONSOLE_LOG_CAPACITY);
        assert_eq!(entries.first().unwrap().seq, 2);
        assert_eq!(entries.first().unwrap().message, "line 2");
        assert_eq!(entries.last().unwrap().seq, 501);
        assert_eq!(entries.last().unwrap().message, "line 501");
    }

    #[test]
    fn clear_empties_snapshot_while_seq_remains_monotonic() {
        let log = ConsoleLog::new();
        let first = log.info("gateway", "before clear");
        assert_eq!(first.seq, 1);

        log.clear();
        assert!(log.snapshot().is_empty());

        let second = log.warn("gateway", "after clear");
        assert_eq!(second.seq, 2);
        assert_eq!(log.snapshot().len(), 1);
    }

    #[test]
    fn redacts_api_key_and_bearer_token_before_storing_and_broadcasting() {
        let log = ConsoleLog::new();
        let mut rx = log.subscribe();

        let api_key = "sk-test-secret-api-key-123456";
        let bearer_token = "tok_secret_bearer_987654";
        let stored = log.error(
            "gateway",
            format!("auth failed with Authorization: Bearer {bearer_token} and key {api_key}"),
        );

        assert!(!stored.message.contains(api_key));
        assert!(!stored.message.contains(bearer_token));
        assert!(stored.message.contains("[REDACTED]"));

        let snap = log.snapshot();
        assert_eq!(snap.len(), 1);
        assert!(!snap[0].message.contains(api_key));
        assert!(!snap[0].message.contains(bearer_token));

        let streamed = rx.try_recv().unwrap();
        assert_eq!(streamed, snap[0]);
    }

    #[test]
    fn seq_is_strictly_monotonic_and_builder_sets_optional_fields() {
        let log = ConsoleLog::new();
        let e1 = log.push(
            LogEntry::info("gateway", "started")
                .request_id("req-1")
                .provider("openai")
                .model("gpt-4o"),
        );
        let e2 = log.push(
            LogEntry::error("gateway", "failed")
                .request_id("req-1")
                .status(502)
                .duration_ms(42),
        );

        assert_eq!(e1.seq, 1);
        assert_eq!(e2.seq, 2);
        assert!(e2.seq > e1.seq);
        assert!(e1.ts.ends_with('Z') && e1.ts.contains('T'));

        let json: Value = serde_json::to_value(&e2).unwrap();
        assert_eq!(json["level"], "error");
        assert_eq!(json["source"], "gateway");
        assert_eq!(json["request_id"], "req-1");
        assert_eq!(json["status"], 502);
        assert_eq!(json["duration_ms"], 42);
        assert_eq!(e1.level, LogLevel::Info);
        assert_eq!(e1.provider.as_deref(), Some("openai"));
        assert_eq!(e1.model.as_deref(), Some("gpt-4o"));
    }

    #[test]
    fn detail_is_scrubbed_truncated_and_serialized() {
        let log = ConsoleLog::new();
        let api_key = "sk-test-secret-api-key-123456";
        let stored = log.push(LogEntry::error("gateway", "failed").detail(format!(
            "upstream said: Authorization: Bearer {api_key} bad"
        )));
        let detail = stored.detail.as_deref().unwrap();
        assert!(!detail.contains(api_key));
        assert!(detail.contains("[REDACTED]"));
        let json: Value = serde_json::to_value(&stored).unwrap();
        assert_eq!(json["detail"], detail);

        let none = log.info("gateway", "ok");
        let json: Value = serde_json::to_value(&none).unwrap();
        assert!(json["detail"].is_null());

        let long = "é".repeat(5000);
        let stored = log.push(LogEntry::error("gateway", "long").detail(long));
        let detail = stored.detail.unwrap();
        assert!(detail.ends_with("…[dipotong]"));
        assert_eq!(detail.chars().count(), 4096 + "…[dipotong]".chars().count());
    }

    #[test]
    fn requested_model_is_serialized_scrubbed_and_capped() {
        let log = ConsoleLog::new();
        let stored = log
            .push(LogEntry::info("gateway", "started").requested_model("ont/deepseek-v4-pro-0813"));
        let json: Value = serde_json::to_value(&stored).unwrap();
        assert_eq!(json["requested_model"], "ont/deepseek-v4-pro-0813");

        let secret = "sk-test-secret-api-key-123456";
        let stored = log.push(
            LogEntry::info("gateway", "x")
                .requested_model(format!("Authorization: Bearer {secret}")),
        );
        let m = stored.requested_model.unwrap();
        assert!(!m.contains(secret));

        let stored = log.push(LogEntry::info("gateway", "x").requested_model("a".repeat(500)));
        assert_eq!(stored.requested_model.unwrap().chars().count(), 200);

        let none = log.info("gateway", "ok");
        let json: Value = serde_json::to_value(&none).unwrap();
        assert!(json["requested_model"].is_null());
    }

    #[test]
    fn subscribe_receives_new_lines_and_global_accessor_works() {
        let log = ConsoleLog::new();
        let mut rx = log.subscribe();

        let pushed = log.info("startup", "ready");
        let received = rx.try_recv().unwrap();
        assert_eq!(received, pushed);

        let _global = console_log();
    }

    #[test]
    fn operation_and_category_are_bounded_and_skipped_when_unset() {
        let log = ConsoleLog::new();
        let stored = log.push(
            LogEntry::info("usage", "x")
                .operation("o".repeat(200))
                .category("db_query_failed"),
        );
        assert_eq!(stored.operation.as_ref().unwrap().chars().count(), 64);
        let json = serde_json::to_string(&stored).unwrap();
        assert!(json.contains("\"category\":\"db_query_failed\""));
        let plain = log.push(LogEntry::info("usage", "x").operation("\n"));
        assert!(plain.operation.is_none());
        let json = serde_json::to_string(&plain).unwrap();
        assert!(!json.contains("operation") && !json.contains("category"));
    }

    #[test]
    fn api_key_name_sanitized_and_bounded() {
        let log = ConsoleLog::new();
        let stored = log.push(LogEntry::info("gateway", "x").api_key_name("a\nb\x1b[31mred\r"));
        let name = stored.api_key_name.unwrap();
        assert_eq!(name, "ab[31mred");
        let long = log.push(LogEntry::info("gateway", "x").api_key_name("k".repeat(200)));
        assert_eq!(long.api_key_name.unwrap().chars().count(), 64);
        let blank = log.push(LogEntry::info("gateway", "x").api_key_name("\n\t"));
        assert!(blank.api_key_name.is_none());
    }

    #[test]
    fn entry_never_contains_key_secret_or_hash() {
        let log = ConsoleLog::new();
        let stored = log.push(LogEntry::info("gateway", "x").api_key_name("mac-host"));
        let json = serde_json::to_string(&stored).unwrap();
        assert!(json.contains("\"api_key_name\":\"mac-host\""));
        assert!(!json.contains("api_key_id"));
        assert!(!json.contains("key_hash"));
        assert!(!json.contains("secret"));
    }
}
