mod buckets;
pub(crate) mod checkpoint;
mod guard;
mod metrics;

use buckets::{ConcurrencyWindow, ModelConcurrencySeries};
pub use guard::MonitoringGuard;
use metrics::MonitoringMetrics;

use crate::features::monitoring::GatewayHealth;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use tokio::sync::{broadcast, watch};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use super::monitoring_metadata::{
    ApiKeyLabel, IngressMetadata, MonitoringRequest, RequestOutcome, RequestSnapshot,
};
use super::{
    monitoring_loop::{LoopSignal, fingerprint_request, record_fingerprint},
    monitoring_metadata::{
        RequestLifecycle, RequestTelemetry, StageEntry, StageEvent, known_model,
    },
};

pub const MAX_RECENT_REQUESTS: usize = 100;
pub const CONCURRENCY_BUCKET_SECS: u64 = 5;
pub const MAX_BUCKETS: usize = 180;
pub const MAX_LOOP_FINGERPRINTS: usize = 256;
pub const MAX_ACTIVE_REQUESTS: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct ContextBreakdown {
    pub system: u64,
    pub history: u64,
    pub tools: u64,
    pub results: u64,
    pub input: u64,
    pub total: u64,
    #[serde(rename = "contextWindowMax")]
    pub context_window_max: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct MonitoringSnapshot {
    #[serde(rename = "serverTimeMs")]
    pub server_time_ms: u128,
    #[serde(rename = "windowBuckets")]
    pub window_buckets: Vec<u32>,
    #[serde(rename = "modelBuckets")]
    pub model_buckets: Vec<ModelConcurrencySeries>,
    #[serde(rename = "bucketGaps", skip_serializing_if = "Vec::is_empty")]
    pub bucket_gaps: Vec<bool>,
    #[serde(rename = "activeRequests")]
    pub active_requests: Vec<RequestSnapshot>,
    #[serde(rename = "recentRequests")]
    pub recent_requests: Vec<RequestSnapshot>,
    pub metrics: MonitoringMetrics,
    pub health: Option<GatewayHealth>,
}

#[derive(Default)]
struct TrackerState {
    active: Vec<RequestSnapshot>,
    recent: VecDeque<RequestSnapshot>,
    buckets: ConcurrencyWindow,
    fingerprints: VecDeque<String>,
    next_token: u64,
    recent_ttl_ms: Option<u64>,
}

const DEFAULT_RECENT_TTL_MS: u64 = 86_400_000;

fn recent_at(completed_at_ms: u64, now_ms: u64, ttl_ms: u64) -> bool {
    now_ms
        .checked_sub(completed_at_ms)
        .is_some_and(|age| age < ttl_ms)
}

impl TrackerState {
    fn allocate_id(&mut self) -> u64 {
        let id = self.next_token;
        self.next_token = id.checked_add(1).expect("monitoring ID space exhausted");
        id
    }

    fn prune_recent(&mut self, now_ms: u64, ttl_ms: u64) {
        // An as-of cutoff may have been obtained before this lock was acquired.
        self.recent.retain(|row| {
            row.completed_at_ms
                .is_some_and(|ms| ms > now_ms || recent_at(ms, now_ms, ttl_ms))
        });
    }
}

#[derive(Clone)]
pub struct MonitoringTracker {
    state: Arc<Mutex<TrackerState>>,
    updates: broadcast::Sender<()>,
    shutdown: watch::Sender<bool>,
}

impl Default for MonitoringTracker {
    fn default() -> Self {
        Self::new()
    }
}
impl MonitoringTracker {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(TrackerState::default())),
            updates: broadcast::channel(16).0,
            shutdown: watch::channel(false).0,
        }
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<()> {
        self.updates.subscribe()
    }

    /// Reopens streaming after a restart that did not happen.
    pub fn clear_shutdown(&self) {
        let _ = self.shutdown.send(false);
    }

    pub fn signal_shutdown(&self) {
        let _ = self.shutdown.send(true);
    }

    pub(crate) fn shutdown_signal(&self) -> watch::Receiver<bool> {
        self.shutdown.subscribe()
    }

    pub(crate) fn notify(&self) {
        // Sending with no listeners is routine; the collector is still up to date.
        let _ = self.updates.send(());
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, TrackerState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(crate) fn prune_recent(&self, now_ms: u64, ttl_ms: u64) {
        let mut state = self.lock_state();
        state.recent_ttl_ms = Some(ttl_ms);
        state.prune_recent(now_ms, ttl_ms);
    }

    pub(crate) fn sweep(&self, now_ms: u64, ttl_ms: u64) {
        let mut state = self.lock_state();
        state.recent_ttl_ms = Some(ttl_ms);
        state.prune_recent(now_ms, ttl_ms);
        state.buckets.advance(bucket_at(now_ms.into()));
    }

    pub(crate) fn clear_history(&self, now_ms: u64) {
        let mut state = self.lock_state();
        state.recent.clear();
        state.fingerprints.clear();
        state.buckets.clear_history(bucket_at(now_ms.into()));
    }

    pub fn snapshot(&self) -> MonitoringSnapshot {
        let mut state = self.lock_state();
        let observed_ms = now_ms() as u64;
        state
            .recent
            .retain(|row| row.completed_at_ms.is_some_and(|ms| ms <= observed_ms));
        Self::snapshot_locked(state, observed_ms)
    }

    #[cfg(test)]
    pub(crate) fn snapshot_at(&self, server_time_ms: u64) -> MonitoringSnapshot {
        Self::snapshot_locked(self.lock_state(), server_time_ms)
    }

    fn snapshot_locked(
        mut state: std::sync::MutexGuard<'_, TrackerState>,
        server_time_ms: u64,
    ) -> MonitoringSnapshot {
        let ttl_ms = state.recent_ttl_ms.unwrap_or(DEFAULT_RECENT_TTL_MS);
        state.prune_recent(server_time_ms, ttl_ms);
        let (window_buckets, model_buckets) =
            state.buckets.snapshot(bucket_at(server_time_ms.into()));
        let bucket_gaps = state.buckets.gaps();
        let active_requests = state.active.clone();
        let recent_requests: Vec<_> = state
            .recent
            .iter()
            .filter(|row| row.completed_at_ms.is_some_and(|ms| ms <= server_time_ms))
            .cloned()
            .collect();
        drop(state);
        let metrics = MonitoringMetrics::from_requests(&active_requests, &recent_requests);
        MonitoringSnapshot {
            server_time_ms: server_time_ms.into(),
            window_buckets,
            model_buckets,
            bucket_gaps,
            active_requests,
            recent_requests,
            metrics,
            health: None,
        }
    }
    pub fn begin(&self, request: MonitoringRequest) -> MonitoringGuard {
        let received_at = request.received_at().unwrap_or_else(Instant::now);
        let started_at_ms = now_ms().saturating_sub(received_at.elapsed().as_millis()) as u64;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.active.len() >= MAX_ACTIVE_REQUESTS {
            return MonitoringGuard::new(None, received_at);
        }
        let id = state.allocate_id();
        state.active.push(RequestSnapshot {
            id,
            started_at_ms,
            completed_at_ms: None,
            stream_bucket_key: None,
            restored: false,
            metadata: request,
            lifecycle: RequestLifecycle::active(),
            telemetry: RequestTelemetry {
                stages: vec![StageEntry::new(StageEvent::Received, 0, 0)],
                ..Default::default()
            },
        });
        drop(state);
        self.notify();
        MonitoringGuard::new(Some((self.clone(), id)), received_at)
    }
    fn finish(&self, id: u64, outcome: RequestOutcome, elapsed_ms: u64) {
        let state = self.lock_state();
        self.finish_locked(state, id, outcome, elapsed_ms, now_ms() as u64);
    }

    #[cfg(test)]
    pub(crate) fn complete_for_checkpoint_test(&self, at: u64) {
        let _guard = self.begin(MonitoringRequest::default());
        let id = self.lock_state().active.last().unwrap().id;
        self.finish_at(id, RequestOutcome::Completed, 0, at);
    }

    #[cfg(test)]
    fn finish_at(&self, id: u64, outcome: RequestOutcome, elapsed_ms: u64, completed_at_ms: u64) {
        self.finish_locked(self.lock_state(), id, outcome, elapsed_ms, completed_at_ms);
    }

    fn finish_locked(
        &self,
        mut state: std::sync::MutexGuard<'_, TrackerState>,
        id: u64,
        outcome: RequestOutcome,
        elapsed_ms: u64,
        completed_at_ms: u64,
    ) {
        let Some(pos) = state.active.iter().position(|item| item.id == id) else {
            return;
        };
        let mut item = state.active.remove(pos);
        if let Some(model_key) = item.stream_bucket_key.take() {
            state
                .buckets
                .finish(bucket_at(completed_at_ms.into()), &model_key);
        }
        item.lifecycle = RequestLifecycle::finished(outcome);
        item.completed_at_ms = Some(completed_at_ms);
        item.push_stage(
            match outcome {
                RequestOutcome::Completed => StageEvent::Completed,
                RequestOutcome::Error => StageEvent::Error(item.telemetry.failure),
                RequestOutcome::Cancelled => StageEvent::Cancelled,
            },
            elapsed_ms,
        );
        state.recent.push_back(item);
        while state.recent.len() > MAX_RECENT_REQUESTS {
            state.recent.pop_front();
        }
        drop(state);
        self.notify();
    }
    #[cfg(test)]
    pub(crate) fn record_bucket_for_test(&self, bucket: u64) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.buckets.start(bucket, "gpt-4");
        state.buckets.finish(bucket, "gpt-4");
    }

    pub fn record_loop(&self, label: &ApiKeyLabel, model: &str, body: &Value) -> LoopSignal {
        let fingerprint = fingerprint_request(label, model, body);
        record_fingerprint(
            &mut self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .fingerprints,
            fingerprint,
        )
    }
}

