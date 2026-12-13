use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::{
    sync::{Notify, oneshot},
    task::JoinHandle,
};

struct TrackerState {
    active: AtomicUsize,
    idle: Notify,
}
#[derive(Clone)]
pub(crate) struct ConnectionTracker(Arc<TrackerState>);
impl ConnectionTracker {
    pub(crate) fn new() -> Self {
        Self(Arc::new(TrackerState {
            active: AtomicUsize::new(0),
            idle: Notify::new(),
        }))
    }
    pub(crate) fn register(&self, handle: JoinHandle<()>) -> ConnectionTask {
        self.0.active.fetch_add(1, Ordering::AcqRel);
        ConnectionTask {
            handle: Some(handle),
            tracker: self.clone(),
            done: None,
        }
    }
    fn complete(&self) {
        if self.0.active.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.0.idle.notify_waiters();
        }
    }
}

pub(crate) struct ConnectionTask {
    handle: Option<JoinHandle<()>>,
    tracker: ConnectionTracker,
    done: Option<oneshot::Sender<()>>,
}
impl ConnectionTask {
    pub(crate) fn new(handle: JoinHandle<()>) -> Self {
        ConnectionTracker::new().register(handle)
    }

    pub(crate) fn take(&mut self) -> JoinHandle<()> {
        self.handle.take().expect("connection task exists")
    }
    pub(crate) async fn abort_and_wait(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.abort();
            let _ = handle.await;
            self.tracker.complete();
            if let Some(done) = self.done.take() {
                let _ = done.send(());
            }
        }
    }
}
impl Drop for ConnectionTask {
    fn drop(&mut self) {
        let Some(handle) = self.handle.take() else {
            return;
        };
        let tracker = self.tracker.clone();
        let done = self.done.take();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                handle.abort();
                let _ = handle.await;
                tracker.complete();
                if let Some(done) = done {
                    let _ = done.send(());
                }
            });
        }
    }
}
