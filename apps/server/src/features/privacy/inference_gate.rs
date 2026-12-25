//! Caps how many requests run the model at once.
//!
//! A request takes one permit before its blocking scan and keeps it until the scan ends, so
//! the guard and shadow passes inside never wait for a second one. A request that waits longer
//! than `PERMIT_WAIT_CAP` fails like a detector failure. The permit lives in the blocking
//! closure, so a panic there drops it too.

use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::ner::config::NER_CONCURRENCY_LIMIT;

/// Longest a request waits for a permit.
pub const PERMIT_WAIT_CAP: Duration = Duration::from_secs(30);

/// The wait for a permit hit its cap.
#[derive(Debug, PartialEq, Eq)]
pub struct WaitTimedOut;

pub struct InferenceGate {
    permits: Arc<Semaphore>,
    wait_cap: Duration,
}

impl InferenceGate {
    pub fn new(limit: usize, wait_cap: Duration) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(limit)),
            wait_cap,
        }
    }

    /// The gate every gateway request shares.
    pub fn global() -> &'static Self {
        static GATE: OnceLock<InferenceGate> = OnceLock::new();
        GATE.get_or_init(|| Self::new(NER_CONCURRENCY_LIMIT, PERMIT_WAIT_CAP))
    }

    pub async fn acquire(&self) -> Result<OwnedSemaphorePermit, WaitTimedOut> {
        match tokio::time::timeout(self.wait_cap, self.permits.clone().acquire_owned()).await {
            Ok(Ok(permit)) => Ok(permit),
            _ => Err(WaitTimedOut),
        }
    }

    /// A permit now, or `None` when all are taken. Never waits (the dashboard preview).
    pub fn try_acquire(&self) -> Option<OwnedSemaphorePermit> {
        self.permits.clone().try_acquire_owned().ok()
    }

    #[cfg(test)]
    pub fn available(&self) -> usize {
        self.permits.available_permits()
    }
}
