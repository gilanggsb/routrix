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

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::ner::config::NER_CONCURRENCY_LIMIT;
use crate::shared::alloc::release_free_memory_blocking;

/// Longest a request waits for a permit.
pub const PERMIT_WAIT_CAP: Duration = Duration::from_secs(30);

/// The wait for a permit hit its cap.
#[derive(Debug, PartialEq, Eq)]
pub struct WaitTimedOut;

type TrimHook = Arc<dyn Fn() + Send + Sync>;

/// A permit that trims the allocator when it is the last one in flight to drop. Drop it on a
/// blocking thread (move it into `spawn_blocking`): the trim can take a few milliseconds.
pub struct GatePermit {
    _permit: OwnedSemaphorePermit,
    in_flight: Arc<AtomicUsize>,
    trim: TrimHook,
}

impl Drop for GatePermit {
    fn drop(&mut self) {
        if self.in_flight.fetch_sub(1, Ordering::AcqRel) == 1 {
            (self.trim)();
        }
    }
}

pub struct InferenceGate {
    permits: Arc<Semaphore>,
    wait_cap: Duration,
    in_flight: Arc<AtomicUsize>,
    trim: TrimHook,
}

impl InferenceGate {
    pub fn new(limit: usize, wait_cap: Duration) -> Self {
        Self::with_trim(limit, wait_cap, Arc::new(release_free_memory_blocking))
    }

    /// Like `new`, with the trim run when the last permit drops (tests count the calls).
    pub fn with_trim(limit: usize, wait_cap: Duration, trim: TrimHook) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(limit)),
            wait_cap,
            in_flight: Arc::new(AtomicUsize::new(0)),
            trim,
        }
    }

    fn wrap(&self, permit: OwnedSemaphorePermit) -> GatePermit {
        self.in_flight.fetch_add(1, Ordering::AcqRel);
        GatePermit {
            _permit: permit,
            in_flight: self.in_flight.clone(),
            trim: self.trim.clone(),
        }
    }

    /// The gate every gateway request shares.
    pub fn global() -> &'static Self {
        static GATE: OnceLock<InferenceGate> = OnceLock::new();
        GATE.get_or_init(|| Self::new(NER_CONCURRENCY_LIMIT, PERMIT_WAIT_CAP))
    }

    pub async fn acquire(&self) -> Result<GatePermit, WaitTimedOut> {
        match tokio::time::timeout(self.wait_cap, self.permits.clone().acquire_owned()).await {
            Ok(Ok(permit)) => Ok(self.wrap(permit)),
            _ => Err(WaitTimedOut),
        }
    }

    /// A permit now, or `None` when all are taken. Never waits (the dashboard preview).
    pub fn try_acquire(&self) -> Option<GatePermit> {
        let permit = self.permits.clone().try_acquire_owned().ok()?;
        Some(self.wrap(permit))
    }

    #[cfg(test)]
    pub fn available(&self) -> usize {
        self.permits.available_permits()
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
}
