use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

/// T4: `null` means unavailable. SSE connections count only this monitoring
/// endpoint; the gateway has no counter for transport connections.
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkHealth {
    pub received: Option<u64>,
    pub transmitted: Option<u64>,
}

const PROBE_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
struct ProbeSample {
    sampled_at: Instant,
    db_size_bytes: Option<u64>,
    rss_bytes: Option<u64>,
}

#[derive(Default)]
pub(crate) struct HealthProbe(Mutex<Option<ProbeSample>>);

impl HealthProbe {
    pub(crate) fn sample(
        &self,
        started: Instant,
        db_path: Option<&Path>,
        sse_count: usize,
    ) -> GatewayHealth {
        let mut cache = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let now = Instant::now();
        let probes = match *cache {
            Some(probes) if now.duration_since(probes.sampled_at) < PROBE_INTERVAL => probes,
            _ => {
                let probes = ProbeSample {
                    sampled_at: now,
                    db_size_bytes: db_path
                        .and_then(|path| fs::metadata(path).ok())
                        .filter(|meta| meta.is_file())
                        .map(|meta| meta.len()),
                    rss_bytes: process_rss(),
                };
                *cache = Some(probes);
                probes
            }
        };
        GatewayHealth {
            uptime_seconds: now.duration_since(started).as_secs(),
            db_size_bytes: probes.db_size_bytes,
            rss_bytes: probes.rss_bytes,
            active_connections: None,
            sse_connections: sse_count,
            cpu_percent: None,
            network: None,
        }
    }
}

#[cfg(target_os = "linux")]
fn process_rss() -> Option<u64> {
    let statm = fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    // SAFETY: sysconf takes an integer selector and requires no pointers.
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let page_size = u64::try_from(page_size).ok().filter(|size| *size > 0)?;
    pages.checked_mul(page_size)
}

#[cfg(target_os = "macos")]
fn process_rss() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v0>::uninit();
    // SAFETY: the output buffer has the layout and size required for V0.
    // Only read the initialized fields after a successful call.
    unsafe {
        let result = libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V0,
            info.as_mut_ptr().cast(),
        );
        (result == 0).then(|| info.assume_init().ri_resident_size)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn process_rss() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_uses_monotonic_uptime_and_marks_unavailable_fields() {
        let health =
            HealthProbe::default().sample(Instant::now() - Duration::from_secs(3), None, 2);
        assert!(health.uptime_seconds >= 3);
        assert_eq!(health.db_size_bytes, None);
        assert_eq!(health.sse_connections, 2);
        assert_eq!(health.active_connections, None);
        assert_eq!(health.cpu_percent, None);
        assert!(health.network.is_none());
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        assert!(health.rss_bytes.is_some_and(|bytes| bytes > 0));
    }
}
