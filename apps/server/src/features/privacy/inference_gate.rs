//! Caps how many requests run the model at once.
//!
//! A request takes one permit before its blocking scan and keeps it until the scan ends, so
//! the guard and shadow passes inside never wait for a second one. A request that waits longer
//! than `PERMIT_WAIT_CAP` fails like a detector failure. The permit lives in the blocking
//! closure, so a panic there drops it too.
//!
//! When the last permit in flight drops, the gate trims the allocator once. The permit drops on
//! the blocking thread that ran the scan, so the trim never blocks an async worker.

use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use tokio::sync::Notify;

use super::ner::config::NER_CONCURRENCY_LIMIT;
use crate::shared::alloc::release_free_memory_blocking;

/// Longest a request waits for a permit.
pub const PERMIT_WAIT_CAP: Duration = Duration::from_secs(30);

/// The wait for a permit hit its cap.
#[derive(Debug, PartialEq, Eq)]
pub struct WaitTimedOut;

type TrimHook = Arc<dyn Fn() + Send + Sync>;

/// State shared by the gate and its permits. A permit is granted while `in_flight < limit`.
/// The limit can change at any time: lowering it lets running scans finish and only holds
/// back new ones, raising it wakes the waiters.
struct Shared {
    limit: AtomicUsize,
    in_flight: AtomicUsize,
    freed: Notify,
    trim: TrimHook,
}

impl Shared {
    fn try_take(&self) -> bool {
        let mut current = self.in_flight.load(Ordering::Acquire);
        loop {
            if current >= self.limit.load(Ordering::Acquire) {
                return false;
            }
            match self.in_flight.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(seen) => current = seen,
            }
        }
    }
}

/// A permit that trims the allocator when it is the last one in flight to drop. Drop it on a
/// blocking thread (move it into `spawn_blocking`): the trim can take a few milliseconds.
pub struct GatePermit {
    shared: Arc<Shared>,
}

impl Drop for GatePermit {
    fn drop(&mut self) {
        if self.shared.in_flight.fetch_sub(1, Ordering::AcqRel) == 1 {
            (self.shared.trim)();
        }
        self.shared.freed.notify_waiters();
    }
}

pub struct InferenceGate {
    shared: Arc<Shared>,
    wait_cap: Duration,
}

impl InferenceGate {
    pub fn new(limit: usize, wait_cap: Duration) -> Self {
        Self::with_trim(limit, wait_cap, Arc::new(release_free_memory_blocking))
    }

    /// Like `new`, with the trim run when the last permit drops (tests count the calls).
    pub fn with_trim(limit: usize, wait_cap: Duration, trim: TrimHook) -> Self {
        Self {
            shared: Arc::new(Shared {
                limit: AtomicUsize::new(limit),
                in_flight: AtomicUsize::new(0),
                freed: Notify::new(),
                trim,
            }),
            wait_cap,
        }
    }

