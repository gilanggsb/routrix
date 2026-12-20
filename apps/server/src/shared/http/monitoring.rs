mod buckets;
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

use tokio::sync::broadcast;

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
}

#[derive(Clone)]
pub struct MonitoringTracker {
    state: Arc<Mutex<TrackerState>>,
    updates: broadcast::Sender<()>,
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
        }
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<()> {
        self.updates.subscribe()
    }

    pub(crate) fn notify(&self) {
        // Sending with no listeners is routine; the collector is still up to date.
        let _ = self.updates.send(());
    }

    pub fn snapshot(&self) -> MonitoringSnapshot {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let server_time_ms = now_ms();
        let (window_buckets, model_buckets) = state.buckets.snapshot(bucket_at(server_time_ms));
        let active_requests = state.active.clone();
        let recent_requests: Vec<_> = state.recent.iter().cloned().collect();
        drop(state);
        let metrics = MonitoringMetrics::from_requests(&active_requests, &recent_requests);
        MonitoringSnapshot {
            server_time_ms,
            window_buckets,
            model_buckets,
            active_requests,
            recent_requests,
            metrics,
            health: None,
        }
    }
    pub fn begin(&self, request: MonitoringRequest) -> MonitoringGuard {
        let received_at = request.received_at().unwrap_or_else(Instant::now);
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.active.len() >= MAX_ACTIVE_REQUESTS {
            return MonitoringGuard::new(None, received_at);
        }
        let id = state.next_token;
        state.next_token = state.next_token.wrapping_add(1);
        state.active.push(RequestSnapshot {
            id,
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
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(pos) = state.active.iter().position(|item| item.id == id) else {
            return;
        };
        let mut item = state.active.remove(pos);
        if item.telemetry.response_chunks.is_some() {
            let model_key = item.metadata.model_bucket_key().to_owned();
            state.buckets.finish(bucket_at(now_ms()), &model_key);
        }
        item.lifecycle = RequestLifecycle::finished(outcome);
        item.push_stage(
            match outcome {
                RequestOutcome::Completed => StageEvent::Completed,
                RequestOutcome::Error => StageEvent::Error,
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

pub fn estimate_context_breakdown(body: &Value) -> ContextBreakdown {
    let messages = body.get("messages").and_then(Value::as_array);
    let mut result = ContextBreakdown {
        context_window_max: body
            .get("model")
            .and_then(Value::as_str)
            .and_then(known_model)
            .map(|(_, window)| window),
        ..Default::default()
    };
    for message in messages.into_iter().flatten() {
        let chars = message.get("content").map(value_chars).unwrap_or(0);
        match message
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user")
        {
            "system" => result.system += chars / 4,
            "assistant" => result.history += chars / 4,
            "tool" => result.results += chars / 4,
            _ => result.input += chars / 4,
        }
    }
    if let Some(tools) = body.get("tools").and_then(Value::as_array) {
        result.tools = tools.iter().map(value_chars).sum::<u64>() / 4;
    }
    result.total = result.system + result.history + result.tools + result.results + result.input;
    result
}
fn value_chars(value: &Value) -> u64 {
    match value {
        Value::String(s) => s.chars().count() as u64,
        Value::Array(a) => a.iter().map(value_chars).sum(),
        Value::Object(o) => o.values().map(value_chars).sum(),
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
