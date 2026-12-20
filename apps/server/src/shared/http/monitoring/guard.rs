use std::time::{Duration, Instant};

use axum::http::StatusCode;
use serde_json::Value;

use crate::db::ExecutionCandidate;

use super::{
    super::monitoring_metadata::{ActiveStage, RequestLifecycle, StageEvent},
    ApiKeyLabel, MonitoringTracker, RequestOutcome, RequestSnapshot, bucket_at,
    estimate_context_breakdown, now_ms,
};

const MAX_JOURNEY_STAGES: usize = 32;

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
        self.update(|item| item.record_stage(ActiveStage::Routing, StageEvent::Routing));
    }

    pub fn attempt(&self, candidate: &ExecutionCandidate) {
        self.update(|item| {
            let provider = item.metadata.set_provider(candidate);
            item.record_stage(
                ActiveStage::Attempt,
                StageEvent::Attempt {
                    provider,
                    warning: None,
                },
            );
        });
    }

    pub fn fallback(&self, status: Option<StatusCode>) {
        self.update(|item| {
            let reason = status.into();
            if let Some(StageEvent::Attempt { warning, .. }) = item.telemetry.stages.last_mut() {
                *warning = Some(reason);
            }
            item.record_stage(ActiveStage::Fallback, StageEvent::Fallback { reason });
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
                stats.ttft_ms =
                    Some(u64::try_from(self.received_at.elapsed().as_millis()).unwrap_or(u64::MAX));
                item.push_stage(StageEvent::FirstToken);
                item.record_stage(ActiveStage::Streaming, StageEvent::Streaming);
            }
        });
    }

    pub fn stream_usage(&self, tokens: u64, generating_for: Option<Duration>) {
        self.update(|item| {
            item.telemetry.output_tokens = Some(tokens);
            item.telemetry.tokens_per_second =
                generating_for.filter(|d| !d.is_zero()).map(|d| (tokens, d));
        });
    }

    fn update(&self, update: impl FnOnce(&mut RequestSnapshot)) {
        if let Some((tracker, id)) = &self.tracked {
            let mut state = tracker.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(item) = state.active.iter_mut().find(|item| item.id == *id) {
                let starting = item.telemetry.response_chunks.is_none();
                update(item);
                if starting && item.telemetry.response_chunks.is_some() {
                    state.buckets.start(bucket_at(now_ms()));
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
            tracker.finish(id, outcome);
        }
    }
}

impl Drop for MonitoringGuard {
    fn drop(&mut self) {
        self.finish(RequestOutcome::Cancelled);
    }
}

impl RequestSnapshot {
    fn push_stage(&mut self, event: StageEvent) {
        // Keep the start and the most recent steps; leave room for the terminal event.
        let stages = &mut self.telemetry.stages;
        if stages.len() == MAX_JOURNEY_STAGES - 1 {
            stages.remove(2);
        }
        stages.push(event);
    }

    fn record_stage(&mut self, stage: ActiveStage, event: StageEvent) {
        self.lifecycle = RequestLifecycle::at(stage);
        self.push_stage(event);
    }
}
