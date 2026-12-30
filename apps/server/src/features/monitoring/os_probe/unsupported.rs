use super::OsHealthProbe;

pub(super) struct UnsupportedProbe;

impl OsHealthProbe for UnsupportedProbe {
    fn sample_rss_bytes(&self) -> Option<u64> {
        None
    }

    fn sample_cpu_time_ns(&self) -> Option<u64> {
        None
    }

    fn sample_network_bytes(&self) -> Option<(u64, u64)> {
        None
    }
}
