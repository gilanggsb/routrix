use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use super::os_probe::{OsHealthProbe, platform_probe};

pub const MAX_HEALTH_HISTORY: usize = 60;
const MAX_HISTORY_AGE_MS: u64 = 120_000;
const PROBE_INTERVAL: Duration = Duration::from_secs(5);
const HISTORY_INTERVAL: Duration = Duration::from_secs(1);

/// T4/T8: `null` means unavailable on this OS or awaiting a baseline delta sample.
/// SSE connections count only this monitoring endpoint; the gateway has no counter
/// for transport connections.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayHealth {
    pub uptime_seconds: u64,
    pub db_size_bytes: Option<u64>,
    pub rss_bytes: Option<u64>,
    pub active_connections: Option<usize>,
    pub sse_connections: usize,
    pub cpu_percent: Option<f64>,
    pub network: Option<NetworkHealth>,
    pub history: Vec<HealthHistorySample>,
    pub processes: Vec<ComponentHealth>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkHealth {
    pub received: Option<u64>,
    pub transmitted: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HealthHistorySample {
    pub timestamp_ms: u64,
    pub cpu_percent: Option<f64>,
    pub rss_bytes: Option<u64>,
    pub network_bytes_per_sec: Option<f64>,
}

impl HealthHistorySample {
    pub(crate) fn valid_at(&self, now_ms: u64) -> bool {
        now_ms
            .checked_sub(self.timestamp_ms)
            .is_some_and(|age| age < MAX_HISTORY_AGE_MS)
            && self
                .cpu_percent
                .is_none_or(|cpu| (0.0..=100.0).contains(&cpu))
            && self
                .network_bytes_per_sec
                .is_none_or(|rate| rate.is_finite() && rate >= 0.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ComponentHealth {
    pub name: String,
    pub status: String,
}

#[derive(Clone, Copy)]
struct ProbeSample {
    sampled_at: Instant,
    db_size_bytes: Option<u64>,
    rss_bytes: Option<u64>,
}

#[derive(Clone, Copy)]
struct RateBaseline {
    sampled_at: Instant,
    cpu_time_ns: Option<u64>,
    network_bytes: Option<(u64, u64)>,
}

struct HealthState {
    cached_probe: Option<ProbeSample>,
    rate_baseline: Option<RateBaseline>,
    last_cpu_percent: Option<f64>,
    last_network: Option<NetworkHealth>,
    last_history_at: Option<Instant>,
    history: VecDeque<HealthHistorySample>,
}

impl HealthState {
    fn prune_history(&mut self, now_ms: u64) {
        self.history
            .retain(|sample| sample.timestamp_ms > now_ms || sample.valid_at(now_ms));
        let excess = self.history.len().saturating_sub(MAX_HEALTH_HISTORY);
        self.history.drain(..excess);
    }
}

impl Default for HealthState {
    fn default() -> Self {
        Self {
            cached_probe: None,
            rate_baseline: None,
            last_cpu_percent: None,
            last_network: None,
            last_history_at: None,
            history: VecDeque::with_capacity(MAX_HEALTH_HISTORY),
        }
    }
}

pub(crate) struct HealthProbe {
    probe: Box<dyn OsHealthProbe>,
    state: Mutex<HealthState>,
}

impl Default for HealthProbe {
    fn default() -> Self {
        Self::with_probe(platform_probe())
    }
}

impl HealthProbe {
    pub(crate) fn history(&self, now_ms: u64) -> Vec<HealthHistorySample> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.prune_history(now_ms);
        state
            .history
            .iter()
            .filter(|sample| sample.valid_at(now_ms))
            .cloned()
            .collect()
    }

    pub(crate) fn prune_history(&self, now_ms: u64) {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .prune_history(now_ms);
    }

    pub(crate) fn clear_history(&self) {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .history
            .clear();
    }

    pub(crate) fn restore_history(&self, mut history: Vec<HealthHistorySample>, now_ms: u64) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        history.retain(|sample| sample.valid_at(now_ms));
        history.extend(state.history.drain(..));
        history.sort_by_key(|sample| sample.timestamp_ms);
        state.history = history.into();
        state.prune_history(now_ms);
    }

    pub(crate) fn with_probe(probe: Box<dyn OsHealthProbe>) -> Self {
        Self {
            probe,
            state: Mutex::new(HealthState::default()),
        }
    }

    /// Capture an initial CPU/network baseline at server startup so the first
    /// dashboard snapshot taken >= 1s after boot already reports real rates.
    pub(crate) fn prime_baseline(&self) {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.rate_baseline.is_some() {
            return;
        }
        state.rate_baseline = Some(RateBaseline {
            sampled_at: now,
            cpu_time_ns: self.probe.sample_cpu_time_ns(),
            network_bytes: self.probe.sample_network_bytes(),
        });
    }

    pub(crate) fn sample(
        &self,
        started: Instant,
        db_path: Option<&Path>,
        sse_count: usize,
        active_connections: Option<usize>,
    ) -> GatewayHealth {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let probes = match state.cached_probe {
            Some(probes) if now.duration_since(probes.sampled_at) < PROBE_INTERVAL => probes,
            _ => {
                let probes = ProbeSample {
                    sampled_at: now,
                    db_size_bytes: db_path
                        .and_then(|path| fs::metadata(path).ok())
                        .filter(|meta| meta.is_file())
                        .map(|meta| meta.len()),
                    rss_bytes: self.probe.sample_rss_bytes(),
                };
                state.cached_probe = Some(probes);
                probes
            }
        };

        let should_sample_history = state
            .last_history_at
            .is_none_or(|prev| now.duration_since(prev) >= HISTORY_INTERVAL);
        if should_sample_history {
            self.record_history_sample(&mut state, now, probes.rss_bytes);
        }

        let observed_ms = now_ms();
        state
            .history
            .retain(|sample| sample.timestamp_ms <= observed_ms);
        state.prune_history(observed_ms);

        let processes = vec![
            ComponentHealth {
                name: "http-server".into(),
                status: "running".into(),
            },
            ComponentHealth {
                name: "monitoring-collector".into(),
                status: "running".into(),
            },
            ComponentHealth {
                name: "sqlite-db".into(),
                status: if db_path.is_some() {
                    "running"
                } else {
                    "unavailable"
                }
                .into(),
            },
        ];

        GatewayHealth {
            uptime_seconds: now.duration_since(started).as_secs(),
            db_size_bytes: probes.db_size_bytes,
            rss_bytes: probes.rss_bytes,
            active_connections,
            sse_connections: sse_count,
            cpu_percent: state.last_cpu_percent,
            network: state.last_network.clone(),
            history: state.history.iter().cloned().collect(),
            processes,
        }
    }

    fn record_history_sample(&self, state: &mut HealthState, now: Instant, rss_bytes: Option<u64>) {
        let cpu_time_ns = self.probe.sample_cpu_time_ns();
        let network_bytes = self.probe.sample_network_bytes();
        let logical_cpus = self.probe.logical_cpu_count().unwrap_or(1).max(1) as f64;

        let (cpu_percent, network) = match state.rate_baseline {
            Some(prev) => {
                let elapsed_secs = now.duration_since(prev.sampled_at).as_secs_f64();
                let cpu = match (prev.cpu_time_ns, cpu_time_ns) {
                    (Some(old), Some(new)) if new >= old && elapsed_secs > 0.0 => {
                        let raw = ((new - old) as f64 / (elapsed_secs * 1_000_000_000.0))
                            * (100.0 / logical_cpus);
                        Some((raw.clamp(0.0, 100.0) * 10.0).round() / 10.0)
                    }
                    _ => None,
                };
                let net = match (prev.network_bytes, network_bytes) {
                    (Some((old_rx, old_tx)), Some((new_rx, new_tx)))
                        if new_rx >= old_rx && new_tx >= old_tx && elapsed_secs > 0.0 =>
                    {
                        Some(NetworkHealth {
                            received: Some(((new_rx - old_rx) as f64 / elapsed_secs) as u64),
                            transmitted: Some(((new_tx - old_tx) as f64 / elapsed_secs) as u64),
                        })
                    }
                    _ => None,
                };
                (cpu, net)
            }
            None => (None, None),
        };

        state.rate_baseline = Some(RateBaseline {
            sampled_at: now,
            cpu_time_ns,
            network_bytes,
        });
        state.last_cpu_percent = cpu_percent;
        state.last_network = network.clone();
        state.last_history_at = Some(now);

        let network_bytes_per_sec = network
            .as_ref()
            .and_then(|n| Some(n.received? as f64 + n.transmitted? as f64));

        state.history.push_back(HealthHistorySample {
            timestamp_ms: now_ms(),
            cpu_percent,
            rss_bytes,
            network_bytes_per_sec,
        });
        while state.history.len() > MAX_HEALTH_HISTORY {
            state.history.pop_front();
        }
    }
}

fn now_ms() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct FakeProbe {
        rss: Option<u64>,
        cpu_ns: AtomicU64,
        rx: AtomicU64,
        tx: AtomicU64,
        cpus: u64,
        has_counters: bool,
    }

    impl OsHealthProbe for FakeProbe {
        fn sample_rss_bytes(&self) -> Option<u64> {
            self.rss
        }
        fn sample_cpu_time_ns(&self) -> Option<u64> {
            self.has_counters
                .then(|| self.cpu_ns.load(Ordering::Relaxed))
        }
        fn sample_network_bytes(&self) -> Option<(u64, u64)> {
            self.has_counters.then(|| {
                (
                    self.rx.load(Ordering::Relaxed),
                    self.tx.load(Ordering::Relaxed),
                )
            })
        }
        fn logical_cpu_count(&self) -> Option<u64> {
            Some(self.cpus)
        }
    }

    #[test]
    fn health_uses_monotonic_uptime_and_marks_unavailable_fields() {
        let probe = HealthProbe::with_probe(Box::new(FakeProbe {
            rss: None,
            cpu_ns: AtomicU64::new(0),
            rx: AtomicU64::new(0),
            tx: AtomicU64::new(0),
            cpus: 2,
            has_counters: false,
        }));
        let health = probe.sample(Instant::now() - Duration::from_secs(3), None, 2, None);
        assert!(health.uptime_seconds >= 3);
        assert_eq!(health.db_size_bytes, None);
        assert_eq!(health.sse_connections, 2);
        assert_eq!(health.active_connections, None);
        assert_eq!(health.cpu_percent, None);
        assert!(health.network.is_none());
        assert_eq!(health.history.len(), 1);
        assert_eq!(health.processes[2].name, "sqlite-db");
        assert_eq!(health.processes[2].status, "unavailable");
    }

    #[test]
    fn delta_cpu_and_network_compute_from_baseline() {
        let probe = HealthProbe::with_probe(Box::new(FakeProbe {
            rss: Some(4096),
            cpu_ns: AtomicU64::new(1_000_000_000),
            rx: AtomicU64::new(1000),
            tx: AtomicU64::new(2000),
            cpus: 2,
            has_counters: true,
        }));
        let mut state = HealthState::default();
        let t0 = Instant::now() - Duration::from_secs(2);
        probe.record_history_sample(&mut state, t0, Some(4096));
        assert_eq!(state.last_cpu_percent, None);
        assert!(state.last_network.is_none());

        state.rate_baseline = Some(RateBaseline {
            sampled_at: t0,
            cpu_time_ns: Some(0),
            network_bytes: Some((0, 0)),
        });
        let t1 = t0 + Duration::from_secs(2);
        probe.record_history_sample(&mut state, t1, Some(4096));
        // 1s CPU over 2s wall across 2 logical CPUs = 25%.
        assert_eq!(state.last_cpu_percent, Some(25.0));
        assert_eq!(state.last_network.as_ref().unwrap().received, Some(500));
        assert_eq!(state.last_network.as_ref().unwrap().transmitted, Some(1000));
        assert_eq!(state.history.len(), 2);
    }

    #[test]
    fn platform_probe_reports_positive_rss_on_supported_os() {
        let health = HealthProbe::default().sample(
            Instant::now() - Duration::from_secs(1),
            None,
            1,
            Some(4),
        );
        assert_eq!(health.active_connections, Some(4));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        assert!(health.rss_bytes.is_some_and(|bytes| bytes > 0));
    }

    #[test]
    fn platform_probe_reads_network_counters_on_linux_and_macos() {
        let probe = platform_probe();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        assert!(probe.sample_network_bytes().is_some());
    }
}
