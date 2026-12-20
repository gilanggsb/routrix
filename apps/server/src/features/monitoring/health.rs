use serde::{Deserialize, Serialize};
use std::{fs, path::Path, time::Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayHealth {
    #[serde(rename = "uptimeSeconds")]
    pub uptime_seconds: u64,
    #[serde(rename = "dbSizeBytes")]
    pub db_size_bytes: Option<u64>,
    #[serde(rename = "rssBytes")]
    pub rss_bytes: Option<u64>,
    #[serde(rename = "activeConnections")]
    pub active_connections: usize,
    #[serde(rename = "sseConnections")]
    pub sse_connections: usize,
    pub network: Option<NetworkHealth>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkHealth {
    pub received: Option<u64>,
    pub transmitted: Option<u64>,
}

pub fn sample_gateway_health(
    started: Instant,
    db_path: Option<&Path>,
    active_count: usize,
    sse_count: usize,
) -> GatewayHealth {
    GatewayHealth {
        uptime_seconds: started.elapsed().as_secs(),
        db_size_bytes: db_path
            .and_then(|path| fs::metadata(path).ok())
            .map(|meta| meta.len()),
        rss_bytes: process_rss(),
        active_connections: active_count,
        sse_connections: sse_count,
        network: None,
    }
}

#[cfg(target_os = "linux")]
fn process_rss() -> Option<u64> {
    fs::read_to_string("/proc/self/statm")
        .ok()?
        .split_whitespace()
        .nth(1)?
        .parse::<u64>()
        .ok()
        .map(|pages| pages * 4096)
}
#[cfg(not(target_os = "linux"))]
fn process_rss() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn health_probes_are_graceful() {
        let health = sample_gateway_health(Instant::now(), Some(Path::new("/missing")), 2, 3);
        assert!(health.uptime_seconds < 2);
        assert_eq!(health.db_size_bytes, None);
        assert_eq!(health.active_connections, 2);
    }
}
