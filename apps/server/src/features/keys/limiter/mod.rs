//! Runtime limits are process-local and reset on restart. Callers supply monotonic
//! time from one shared clock. A distributed implementation must provide atomic
//! admission and a durable cancellation fallback (for example, expiring leases).

use std::{future::Future, pin::Pin, time::Duration};

mod memory;
pub(crate) use memory::MemoryLimiter;

pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Policy {
    pub rpm: Option<u64>,
    pub concurrent: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AdmissionError {
    Rpm { retry_after: Duration },
    Concurrent,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BackendUnavailable;

/// Admission must be cancellation safe, including cancellation while awaiting a
/// remote backend: an abandoned reservation must eventually expire or be released.
pub(crate) trait Limiter: Send + Sync {
    fn admit<'a>(
        &'a self,
        key: &'a str,
        policy: Policy,
        now: Duration,
    ) -> BoxFuture<'a, Result<Permit, AdmissionError>>;
}

/// Implementations must make release idempotent and cancellation safe. Dropping
/// a lease before successful release must trigger nonblocking cleanup or expiry;
/// Drop cannot await a remote operation. Failures must not silently free a slot.
pub(crate) trait Lease: Send {
    fn release(&mut self) -> BoxFuture<'_, Result<(), BackendUnavailable>>;
}

pub(crate) struct Permit(Box<dyn Lease>);

impl Permit {
    pub(crate) fn new(lease: Box<dyn Lease>) -> Self {
        Self(lease)
    }

    pub(crate) async fn release(&mut self) -> Result<(), BackendUnavailable> {
        self.0.release().await
    }
}

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod tests;
