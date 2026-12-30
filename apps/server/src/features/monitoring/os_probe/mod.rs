//! Cross-platform OS resource probes with no external crates.
//! Platforms or metrics without a safe probe return `None` instead of fake data.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod unsupported;
#[cfg(target_os = "windows")]
mod windows;

pub(crate) trait OsHealthProbe: Send + Sync {
    /// Process resident set size in bytes.
    fn sample_rss_bytes(&self) -> Option<u64>;

    /// Cumulative monotonic process CPU time (user + system) in nanoseconds.
    fn sample_cpu_time_ns(&self) -> Option<u64>;

    /// Cumulative network bytes `(received, transmitted)` across non-loopback interfaces.
    fn sample_network_bytes(&self) -> Option<(u64, u64)>;

    /// Logical CPU count used to normalize multi-core process CPU time into 0..=100%.
    fn logical_cpu_count(&self) -> Option<u64> {
        std::thread::available_parallelism()
            .ok()
            .map(|count| count.get() as u64)
            .filter(|count| *count > 0)
    }
}

pub(crate) fn platform_probe() -> Box<dyn OsHealthProbe> {
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxProbe)
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacOsProbe)
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsProbe)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        Box::new(unsupported::UnsupportedProbe)
    }
}
