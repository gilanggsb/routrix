use serde::Serialize;

use super::{RequestSnapshot, StageEvent};

/// Overview cards for T4. Counts describe tracked requests, not all traffic.
/// `outputTokensPerSecond` sums the available per-stream rates; streams
/// without reported usage are not counted as zero. `fallbacks` counts the
/// fallback transitions retained in the bounded active routing journeys.
/// Null means no observations or no source, never a synthetic zero.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitoringMetrics {
    active_requests: usize,
    active_streams: usize,
    median_ttft_ms: Option<f64>,
    output_tokens_per_second: Option<f64>,
    queue_depth: Option<u64>,
    retries: Option<u64>,
    fallbacks: usize,
    provider_health: Option<&'static str>,
    rate_limit_percent: Option<f64>,
}

impl MonitoringMetrics {
    pub(super) fn from_active(active: &[RequestSnapshot]) -> Self {
        let mut ttfts = Vec::new();
        let mut output_tokens_per_second = None;
        let mut active_streams = 0;
        let mut fallbacks = 0;
        for request in active {
            let telemetry = &request.telemetry;
            if telemetry.response_chunks.is_some() {
                active_streams += 1;
            }
            ttfts.extend(telemetry.ttft_ms);
            if let Some((tokens, elapsed)) = telemetry.tokens_per_second {
                *output_tokens_per_second.get_or_insert(0.0) +=
                    tokens as f64 / elapsed.as_secs_f64();
            }
            fallbacks += telemetry
                .stages
                .iter()
                .filter(|stage| matches!(stage, StageEvent::Fallback { .. }))
                .count();
        }
        ttfts.sort_unstable();
        let median_ttft_ms = (!ttfts.is_empty()).then(|| {
            let lo = ttfts[(ttfts.len() - 1) / 2];
            let hi = ttfts[ttfts.len() / 2];
            (lo as f64 + hi as f64) / 2.0
        });
        Self {
            active_requests: active.len(),
            active_streams,
            median_ttft_ms,
            output_tokens_per_second,
            fallbacks,
            ..Self::default()
        }
    }
}
