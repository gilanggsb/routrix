//! Returns freed heap memory to the operating system once gateway traffic goes
//! quiet. Request bodies and stream buffers are freed after each request, but
//! glibc keeps the pages, so RSS stays near the last peak without a trim.

use std::{
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use crate::shared::{
    alloc::release_free_memory,
    console_log::{LogEntry, console_log},
    http::UsageLiveTracker,
};

use super::os_probe::platform_probe;

const CHECK_INTERVAL: Duration = Duration::from_secs(30);
const QUIET_PERIOD: Duration = Duration::from_secs(30);
/// Under constant traffic the heap is trimmed at most this often, because a
/// trim holds the arena locks while it runs.
const MAX_BUSY_PERIOD: Duration = Duration::from_secs(10 * 60);
/// Smaller gains are not logged, so light traffic does not push request
/// entries out of the bounded console log.
const MIN_LOGGED_BYTES: u64 = 1024 * 1024;

/// Traffic seen since the last trim.
struct Untrimmed {
    since: Instant,
    last_busy: Instant,
}

#[derive(Default)]
struct TrimPolicy {
    seen_started: u64,
    untrimmed: Option<Untrimmed>,
}

impl TrimPolicy {
    /// `started` counts all upstream attempts so far, `active` those running now.
    /// A `true` result assumes that the caller trims.
    fn should_trim(&mut self, now: Instant, started: u64, active: usize) -> bool {
        if active > 0 || started != self.seen_started {
            self.seen_started = started;
            self.untrimmed
                .get_or_insert(Untrimmed {
                    since: now,
                    last_busy: now,
                })
                .last_busy = now;
        }
        let due = self.untrimmed.as_ref().is_some_and(|traffic| {
            now.duration_since(traffic.last_busy) >= QUIET_PERIOD
                || now.duration_since(traffic.since) >= MAX_BUSY_PERIOD
        });
        if due {
            self.untrimmed = None;
        }
        due
    }
}

/// Starts the trim task where `malloc_trim` exists (Linux with glibc). The task
/// ends when the tracker is dropped, so an in-process restart leaves no copy.
pub(crate) fn spawn_idle_trim(tracker: &Arc<UsageLiveTracker>) {
    if cfg!(all(target_os = "linux", target_env = "gnu")) {
        tokio::spawn(run(Arc::downgrade(tracker), CHECK_INTERVAL));
    }
}

async fn run(tracker: Weak<UsageLiveTracker>, check_interval: Duration) {
    let mut policy = TrimPolicy::default();
    let mut first_trim = true;
    loop {
        tokio::time::sleep(check_interval).await;
        let Some((started, active)) = tracker.upgrade().map(|tracker| tracker.activity()) else {
            return;
        };
        if policy.should_trim(Instant::now(), started, active) {
            trim_and_log(first_trim).await;
            first_trim = false;
        }
    }
}

async fn trim_and_log(always_log: bool) {
    let probe = platform_probe();
    let before = probe.sample_rss_bytes();
    let started = Instant::now();
    release_free_memory().await;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let after = probe.sample_rss_bytes();
    if always_log || is_worth_logging(before, after) {
        console_log().push_stderr(
            LogEntry::info("memory", trim_message(before, after, elapsed_ms))
                .duration_ms(elapsed_ms),
        );
    }
}

fn is_worth_logging(before: Option<u64>, after: Option<u64>) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => before.saturating_sub(after) >= MIN_LOGGED_BYTES,
        _ => false,
    }
}

fn trim_message(before: Option<u64>, after: Option<u64>, elapsed_ms: u64) -> String {
    match (before, after) {
        (Some(before), Some(after)) => format!(
            "heap trim: RSS {} MiB -> {} MiB in {elapsed_ms} ms",
            before / 1024 / 1024,
            after / 1024 / 1024
        ),
        _ => format!("heap trim done in {elapsed_ms} ms, RSS unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = CHECK_INTERVAL;

    #[test]
    fn trims_once_after_quiet_period() {
        let start = Instant::now();
        let mut policy = TrimPolicy::default();
        assert!(!policy.should_trim(start, 0, 0), "no traffic yet");
        assert!(!policy.should_trim(start + TICK, 3, 0), "just seen");
        assert!(policy.should_trim(start + TICK * 2, 3, 0));
        assert!(!policy.should_trim(start + TICK * 3, 3, 0), "nothing new");
        assert!(!policy.should_trim(start + TICK * 100, 3, 0), "nothing new");
        assert!(!policy.should_trim(start + TICK * 101, 4, 0));
        assert!(policy.should_trim(start + TICK * 102, 4, 0));
    }

    #[test]
    fn waits_while_active_or_recent() {
        let start = Instant::now();
        let mut policy = TrimPolicy::default();
        assert!(!policy.should_trim(start, 1, 1));
        assert!(
            !policy.should_trim(start + TICK * 2, 1, 1),
            "still streaming"
        );
        let almost = QUIET_PERIOD - Duration::from_secs(1);
        assert!(!policy.should_trim(start + TICK * 2 + almost, 1, 0));
        assert!(policy.should_trim(start + TICK * 2 + QUIET_PERIOD, 1, 0));
    }

    #[test]
    fn trims_under_constant_traffic() {
        let start = Instant::now();
        let mut policy = TrimPolicy::default();
        let trims: Vec<u32> = (0..=60)
            .filter(|tick| policy.should_trim(start + TICK * *tick, u64::from(*tick) + 1, 1))
            .collect();
        assert_eq!(trims, [20, 41], "10 minutes of traffic, then again");
    }

    #[test]
    fn long_stream_is_trimmed_after_it_ends() {
        let start = Instant::now();
        let mut policy = TrimPolicy::default();
        assert!(!policy.should_trim(start, 1, 1));
        assert!(policy.should_trim(start + MAX_BUSY_PERIOD, 1, 1));
        let resumed = start + MAX_BUSY_PERIOD + TICK;
        assert!(!policy.should_trim(resumed, 1, 1));
        assert!(policy.should_trim(resumed + QUIET_PERIOD, 1, 0));
    }

    #[test]
    fn dropped_guard_leaves_no_active() {
        let tracker = Arc::new(UsageLiveTracker::new());
        assert_eq!(tracker.activity(), (0, 0));
        let guard = tracker.begin("p".into(), "m".into(), None, 0);
        assert_eq!(tracker.activity(), (1, 1));
        drop(guard);
        assert_eq!(tracker.activity(), (1, 0));
    }

    #[tokio::test]
    async fn task_ends_when_tracker_is_dropped() {
        let tracker = Arc::new(UsageLiveTracker::new());
        let task = tokio::spawn(run(Arc::downgrade(&tracker), Duration::from_millis(1)));
        drop(tracker);
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("task must end")
            .unwrap();
    }

    #[test]
    fn message_and_log_threshold() {
        let mib = 1024 * 1024;
        assert_eq!(
            trim_message(Some(230 * mib), Some(60 * mib), 4),
            "heap trim: RSS 230 MiB -> 60 MiB in 4 ms"
        );
        assert_eq!(
            trim_message(None, None, 4),
            "heap trim done in 4 ms, RSS unavailable"
        );
        assert!(is_worth_logging(Some(2 * mib), Some(mib)));
        assert!(!is_worth_logging(Some(2 * mib), Some(2 * mib - 1)));
        assert!(!is_worth_logging(Some(mib), Some(2 * mib)), "RSS grew");
        assert!(!is_worth_logging(None, Some(mib)));
    }
}
