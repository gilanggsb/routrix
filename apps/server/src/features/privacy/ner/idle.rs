//! Background check that frees the model RAM when NER is idle.
//!
//! One task ticks every `TICK`. Each tick asks `TimeoutSource` for the idle timeout of the live
//! privacy policy, so a settings change applies at the next tick without a restart. If the
//! policy cannot be read, the model stays loaded until the next tick. The unload runs in
//! `spawn_blocking`, because the slot is a std mutex that a load can hold for seconds, and it
//! is followed by a heap trim so the freed model pages go back to the OS. The task holds only
//! a `Weak` manager, so it ends when the manager is dropped (and with the runtime at shutdown).

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Weak},
    time::Duration,
};

use super::NerManager;
use crate::shared::alloc::release_free_memory_blocking;

const TICK: Duration = Duration::from_secs(30);

/// Gives the idle timeout of the current privacy policy, or `None` when it cannot be read.
pub type TimeoutSource =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Option<Duration>> + Send>> + Send + Sync>;

pub(super) fn spawn(ner: &Arc<NerManager>, source: TimeoutSource) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(run(Arc::downgrade(ner), source));
}

async fn run(ner: Weak<NerManager>, source: TimeoutSource) {
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + TICK, TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        let Some(ner) = ner.upgrade() else { return };
        tick(ner, &source).await;
    }
}

/// One check with the live timeout. Returns true when the engine was unloaded.
pub(super) async fn tick(ner: Arc<NerManager>, source: &TimeoutSource) -> bool {
    match source().await {
        Some(timeout) => unload_tick(ner, timeout).await,
        None => false,
    }
}

/// One unload check, off the async workers. Returns true when the engine was unloaded.
pub(super) async fn unload_tick(ner: Arc<NerManager>, timeout: Duration) -> bool {
    tokio::task::spawn_blocking(move || {
        let unloaded = ner.engine.unload_idle(timeout);
        if unloaded {
            release_free_memory_blocking();
        }
        unloaded
    })
    .await
    .unwrap_or(false)
}
