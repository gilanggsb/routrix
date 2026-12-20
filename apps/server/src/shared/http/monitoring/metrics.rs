use serde::Serialize;

use super::{RequestOutcome, RequestSnapshot, StageEvent};

/// Overview cards derived strictly from tracked requests.
/// `outputTokensPerSecond` sums the available per-stream rates; streams
/// without reported usage are not counted as zero.
/// `retries` counts tracked fallback transitions on active requests.
/// `providerHealth` reflects observed error/fallback ratios; null when no
/// requests are tracked. `queueDepth` and `rateLimitPercent` remain null
/// because the gateway has no queue or quota-budget counter for them.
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
    pub(super) fn from_requests(active: &[RequestSnapshot], recent: &[RequestSnapshot]) -> Self {
        let mut ttfts = Vec::new();
        let mut output_tokens_per_second = None;
        let mut active_streams = 0;
        let mut fallbacks = 0;
        let mut retries = 0u64;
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
            let req_fallbacks = telemetry
                .stages
                .iter()
                .filter(|stage| matches!(stage.event, StageEvent::Fallback { .. }))
                .count();
            fallbacks += req_fallbacks;
            retries += req_fallbacks as u64;
        }
        ttfts.sort_unstable();
        let median_ttft_ms = (!ttfts.is_empty()).then(|| {
            let lo = ttfts[(ttfts.len() - 1) / 2];
            let hi = ttfts[ttfts.len() / 2];
            (lo as f64 + hi as f64) / 2.0
        });

        let provider_health = compute_provider_health(active, recent, fallbacks);
        Self {
            active_requests: active.len(),
            active_streams,
            median_ttft_ms,
            output_tokens_per_second,
            queue_depth: None,
            retries: (!active.is_empty() || !recent.is_empty()).then_some(retries),
            fallbacks,
            provider_health,
            rate_limit_percent: None,
        }
    }
}

fn compute_provider_health(
    active: &[RequestSnapshot],
    recent: &[RequestSnapshot],
    active_fallbacks: usize,
) -> Option<&'static str> {
    if active.is_empty() && recent.is_empty() {
        return None;
    }
    let recent_errors = recent
        .iter()
        .filter(|r| matches!(r.lifecycle.outcome(), Some(RequestOutcome::Error)))
        .count();
    let error_ratio = if recent.is_empty() {
        0.0
    } else {
        recent_errors as f64 / recent.len() as f64
    };
    if error_ratio >= 0.25 || (!active.is_empty() && active_fallbacks * 2 >= active.len()) {
        Some("degraded")
    } else if active_fallbacks > 0 || recent_errors > 0 {
        Some("warning")
    } else {
        Some("healthy")
    }
}
