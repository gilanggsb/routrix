use std::fs;

use super::OsHealthProbe;

pub(super) struct LinuxProbe;

impl OsHealthProbe for LinuxProbe {
    fn sample_rss_bytes(&self) -> Option<u64> {
        let statm = fs::read_to_string("/proc/self/statm").ok()?;
        let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
        // SAFETY: sysconf takes an integer selector and requires no pointers.
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let page_size = u64::try_from(page_size).ok().filter(|size| *size > 0)?;
        pages.checked_mul(page_size)
    }

    fn sample_cpu_time_ns(&self) -> Option<u64> {
        let stat = fs::read_to_string("/proc/self/stat").ok()?;
        // Process comm can contain spaces or parentheses, so parse after the last ')'.
        let after_comm = stat.rsplit_once(')')?.1;
        let fields: Vec<&str> = after_comm.split_whitespace().collect();
        // Field indices after state (index 0): utime=11, stime=12.
        let utime: u64 = fields.get(11)?.parse().ok()?;
        let stime: u64 = fields.get(12)?.parse().ok()?;
        // SAFETY: sysconf takes an integer selector and requires no pointers.
        let ticks_per_sec = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let ticks_per_sec = u64::try_from(ticks_per_sec).ok().filter(|hz| *hz > 0)?;
        let total_ticks = utime.checked_add(stime)?;
        u64::try_from(u128::from(total_ticks) * 1_000_000_000 / u128::from(ticks_per_sec)).ok()
    }

    fn sample_network_bytes(&self) -> Option<(u64, u64)> {
        let content = fs::read_to_string("/proc/self/net/dev").ok()?;
        let mut rx_total = 0u64;
        let mut tx_total = 0u64;
        let mut found = false;
        for line in content.lines().skip(2) {
            let Some((iface, stats)) = line.split_once(':') else {
                continue;
            };
            if iface.trim() == "lo" {
                continue;
            }
            let cols: Vec<&str> = stats.split_whitespace().collect();
            let (Some(rx), Some(tx)) = (
                cols.first().and_then(|v| v.parse::<u64>().ok()),
                cols.get(8).and_then(|v| v.parse::<u64>().ok()),
            ) else {
                continue;
            };
            rx_total = rx_total.saturating_add(rx);
            tx_total = tx_total.saturating_add(tx);
            found = true;
        }
        found.then_some((rx_total, tx_total))
    }
}
