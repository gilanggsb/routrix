//! RSS of this process, sampled by a background thread.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// Resident set size of this process in MB.
pub fn current_mb() -> f64 {
    kb_now() as f64 / 1024.0
}

#[cfg(target_os = "linux")]
fn kb_now() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn kb_now() -> u64 {
    std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok()?.trim().parse().ok())
        .unwrap_or(0)
}

/// Physical footprint (what Activity Monitor shows, includes compressed pages) in MB.
/// 0 where it is not available.
#[cfg(target_os = "macos")]
pub fn footprint_mb() -> f64 {
    #[repr(C)]
    struct TaskVmInfo {
        head: [u64; 18],
        phys_footprint: u64,
        tail: [u64; 40],
    }
    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_info(task: u32, flavor: u32, info: *mut TaskVmInfo, count: *mut u32) -> i32;
    }
    const TASK_VM_INFO: u32 = 22;
    // SAFETY: all fields are plain integers, zero is valid.
    let mut info: TaskVmInfo = unsafe { std::mem::zeroed() };
    let mut count = (std::mem::size_of::<TaskVmInfo>() / 4) as u32;
    // SAFETY: plain Mach call with a zeroed, large enough buffer; the kernel fills at most `count` words.
    let status = unsafe { task_info(mach_task_self_, TASK_VM_INFO, &mut info, &mut count) };
    if status == 0 {
        info.phys_footprint as f64 / (1024.0 * 1024.0)
    } else {
        0.0
    }
}

#[cfg(not(target_os = "macos"))]
pub fn footprint_mb() -> f64 {
    0.0
}

/// Samples the RSS every 50 ms until `finish`.
pub struct Sampler {
    stop: Arc<AtomicBool>,
    peak_kb: Arc<AtomicU64>,
    peak_fp: Arc<AtomicU64>,
    handle: JoinHandle<()>,
}

impl Sampler {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let peak_kb = Arc::new(AtomicU64::new(0));
        let peak_fp = Arc::new(AtomicU64::new(0));
        let (s, p, f) = (stop.clone(), peak_kb.clone(), peak_fp.clone());
        let handle = thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                p.fetch_max(kb_now(), Ordering::Relaxed);
                f.fetch_max((footprint_mb() * 1024.0) as u64, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(50));
            }
        });
        Self {
            stop,
            peak_kb,
            peak_fp,
            handle,
        }
    }

    /// Peak RSS and peak footprint in MB.
    pub fn finish(self) -> (f64, f64) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.handle.join();
        (
            self.peak_kb.load(Ordering::Relaxed) as f64 / 1024.0,
            self.peak_fp.load(Ordering::Relaxed) as f64 / 1024.0,
        )
    }
}
