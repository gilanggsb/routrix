use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::features::monitoring::{
    HealthProbe,
    health::{HealthHistorySample, MAX_HEALTH_HISTORY},
};

use super::{
    super::{
        monitoring_loop::LoopSignal,
        monitoring_metadata::{
            FailureDetail, FallbackReason, bounded_display_text, safe_model_display_name,
        },
    },
    ContextBreakdown, MAX_LOOP_FINGERPRINTS, MAX_RECENT_REQUESTS, MonitoringRequest,
    MonitoringTracker, RequestLifecycle, RequestOutcome, RequestSnapshot, RequestTelemetry,
    StageEntry, StageEvent, bucket_at,
    buckets::BucketHistory,
    guard::MAX_JOURNEY_STAGES,
    recent_at,
};

pub(crate) const MAX_CHECKPOINT_BYTES: usize = 1_048_576;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MonitoringCheckpointV1 {
    version: u8,
    saved_at_ms: u64,
    recent: Vec<SavedRecent>,
    buckets: BucketHistory,
    health: Vec<HealthHistorySample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedRecent {
    model: Option<String>,
    completed_at_ms: u64,
    outcome: RequestOutcome,
    stages: Vec<SavedStage>,
    loop_repeats: Option<u32>,
    // Optional so that rows saved before these fields existed still load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_key_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ttft_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generation_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    response_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    response_chunks: Option<u64>,
    /// Header and body bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    request_bytes: Option<(usize, usize)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context_breakdown: Option<ContextBreakdown>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedStage {
    event: SavedEvent,
    elapsed_ms: u64,
    delta_ms: u64,
    /// Attempt stages only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
}

// Display names are kept, but raw keys and free-form notes never belong on disk.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum SavedEvent {
    Received,
    Routing,
    Attempt(Option<FallbackReason>),
    Fallback(FallbackReason),
    FirstToken,
    Streaming,
    Completed,
    Error,
    Cancelled,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CheckpointError {
    Oversize,
    Invalid,
    UnsupportedVersion,
}

impl MonitoringCheckpointV1 {
    pub(crate) fn capture(
        tracker: &MonitoringTracker,
        health: &HealthProbe,
        now_ms: u64,
        ttl_ms: u64,
    ) -> Self {
        let (recent, buckets) = {
            let mut state = tracker.lock_state();
            state.prune_recent(now_ms, ttl_ms);
            (
                state
                    .recent
                    .iter()
                    .filter(|row| row.completed_at_ms.is_some_and(|ms| ms <= now_ms))
                    .cloned()
                    .collect::<Vec<_>>(),
                state.buckets.history(bucket_at(now_ms.into())),
            )
        };
        let mut recent: Vec<_> = recent.iter().filter_map(SavedRecent::project).collect();
        recent.sort_by_key(|row| row.completed_at_ms);
        Self {
            version: 1,
            saved_at_ms: now_ms,
            recent,
            buckets,
            health: health.history(now_ms),
        }
    }

    pub(crate) fn saved_at_ms(&self) -> u64 {
        self.saved_at_ms
    }

    pub(crate) fn prune_recent(&mut self, now_ms: u64, ttl_ms: u64) -> bool {
        let before = self.recent.len();
        self.recent
            .retain(|row| recent_at(row.completed_at_ms, now_ms, ttl_ms));
        self.recent.len() != before
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.recent.is_empty()
            && self.health.is_empty()
            && self.buckets.observations().next().is_none()
    }

    pub(crate) fn same_history(&self, other: &Self) -> bool {
        self.recent == other.recent
            && self.health == other.health
            && self.buckets.observations().eq(other.buckets.observations())
            && self
                .buckets
                .models
                .iter()
                .map(|s| &s.model)
                .chain(other.buckets.models.iter().map(|s| &s.model))
                .all(|model| {
                    self.buckets
                        .model_observations(model)
                        .eq(other.buckets.model_observations(model))
                })
    }

    pub(crate) fn encode(self) -> Result<String, CheckpointError> {
        self.encode_bounded(MAX_CHECKPOINT_BYTES)
    }

    fn encode_bounded(mut self, limit: usize) -> Result<String, CheckpointError> {
        self.validate()?;
        let original = json(&self)?;
        if original.len() <= limit {
            return Ok(original);
        }
        let mut excess = original.len() - limit;
        drop(original);
        trim_rows(&mut self.recent, &mut excess)?;
        trim_rows(&mut self.health, &mut excess)?;
        self.buckets.trim_bytes(&mut excess);
        let encoded = json(&self)?;
        (encoded.len() <= limit)
            .then_some(encoded)
            .ok_or(CheckpointError::Oversize)
    }

    pub(crate) fn decode(text: &str) -> Result<Self, CheckpointError> {
        if text.len() > MAX_CHECKPOINT_BYTES {
            return Err(CheckpointError::Oversize);
        }
        let saved: Self = serde_json::from_str(text).map_err(|_| CheckpointError::Invalid)?;
        saved.validate()?;
        Ok(saved)
    }

    fn validate(&self) -> Result<(), CheckpointError> {
        if self.version != 1 {
            return Err(CheckpointError::UnsupportedVersion);
        }
        let valid = self.recent.len() <= MAX_RECENT_REQUESTS
            && self.recent.is_sorted_by_key(|row| row.completed_at_ms)
            && self.recent.iter().all(|row| row.valid(self.saved_at_ms))
            && self.buckets.valid(bucket_at(self.saved_at_ms.into()))
            && self.health.len() <= MAX_HEALTH_HISTORY
            && self.health.is_sorted_by_key(|sample| sample.timestamp_ms)
            && self
                .health
                .iter()
                .all(|sample| sample.valid_at(self.saved_at_ms));
        valid.then_some(()).ok_or(CheckpointError::Invalid)
    }

    pub(crate) fn restore(
        self,
        tracker: &MonitoringTracker,
        health: &HealthProbe,
        now_ms: u64,
        ttl_ms: u64,
    ) {
        let rows = self
            .recent
            .into_iter()
            .filter(|row| recent_at(row.completed_at_ms, now_ms, ttl_ms))
            .map(SavedRecent::restore);
        let rows: Vec<_> = rows.collect();
        {
            let mut state = tracker.lock_state();
            state.recent_ttl_ms = Some(ttl_ms);
            state.prune_recent(now_ms, ttl_ms);
            for mut row in rows.into_iter().rev() {
                row.id = state.allocate_id();
                state.recent.push_front(row);
            }
            state
                .recent
                .make_contiguous()
                .sort_by_key(|row| row.completed_at_ms);
            let excess = state.recent.len().saturating_sub(MAX_RECENT_REQUESTS);
            state.recent.drain(..excess);
            state.buckets.restore(
                self.buckets,
                bucket_at(now_ms.into()),
                self.saved_at_ms > now_ms,
            );
        }
        health.restore_history(self.health, now_ms);
    }
}

impl SavedRecent {
    fn project(row: &RequestSnapshot) -> Option<Self> {
        let failure = match row.telemetry.stages.last().map(|stage| &stage.event) {
            Some(&StageEvent::Error(failure)) => failure,
            _ => FailureDetail::default(),
        };
        Some(Self {
            model: row.metadata.model().map(str::to_owned),
            completed_at_ms: row.completed_at_ms?,
            outcome: row.lifecycle.outcome()?,
            stages: row
                .telemetry
                .stages
                .iter()
                .map(SavedStage::project)
                .collect(),
            loop_repeats: row
                .telemetry
                .agent_loop
                .as_ref()
                .map(|signal| signal.repeats)
                .filter(|&repeats| valid_repeats(repeats)),
            status: failure.status,
            reason: failure.reason.map(str::to_owned),
            provider: row.metadata.provider().map(str::to_owned),
            api_key_label: row.metadata.api_key_label().map(str::to_owned),
            client: row.metadata.client().map(str::to_owned),
            ttft_ms: row.telemetry.ttft_ms,
            output_tokens: row.telemetry.output_tokens,
            generation_ms: row
                .telemetry
                .tokens_per_second
                .and_then(|(_, elapsed)| u64::try_from(elapsed.as_millis()).ok()),
            response_bytes: row.telemetry.response_bytes,
            response_chunks: row.telemetry.response_chunks,
            request_bytes: row.metadata.request_sizes(),
            context_breakdown: row.telemetry.context_breakdown.clone(),
        })
    }

    fn valid(&self, saved_at_ms: u64) -> bool {
        self.completed_at_ms <= saved_at_ms
            && self
                .model
                .as_deref()
                .is_none_or(|model| safe_model_display_name(model).as_deref() == Some(model))
            && self.loop_repeats.is_none_or(valid_repeats)
            && self.stages.len() <= MAX_JOURNEY_STAGES
            && self.stages.first().is_some_and(|s| {
                matches!(s.event, SavedEvent::Received) && s.elapsed_ms == 0 && s.delta_ms == 0
            })
            && self.stages.last().and_then(|s| s.event.outcome()) == Some(self.outcome)
            && self.stages[..self.stages.len() - 1]
                .iter()
                .all(|s| s.event.outcome().is_none() && s.event.valid())
            && self.stages.windows(2).all(|pair| {
                pair[1]
                    .elapsed_ms
                    .checked_sub(pair[0].elapsed_ms)
                    .is_some_and(|span| pair[1].delta_ms <= span)
            })
    }

    fn restore(self) -> RequestSnapshot {
        let failure = FailureDetail::new(self.status, self.reason.as_deref());
        let elapsed_ms = self.stages.last().map_or(0, |stage| stage.elapsed_ms);
        let mut stages: Vec<_> = self.stages.into_iter().map(SavedStage::restore).collect();
        if let Some(StageEvent::Error(detail)) = stages.last_mut().map(|stage| &mut stage.event) {
            *detail = failure;
        }
        let mut metadata = MonitoringRequest::from_saved_names(
            self.model.as_deref(),
            self.provider.as_deref(),
            self.api_key_label.as_deref(),
        );
        if let Some(sizes) = self.request_bytes {
            metadata = metadata.with_saved_ingress(self.client.as_deref(), sizes);
        }
        let generating_for = self.generation_ms.filter(|&ms| ms > 0);
        RequestSnapshot {
            id: 0,
            started_at_ms: self.completed_at_ms.saturating_sub(elapsed_ms),
            completed_at_ms: Some(self.completed_at_ms),
            stream_bucket_key: None,
            restored: true,
            metadata,
            lifecycle: RequestLifecycle::finished(self.outcome),
            telemetry: RequestTelemetry {
                stages,
                agent_loop: self.loop_repeats.map(summarize_loop),
                ttft_ms: self.ttft_ms,
                output_tokens: self.output_tokens,
                tokens_per_second: self
                    .output_tokens
                    .zip(generating_for.map(Duration::from_millis)),
                response_bytes: self.response_bytes,
                response_chunks: self.response_chunks,
                context_breakdown: self.context_breakdown,
                ..Default::default()
            },
        }
    }
}

impl SavedStage {
    fn project(stage: &StageEntry) -> Self {
        let event = match stage.event {
            StageEvent::Received => SavedEvent::Received,
            StageEvent::Routing => SavedEvent::Routing,
            StageEvent::Attempt { warning, .. } => SavedEvent::Attempt(warning),
            StageEvent::Fallback { reason } => SavedEvent::Fallback(reason),
            StageEvent::FirstToken => SavedEvent::FirstToken,
            StageEvent::Streaming => SavedEvent::Streaming,
            StageEvent::Completed => SavedEvent::Completed,
            StageEvent::Error(_) => SavedEvent::Error,
            StageEvent::Cancelled => SavedEvent::Cancelled,
        };
        Self {
            event,
            elapsed_ms: stage.elapsed_ms,
            delta_ms: stage.delta_ms,
            provider: match &stage.event {
                StageEvent::Attempt { provider, .. } => provider.clone(),
                _ => None,
            },
        }
    }

    fn restore(self) -> StageEntry {
        let event = match self.event {
            SavedEvent::Received => StageEvent::Received,
            SavedEvent::Routing => StageEvent::Routing,
            SavedEvent::Attempt(warning) => StageEvent::Attempt {
                provider: self.provider.as_deref().and_then(bounded_display_text),
                warning,
            },
            SavedEvent::Fallback(reason) => StageEvent::Fallback { reason },
            SavedEvent::FirstToken => StageEvent::FirstToken,
            SavedEvent::Streaming => StageEvent::Streaming,
            SavedEvent::Completed => StageEvent::Completed,
            SavedEvent::Error => StageEvent::Error(FailureDetail::default()),
            SavedEvent::Cancelled => StageEvent::Cancelled,
        };
        StageEntry {
            event,
            elapsed_ms: self.elapsed_ms,
            delta_ms: self.delta_ms,
        }
    }
}

impl SavedEvent {
    fn outcome(self) -> Option<RequestOutcome> {
        Some(match self {
            Self::Completed => RequestOutcome::Completed,
            Self::Error => RequestOutcome::Error,
            Self::Cancelled => RequestOutcome::Cancelled,
            _ => return None,
        })
    }

    fn valid(self) -> bool {
        match self {
            Self::Attempt(Some(reason)) | Self::Fallback(reason) => reason.valid(),
            _ => true,
        }
    }
}

fn valid_repeats(repeats: u32) -> bool {
    (1..=MAX_LOOP_FINGERPRINTS as u32 + 1).contains(&repeats)
}

fn summarize_loop(repeats: u32) -> LoopSignal {
    let (level, note) = match repeats {
        1 => ("normal", "No repeated agent request detected"),
        2 => ("warn", "Agent request repeated"),
        _ => ("danger", "Repeated agent request detected"),
    };
    LoopSignal {
        level: level.into(),
        repeats,
        note: note.into(),
    }
}

fn json(value: &impl Serialize) -> Result<String, CheckpointError> {
    serde_json::to_string(value).map_err(|_| CheckpointError::Invalid)
}

fn trim_rows<T: Serialize>(rows: &mut Vec<T>, excess: &mut usize) -> Result<(), CheckpointError> {
    let remove = rows.len();
    let mut count = 0;
    while *excess > 0 && count < remove {
        let comma = usize::from(count + 1 < remove);
        *excess = excess.saturating_sub(json(&rows[count])?.len() + comma);
        count += 1;
    }
    rows.drain(..count);
    Ok(())
}

#[cfg(test)]
#[path = "checkpoint_tests.rs"]
mod tests;
