//! In-memory live gateway telemetry tracker and RAII active-request guard.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::broadcast;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ActiveRequestEntry {
    pub(crate) id: u64,
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) requested_model: Option<String>,
    pub(crate) started_at: u64,
}

#[derive(Default)]
struct LiveTrackerInner {
    next_id: u64,
    active: Vec<ActiveRequestEntry>,
    last_provider: Option<String>,
    error_provider: Option<String>,
}

pub(crate) struct UsageLiveTracker {
    inner: Mutex<LiveTrackerInner>,
    tx: broadcast::Sender<()>,
}

impl Default for UsageLiveTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl UsageLiveTracker {
    pub(crate) fn new() -> Self {
        let (tx, _) = broadcast::channel(64);
        Self {
            inner: Mutex::new(LiveTrackerInner::default()),
            tx,
        }
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<()> {
        self.tx.subscribe()
    }

    pub(crate) fn notify_update(&self) {
        let _ = self.tx.send(());
    }

    pub(crate) fn begin(
        self: &Arc<Self>,
        provider: String,
        model: String,
        requested_model: Option<String>,
        started_at: u64,
    ) -> ActiveRequestGuard {
        let id = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.next_id = guard.next_id.wrapping_add(1);
            let id = guard.next_id;
            guard.active.push(ActiveRequestEntry {
                id,
                provider: provider.clone(),
                model,
                requested_model,
                started_at,
            });
            id
        };
        let _ = self.tx.send(());
        ActiveRequestGuard {
            tracker: Arc::clone(self),
            id,
            provider,
            finished: false,
        }
    }

    /// Upstream attempts started so far, and how many of them still run.
    pub(crate) fn activity(&self) -> (u64, usize) {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (guard.next_id, guard.active.len())
    }

    pub(crate) fn snapshot_fields(&self) -> (Vec<Value>, Option<String>, Option<String>) {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let active = guard
            .active
            .iter()
            .map(|entry| {
                json!({
                    "provider": entry.provider,
                    "model": entry.model,
                    "requestedModel": entry.requested_model,
                    "startedAt": entry.started_at,
                })
            })
            .collect();
        (
            active,
            guard.last_provider.clone(),
            guard.error_provider.clone(),
        )
    }

    fn complete(&self, id: u64, provider: &str, outcome: AttemptOutcome) {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.active.retain(|entry| entry.id != id);
            match outcome {
                AttemptOutcome::Success => {
                    guard.last_provider = Some(provider.to_owned());
                    if guard.error_provider.as_deref() == Some(provider) {
                        guard.error_provider = None;
                    }
                }
                AttemptOutcome::Error => {
                    guard.error_provider = Some(provider.to_owned());
                }
                AttemptOutcome::Cancelled => {}
            }
        }
        let _ = self.tx.send(());
    }
}

#[derive(Clone, Copy)]
enum AttemptOutcome {
    Success,
    Error,
    Cancelled,
}

pub(crate) struct ActiveRequestGuard {
    tracker: Arc<UsageLiveTracker>,
    id: u64,
    provider: String,
    finished: bool,
}

impl ActiveRequestGuard {
    pub(crate) fn finish_success(mut self) {
        self.finished = true;
        self.tracker
            .complete(self.id, &self.provider, AttemptOutcome::Success);
    }

    pub(crate) fn finish_error(mut self) {
        self.finished = true;
        self.tracker
            .complete(self.id, &self.provider, AttemptOutcome::Error);
    }
}

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        if !self.finished {
            self.tracker
                .complete(self.id, &self.provider, AttemptOutcome::Cancelled);
        }
    }
}
