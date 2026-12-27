//! The serve loop: accept, stop on a signal or a restart, drain, flush, and
//! re-exec for a restart.
//!
//! The listener lives in an `Arc` owned here, so draining never closes the
//! socket. Until `exec` succeeds, the kernel keeps queueing connections; the
//! descriptor is close-on-exec, so the new process image binds the address again.
//! If `exec` fails, the loop logs it and serves again on the same socket.

use std::{future::Future, io, sync::Arc, sync::atomic::AtomicUsize, time::Duration};

use axum::Router;
use server::{
    features::{
        monitoring::persistence::Coordinator,
        system::{ExecFn, RESTART_DRAIN, RestartController, StopReason, wait_for_stop},
    },
    shared::{
        console_log::{LogEntry, console_log},
        http::MonitoringTracker,
    },
};
use tokio::{net::TcpListener, task::JoinHandle};

use crate::counting_listener::{CountingListener, CountingMakeService};

const SIGNAL_DRAIN: Duration = Duration::from_secs(5);
const FLUSH_BUDGET: Duration = Duration::from_secs(6);

pub(crate) struct ServeParts<S> {
    pub(crate) listener: Arc<TcpListener>,
    pub(crate) active: Arc<AtomicUsize>,
    pub(crate) app: Router,
    pub(crate) tracker: Option<Arc<MonitoringTracker>>,
    pub(crate) coordinator: Option<Coordinator>,
    pub(crate) worker: Option<JoinHandle<()>>,
    pub(crate) controller: Arc<RestartController>,
    pub(crate) exec: ExecFn,
    /// Builds a future that resolves on an OS stop signal.
    pub(crate) stop_signal: S,
}

/// Serves until a stop signal, or until a restart whose `exec` succeeds.
pub(crate) async fn serve_until_stopped<S, F>(mut parts: ServeParts<S>) -> Result<(), String>
where
    S: FnMut() -> F,
    F: Future<Output = ()> + Send + 'static,
{
    loop {
        let signal = (parts.stop_signal)();
        let (reason, served) = serve_once(&parts, signal).await;
        let had_persistence = parts.coordinator.is_some();
        flush_persistence(parts.coordinator.take(), parts.worker.take()).await;
        if reason == StopReason::Signal {
            return served;
        }
        let error = (parts.exec)();
        let mut message = format!("routrix: restart failed, still serving: {error}");
        if had_persistence {
            message.push_str("; monitoring history is not saved until the next start");
        }
        console_log().push_stderr(LogEntry::error("system", message));
        if let Some(tracker) = &parts.tracker {
            tracker.clear_shutdown();
        }
        parts.controller.clear_pending();
    }
}

async fn serve_once<S>(
    parts: &ServeParts<S>,
    signal: impl Future<Output = ()> + Send + 'static,
) -> (StopReason, Result<(), String>) {
    let listener = CountingListener::shared(Arc::clone(&parts.listener), Arc::clone(&parts.active));
    let make_service = CountingMakeService::new(parts.app.clone());
    let controller = Arc::clone(&parts.controller);
    let tracker = parts.tracker.clone();
    let (stopped_tx, mut stopped_rx) = tokio::sync::oneshot::channel::<StopReason>();
    let mut server = tokio::spawn(async move {
        axum::serve(listener, make_service)
            .with_graceful_shutdown(async move {
                let reason = wait_for_stop(&controller, signal).await;
                if let Some(tracker) = tracker {
                    tracker.signal_shutdown();
                }
                let _ = stopped_tx.send(reason);
            })
            .await
    });
    // Drain deadlines start only after a stop arrives.
    tokio::select! {
        joined = &mut server => (StopReason::Signal, joined_result(joined)),
        Ok(reason) = &mut stopped_rx => {
            let drain = if reason == StopReason::Restart { RESTART_DRAIN } else { SIGNAL_DRAIN };
            match tokio::time::timeout(drain, &mut server).await {
                Ok(joined) => (reason, joined_result(joined)),
                Err(_) => {
                    server.abort();
                    let _ = server.await;
                    if reason == StopReason::Restart {
                        // Requests still running are cut by the exec that follows.
                        (reason, Ok(()))
                    } else {
                        (reason, Err("server drain timed out after 5 seconds".to_owned()))
                    }
                }
            }
        }
    }
}

fn joined_result(joined: Result<io::Result<()>, tokio::task::JoinError>) -> Result<(), String> {
    match joined {
        Ok(result) => result.map_err(|error| format!("server stopped: {error}")),
        Err(error) => Err(format!("server task stopped: {error}")),
    }
}

async fn flush_persistence(coordinator: Option<Coordinator>, worker: Option<JoinHandle<()>>) {
    let deadline = tokio::time::Instant::now() + FLUSH_BUDGET;
    if let Some(coordinator) = coordinator {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if let Err(error) = tokio::time::timeout(remaining, coordinator.shutdown()).await {
            console_log().push_stderr(LogEntry::warn(
                "shutdown",
                format!("routrix: monitoring persistence shutdown timed out: {error}"),
            ));
        }
    }
    if let Some(worker) = worker {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if tokio::time::timeout(remaining, worker).await.is_err() {
            console_log().push_stderr(LogEntry::warn(
                "shutdown",
                "routrix: monitoring persistence worker did not stop before exit".to_owned(),
            ));
        }
    }
}
