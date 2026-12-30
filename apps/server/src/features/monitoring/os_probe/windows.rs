use super::OsHealthProbe;

/// Placeholder probe for Windows until Win32 memory/CPU/network bindings are wired.
pub(super) struct WindowsProbe;

impl OsHealthProbe for WindowsProbe {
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
