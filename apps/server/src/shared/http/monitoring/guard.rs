use std::time::{Duration, Instant};

use axum::http::StatusCode;
use serde_json::Value;

use crate::db::ExecutionCandidate;

use super::{
    super::monitoring_metadata::{
        ActiveStage, FailureDetail, RequestLifecycle, StageEntry, StageEvent,
    },
    ApiKeyLabel, MonitoringTracker, RequestOutcome, RequestSnapshot, bucket_at,
    estimate_context_breakdown, known_model, now_ms,
};

pub(super) const MAX_JOURNEY_STAGES: usize = 32;

pub struct MonitoringGuard {
    tracked: Option<(MonitoringTracker, u64)>,
    received_at: Instant,
}

impl MonitoringGuard {
    pub(super) fn new(tracked: Option<(MonitoringTracker, u64)>, received_at: Instant) -> Self {
        Self {
            tracked,
            received_at,
        }
    }

    pub fn describe_request(&self, label: &ApiKeyLabel, body: &Value) {
        let Some((tracker, _)) = &self.tracked else {
            return;
        };
        let model = body
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let context = estimate_context_breakdown(body);
        let signal = tracker.record_loop(label, model, body);
        self.update(|item| {
            item.telemetry.context_breakdown = Some(context);
            item.telemetry.agent_loop = Some(signal);
        });
    }

    pub fn routing(&self) {
        let elapsed_ms = self.elapsed_ms();
        self.update(|item| {
            item.record_stage(ActiveStage::Routing, StageEvent::Routing, elapsed_ms)
        });
    }

    pub fn attempt(&self, candidate: &ExecutionCandidate) {
        let elapsed_ms = self.elapsed_ms();
        self.update(|item| {
            let provider = item.metadata.set_provider(candidate);
            item.metadata.set_resolved_model(candidate);
            item.record_stage(
                ActiveStage::Attempt,
                StageEvent::Attempt {
                    provider,
                    warning: None,
                },
                elapsed_ms,
            );
        });
    }

    /// The window belongs to the resolved model, not to the alias the client sent.
    pub fn context_window(&self, upstream_model: &str, synced: Option<u64>) {
        let window = synced.or_else(|| known_model(upstream_model).map(|(_, tokens)| tokens));
        self.update(|item| {
            if let Some(context) = &mut item.telemetry.context_breakdown {
                context.context_window_max = window;
            }
        });
    }

    pub fn fallback(&self, status: Option<StatusCode>) {
        let elapsed_ms = self.elapsed_ms();
        self.update(|item| {
            let reason = status.into();
            if let Some(StageEvent::Attempt { warning, .. }) = item
                .telemetry
                .stages
                .last_mut()
                .map(|entry| &mut entry.event)
            {
                *warning = Some(reason);
            }
            item.record_stage(
                ActiveStage::Fallback,
                StageEvent::Fallback { reason },
                elapsed_ms,
            );
        });
    }

    pub fn response_size(&self, bytes: Option<u64>) {
        if let Some(bytes) = bytes {
            self.update(|item| item.telemetry.response_bytes = Some(bytes));
        }
    }

    pub fn start_stream(&self) {
        self.update(|item| {
            item.telemetry.response_bytes = Some(0);
            item.telemetry.response_chunks = Some(0);
        });
    }

    pub fn stream_progress(&self, bytes: usize, content: bool) {
        let elapsed_ms = self.elapsed_ms();
        self.update(|item| {
            let stats = &mut item.telemetry;
            stats.response_bytes = Some(
                stats
                    .response_bytes
                    .unwrap_or(0)
                    .saturating_add(bytes as u64),
            );
            stats.response_chunks = Some(stats.response_chunks.unwrap_or(0).saturating_add(1));
            if content && stats.ttft_ms.is_none() {
                stats.ttft_ms = Some(elapsed_ms);
                item.push_stage(StageEvent::FirstToken, elapsed_ms);
                item.record_stage(ActiveStage::Streaming, StageEvent::Streaming, elapsed_ms);
            }
        });
    }

    /// Time since the current upstream attempt began. Measuring from the first
    /// content instead would inflate the token rate when the upstream reasons
    /// silently or buffers its answer and sends it in one burst.
    pub fn since_attempt(&self) -> Duration {
        let mut attempted_ms = 0;
        if let Some((tracker, id)) = &self.tracked {
            let state = tracker.lock_state();
            let item = state.active.iter().find(|item| item.id == *id);
            attempted_ms = item
                .and_then(|item| {
                    let mut stages = item.telemetry.stages.iter().rev();
                    stages.find(|entry| matches!(entry.event, StageEvent::Attempt { .. }))
                })
                .map_or(0, |entry| entry.elapsed_ms);
        }
        self.received_at
            .elapsed()
            .saturating_sub(Duration::from_millis(attempted_ms))
    }

    pub fn stream_usage(&self, tokens: u64, generating_for: Option<Duration>) {
        self.update(|item| {
            item.telemetry.output_tokens = Some(tokens);
            item.telemetry.tokens_per_second =
                generating_for.filter(|d| !d.is_zero()).map(|d| (tokens, d));
        });
    }

    /// Details for an error outcome; ignored for any other outcome.
    pub fn failure(&self, status: u16, reason: Option<&str>) {
        self.update(|item| item.telemetry.failure = FailureDetail::new(Some(status), reason));
    }

    fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.received_at.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn update(&self, update: impl FnOnce(&mut RequestSnapshot)) {
        if let Some((tracker, id)) = &self.tracked {
            let mut state = tracker.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(index) = state.active.iter().position(|item| item.id == *id) {
                let item = &mut state.active[index];
                let starting = item.telemetry.response_chunks.is_none();
                update(item);
                if starting && item.telemetry.response_chunks.is_some() {
                    let model_key = item.metadata.model_bucket_key().to_owned();
                    let key = state.buckets.start(bucket_at(now_ms()), &model_key);
                    state.active[index].stream_bucket_key = Some(key);
                }
                drop(state);
                tracker.notify();
            }
        }
    }

    pub fn complete(mut self, outcome: RequestOutcome) {
        self.finish(outcome);
    }

    fn finish(&mut self, outcome: RequestOutcome) {
        if let Some((tracker, id)) = self.tracked.take() {
            tracker.finish(id, outcome, self.elapsed_ms());
        }
    }
}

impl Drop for MonitoringGuard {
    fn drop(&mut self) {
        self.finish(RequestOutcome::Cancelled);
    }
}

impl RequestSnapshot {
    pub(super) fn push_stage(&mut self, event: StageEvent, elapsed_ms: u64) {
        // Keep the start and the most recent steps; leave room for the terminal event.
        let stages = &mut self.telemetry.stages;
        if stages.len() == MAX_JOURNEY_STAGES - 1 {
            stages.remove(2);
        }
        let prev_elapsed_ms = stages.last().map_or(0, |entry| entry.elapsed_ms);
        stages.push(StageEntry::new(event, elapsed_ms, prev_elapsed_ms));
    }

    fn record_stage(&mut self, stage: ActiveStage, event: StageEvent, elapsed_ms: u64) {
        self.lifecycle = RequestLifecycle::at(stage);
        self.push_stage(event, elapsed_ms);
    }
}
