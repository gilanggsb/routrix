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
    _owner: Option<Arc<dyn Send + Sync>>,
    #[cfg(test)]
    barrier: Option<TestBarrier>,
}

#[cfg(test)]
pub(crate) type TestBarrier =
    Arc<std::sync::Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>>;

#[derive(Clone)]
pub(crate) struct ConnectionTracker(Arc<TrackerState>);
impl ConnectionTracker {
    pub(crate) fn new() -> Self {
        Self::with_owner(None)
    }

    pub(crate) fn with_owner(owner: Option<Arc<dyn Send + Sync>>) -> Self {
        Self(Arc::new(TrackerState {
            active: AtomicUsize::new(0),
            idle: Notify::new(),
            _owner: owner,
            #[cfg(test)]
            barrier: None,
        }))
    }

    #[cfg(test)]
    pub(crate) fn with_owner_and_test_barrier(
        owner: Option<Arc<dyn Send + Sync>>,
        barrier: Option<TestBarrier>,
    ) -> Self {
        Self(Arc::new(TrackerState {
            active: AtomicUsize::new(0),
            idle: Notify::new(),
            _owner: owner,
            barrier,
        }))
    }

    pub(crate) fn register(&self, handle: JoinHandle<()>) -> ConnectionTask {
        self.0.active.fetch_add(1, Ordering::AcqRel);
        ConnectionTask {
            handle: Some(handle),
            tracker: self.clone(),
            done: None,
            #[cfg(test)]
            barrier: self.0.barrier.clone(),
        }
    }
    fn complete(&self) {
        if self.0.active.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.0.idle.notify_waiters();
        }
    }

    pub(crate) async fn wait_idle(&self) {
        loop {
            let notified = self.0.idle.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.0.active.load(Ordering::Acquire) == 0 {
                return;
            }
            notified.await;
        }
    }
}

#[cfg(test)]
async fn wait_test_barrier(barrier: Option<TestBarrier>) {
    let Some(barrier) = barrier else {
        return;
    };
    let barrier = barrier.lock().unwrap().take();
    if let Some((entered, release)) = barrier {
        let _ = entered.send(());
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), release).await;
    }
}

pub(crate) struct ConnectionTask {
    handle: Option<JoinHandle<()>>,
    tracker: ConnectionTracker,
    done: Option<oneshot::Sender<()>>,
    #[cfg(test)]
    barrier: Option<TestBarrier>,
}
impl ConnectionTask {
    pub(crate) async fn abort_and_wait(&mut self) {
        #[cfg(test)]
        wait_test_barrier(self.barrier.take()).await;
        if let Some(handle) = self.handle.as_mut() {
            handle.abort();
            let _ = handle.await;
            self.handle.take();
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
        #[cfg(test)]
        let barrier = self.barrier.take();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                #[cfg(test)]
                if let Some(barrier) = barrier {
                    let barrier = barrier.lock().unwrap().take();
                    if let Some((entered, release)) = barrier {
                        let _ = entered.send(());
                        let _ =
                            tokio::time::timeout(std::time::Duration::from_secs(5), release).await;
                    }
                }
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