    /// The gate every gateway request shares.
    pub fn global() -> &'static Self {
        static GATE: OnceLock<InferenceGate> = OnceLock::new();
        GATE.get_or_init(|| Self::new(NER_CONCURRENCY_LIMIT, PERMIT_WAIT_CAP))
    }

    /// Sets the live limit (at least 1). Running scans keep their permits.
    pub fn set_limit(&self, limit: usize) {
        self.shared.limit.store(limit.max(1), Ordering::Release);
        self.shared.freed.notify_waiters();
    }

    pub async fn acquire(&self) -> Result<GatePermit, WaitTimedOut> {
        let shared = &self.shared;
        let wait = async {
            loop {
                let mut notified = std::pin::pin!(shared.freed.notified());
                notified.as_mut().enable();
                if shared.try_take() {
                    return GatePermit {
                        shared: shared.clone(),
                    };
                }
                notified.await;
            }
        };
        tokio::time::timeout(self.wait_cap, wait)
            .await
            .map_err(|_| WaitTimedOut)
    }

    /// A permit now, or `None` when all are taken. Never waits (the dashboard preview).
    pub fn try_acquire(&self) -> Option<GatePermit> {
        self.shared.try_take().then(|| GatePermit {
            shared: self.shared.clone(),
        })
    }

    #[cfg(test)]
    pub fn available(&self) -> usize {
        let limit = self.shared.limit.load(Ordering::Acquire);
        limit.saturating_sub(self.shared.in_flight.load(Ordering::Acquire))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn counted_gate(limit: usize) -> (InferenceGate, Arc<AtomicUsize>) {
        let trims = Arc::new(AtomicUsize::new(0));
        let hook = trims.clone();
        let trim: TrimHook = Arc::new(move || {
            hook.fetch_add(1, Ordering::SeqCst);
        });
        let gate = InferenceGate::with_trim(limit, Duration::from_secs(1), trim);
        (gate, trims)
    }

    #[tokio::test]
    async fn trim_fires_once_when_gate_returns_full() {
        let (gate, trims) = counted_gate(2);
        let first = gate.acquire().await.unwrap();
        let second = gate.try_acquire().unwrap();
        drop(first);
        assert_eq!(trims.load(Ordering::SeqCst), 0);
        let third = gate.acquire().await.unwrap();
        drop(second);
        assert_eq!(trims.load(Ordering::SeqCst), 0);
        drop(third);
        assert_eq!(trims.load(Ordering::SeqCst), 1);
        assert_eq!(gate.available(), 2);
    }

    #[tokio::test]
    async fn no_trim_while_scan_runs() {
        let (gate, trims) = counted_gate(2);
        let held = gate.acquire().await.unwrap();
        drop(gate.try_acquire().unwrap());
        assert_eq!(trims.load(Ordering::SeqCst), 0, "one permit still held");
        drop(held);
        assert_eq!(trims.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn panic_in_blocking_scan_still_trims_once() {
        let (gate, trims) = counted_gate(1);
        let permit = gate.acquire().await.unwrap();
        let joined = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            panic!("scan panic");
        })
        .await;
        assert!(joined.is_err());
        assert_eq!(trims.load(Ordering::SeqCst), 1);
        assert_eq!(gate.available(), 1);
    }

    #[tokio::test]
    async fn limit_one_never_overlaps() {
        let (gate, _) = counted_gate(1);
        let first = gate.acquire().await.unwrap();
        assert!(gate.try_acquire().is_none());
        drop(first);
        assert!(gate.try_acquire().is_some());
    }

    #[tokio::test]
    async fn lowering_keeps_running_scans_and_limits_new_ones() {
        let (gate, _) = counted_gate(2);
        let first = gate.acquire().await.unwrap();
        let second = gate.acquire().await.unwrap();
        gate.set_limit(1);
        assert!(gate.try_acquire().is_none());
        drop(first);
        assert!(gate.try_acquire().is_none(), "one still in flight, limit 1");
        drop(second);
        let again = gate.try_acquire().unwrap();
        assert!(gate.try_acquire().is_none());
        drop(again);
    }

    #[tokio::test]
    async fn raising_frees_a_slot_at_once() {
        let (gate, _) = counted_gate(1);
        let gate = Arc::new(gate);
        let held = gate.acquire().await.unwrap();
        let waiter = {
            let gate = gate.clone();
            tokio::spawn(async move { gate.acquire().await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        gate.set_limit(2);
        assert_eq!(waiter.await.unwrap(), Ok(()));
        drop(held);
    }

    #[tokio::test]
    async fn changing_2_1_2_keeps_the_count_right() {
        let (gate, trims) = counted_gate(2);
        let a = gate.acquire().await.unwrap();
        let b = gate.acquire().await.unwrap();
        gate.set_limit(1);
        gate.set_limit(2);
        assert!(gate.try_acquire().is_none());
        drop(a);
        let c = gate.try_acquire().unwrap();
        drop(b);
        drop(c);
        assert_eq!(gate.available(), 2);
        assert_eq!(trims.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn wait_times_out_when_full() {
        let gate = InferenceGate::new(1, Duration::from_millis(30));
        let _held = gate.acquire().await.unwrap();
        assert_eq!(gate.acquire().await.err(), Some(WaitTimedOut));
    }
}