/// Estimated tokens (four characters each) by role, for Chat Completions,
/// Claude Messages and Responses request bodies.
pub fn estimate_context_breakdown(body: &Value) -> ContextBreakdown {
    let mut chars = ContextBreakdown::default();
    for key in ["system", "instructions"] {
        chars.system += body.get(key).map_or(0, value_chars);
    }
    match body.get("input") {
        Some(Value::Array(items)) => items.iter().for_each(|item| add_item(&mut chars, item)),
        Some(text) => chars.input += value_chars(text),
        None => {}
    }
    let messages = body.get("messages").and_then(Value::as_array);
    for message in messages.into_iter().flatten() {
        add_item(&mut chars, message);
    }
    chars.tools = body.get("tools").map_or(0, value_chars);

    let mut result = ContextBreakdown {
        system: chars.system / 4,
        history: chars.history / 4,
        tools: chars.tools / 4,
        results: chars.results / 4,
        input: chars.input / 4,
        total: 0,
        context_window_max: body
            .get("model")
            .and_then(Value::as_str)
            .and_then(known_model)
            .map(|(_, window)| window),
    };
    result.total = result.system + result.history + result.tools + result.results + result.input;
    result
}

/// Adds one message or Responses input item to the matching character count.
fn add_item(chars: &mut ContextBreakdown, item: &Value) {
    let field = |key: &str| item.get(key).map_or(0, value_chars);
    match item.get("type").and_then(Value::as_str) {
        Some("function_call_output" | "custom_tool_call_output") => {
            chars.results += field("output");
            return;
        }
        Some("function_call" | "custom_tool_call") => {
            chars.history += field("name") + field("arguments") + field("input");
            return;
        }
        Some("reasoning") => {
            chars.history += field("summary") + field("content");
            return;
        }
        _ => {}
    }
    match item.get("role").and_then(Value::as_str).unwrap_or("user") {
        "system" | "developer" => chars.system += field("content"),
        "tool" => chars.results += field("content"),
        "assistant" => {
            chars.history += field("content");
            let calls = item.get("tool_calls").and_then(Value::as_array);
            for call in calls.into_iter().flatten() {
                chars.history += call.get("function").map_or(0, value_chars);
            }
        }
        _ => match item.get("content") {
            // Claude sends tool results inside a user message.
            Some(Value::Array(blocks)) => {
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                        chars.results += value_chars(block);
                    } else {
                        chars.input += value_chars(block);
                    }
                }
            }
            content => chars.input += content.map_or(0, value_chars),
        },
    }
}

fn value_chars(value: &Value) -> u64 {
    match value {
        Value::String(s) => s.chars().count() as u64,
        Value::Array(a) => a.iter().map(value_chars).sum(),
        Value::Object(o) => {
            let field = |key: &str| o.get(key).map_or(0, value_chars);
            match o.get("type").and_then(Value::as_str) {
                // Encoded media is not text, so its length says nothing about tokens.
                Some("image" | "image_url" | "input_image" | "input_audio" | "base64") => 0,
                Some("tool_result") => field("content"),
                Some("tool_use") => field("name") + field("input"),
                Some("thinking") => field("thinking"),
                Some("redacted_thinking") => 0,
                _ => o.values().map(value_chars).sum(),
            }
        }
        _ => 0,
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn bucket_at(time_ms: u128) -> u64 {
    (time_ms / (1000 * u128::from(CONCURRENCY_BUCKET_SECS))) as u64
}
