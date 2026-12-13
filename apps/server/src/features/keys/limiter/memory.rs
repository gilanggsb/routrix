use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use super::{AdmissionError, BackendUnavailable, BoxFuture, Lease, Limiter, Permit, Policy};

const WINDOW: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Bucket {
    admissions: VecDeque<Duration>,
    active: Arc<AtomicUsize>,
}

impl Bucket {
    fn prune(&mut self, now: Duration) {
        let mut removed = false;
        while self
            .admissions
            .front()
            .is_some_and(|time| now.saturating_sub(*time) >= WINDOW)
        {
            self.admissions.pop_front();
            removed = true;
        }
        if removed
            && (self.admissions.is_empty()
                || self.admissions.capacity() > self.admissions.len().saturating_mul(4))
        {
            self.admissions.shrink_to_fit();
        }
    }
}

#[derive(Default)]
struct State {
    buckets: HashMap<String, Bucket>,
    expiration: VecDeque<(Duration, String)>,
    last_time: Duration,
}

#[derive(Default)]
pub(crate) struct MemoryLimiter {
    buckets: Arc<Mutex<State>>,
}

fn prune_expired(state: &mut State, now: Duration) {
    while state
        .expiration
        .front()
        .is_some_and(|(time, _)| now.saturating_sub(*time) >= WINDOW)
    {
        let (_, key) = state.expiration.pop_front().expect("front exists");
        if let Some(bucket) = state.buckets.get_mut(&key) {
            bucket.prune(now);
            if bucket.active.load(Ordering::Acquire) == 0 && bucket.admissions.is_empty() {
                state.buckets.remove(&key);
            }
        }
    }
    if state.expiration.is_empty()
        || state.expiration.capacity() > state.expiration.len().saturating_mul(4)
    {
        state.expiration.shrink_to_fit();
    }
}

impl MemoryLimiter {
    /// Only inactive buckets with no rolling-window history may be removed.
    pub(crate) fn evict_idle(&self, now: Duration) -> Result<(), BackendUnavailable> {
        let mut state = self.buckets.lock().map_err(|_| BackendUnavailable)?;
        let now = now.max(state.last_time);
        state.last_time = now;
        prune_expired(&mut state, now);
        state.buckets.retain(|_, bucket| {
            bucket.active.load(Ordering::Acquire) != 0 || !bucket.admissions.is_empty()
        });
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn hold_lock(&self, entered: &std::sync::Barrier, leave: &std::sync::Barrier) {
        let _guard = self.buckets.lock().unwrap();
        entered.wait();
        leave.wait();
    }

    #[cfg(test)]
    pub(super) fn entry_count(&self) -> usize {
        self.buckets.lock().unwrap().buckets.len()
    }

    #[cfg(test)]
    pub(super) fn history_capacity(&self, key: &str) -> usize {
        self.buckets
            .lock()
            .unwrap()
            .buckets
            .get(key)
            .map_or(0, |bucket| bucket.admissions.capacity())
    }
}

impl Limiter for MemoryLimiter {
    fn admit<'a>(
        &'a self,
        key: &'a str,
        policy: Policy,
        now: Duration,
    ) -> BoxFuture<'a, Result<Permit, AdmissionError>> {
        Box::pin(async move {
            let _ = self.evict_idle(now);
            let mut state = self
                .buckets
                .lock()
                .map_err(|_| AdmissionError::Unavailable)?;
            let now = now.max(state.last_time);
            state.last_time = now;
            prune_expired(&mut state, now);
            let key = key.to_owned();
            let bucket = state.buckets.entry(key.clone()).or_default();
            bucket.prune(now);
            if policy
                .concurrent
                .is_some_and(|limit| bucket.active.load(Ordering::Acquire) as u64 >= limit)
            {
                return Err(AdmissionError::Concurrent);
            }
            if let Some(limit) = policy.rpm {
                let count = bucket.admissions.len() as u64;
                if count >= limit {
                    let index = (count - limit) as usize;
                    let event = bucket.admissions.get(index).copied().unwrap_or(now);
                    return Err(AdmissionError::Rpm {
                        retry_after: WINDOW.saturating_sub(now.saturating_sub(event)),
                    });
                }
            }
            bucket.admissions.push_back(now);
            bucket.active.fetch_add(1, Ordering::AcqRel);
            let active = bucket.active.clone();
            state.expiration.push_back((now, key));
            Ok(Permit::new(Box::new(MemoryLease {
                active,
                released: false,
            })))
        })
    }
}

struct MemoryLease {
    active: Arc<AtomicUsize>,
    released: bool,
}

impl MemoryLease {
    fn finish(&mut self) -> Result<(), BackendUnavailable> {
        if self.released {
            return Ok(());
        }
        self.active.fetch_sub(1, Ordering::AcqRel);
        self.released = true;
        Ok(())
    }
}

impl Lease for MemoryLease {
    fn release(&mut self) -> BoxFuture<'_, Result<(), BackendUnavailable>> {
        Box::pin(async move { self.finish() })
    }
}

impl Drop for MemoryLease {
    fn drop(&mut self) {
        if !self.released {
            self.active.fetch_sub(1, Ordering::AcqRel);
        }
    }
}
