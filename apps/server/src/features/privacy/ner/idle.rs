//! Background check that frees the model RAM when NER is idle.
//!
//! One task ticks every `TICK`. Each tick unloads in `spawn_blocking`, because the slot is a
//! std mutex that a load can hold for seconds. The task holds only a `Weak` manager, so it
//! ends when the manager is dropped (and with the runtime at shutdown).

use std::{
    sync::{Arc, Weak},
    time::Duration,
};

use super::NerManager;

const TICK: Duration = Duration::from_secs(60);

pub(super) fn spawn(ner: &Arc<NerManager>) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(run(Arc::downgrade(ner)));
}

async fn run(ner: Weak<NerManager>) {
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + TICK, TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        let Some(ner) = ner.upgrade() else { return };
        unload_tick(ner).await;
    }
}

/// One check, off the async workers. Returns true when the engine was unloaded.
pub(super) async fn unload_tick(ner: Arc<NerManager>) -> bool {
    tokio::task::spawn_blocking(move || ner.engine.unload_idle())
        .await
        .unwrap_or(false)
}
