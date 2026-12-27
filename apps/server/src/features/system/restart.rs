//! Restart in place: the handler asks, the serve loop in `main` drains and re-execs.
//!
//! The process image is replaced with `exec`, so the PID stays the same and
//! Docker or systemd see no exit. The serve loop owns the listening socket as
//! an `Arc`, so a failed `exec` leaves it open and the loop serves again.

use std::{
    future::Future,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use tokio::sync::Notify;

/// How long in-flight requests get to finish before the process image is replaced.
pub const RESTART_DRAIN: Duration = Duration::from_secs(10);

/// Replaces the process image. It only returns when that failed.
pub type ExecFn = fn() -> io::Error;

/// Why the serve loop stops accepting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    Signal,
    Restart,
}

/// Shared between the restart route and the serve loop.
#[derive(Default)]
pub struct RestartController {
    pending: AtomicBool,
    accepted: AtomicUsize,
    notify: Notify,
}

impl RestartController {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// True when this call started a restart; false while one is already pending.
    pub fn request(&self) -> bool {
        if self.pending.swap(true, Ordering::AcqRel) {
            return false;
        }
        self.accepted.fetch_add(1, Ordering::AcqRel);
        self.notify.notify_one();
        true
    }

    /// Resolves once a restart has been accepted.
    pub async fn requested(&self) {
        self.notify.notified().await;
    }

    /// Allows a new restart after an `exec` that failed.
    pub fn clear_pending(&self) {
        self.pending.store(false, Ordering::Release);
    }

    /// Number of restarts the route accepted.
    pub fn accepted_count(&self) -> usize {
        self.accepted.load(Ordering::Acquire)
    }
}

/// Waits for an OS stop signal or an accepted restart, whichever comes first.
pub async fn wait_for_stop(
    controller: &RestartController,
    signal: impl Future<Output = ()>,
) -> StopReason {
    tokio::select! {
        () = signal => StopReason::Signal,
        () = controller.requested() => StopReason::Restart,
    }
}

/// Whether this build can restart in place.
pub const RESTART_SUPPORTED: bool = cfg!(unix);

/// Re-executes the running binary with the same arguments and environment.
#[cfg(unix)]
pub fn exec_self() -> io::Error {
    use std::os::unix::process::CommandExt;
    match std::env::current_exe() {
        Ok(exe) => std::process::Command::new(exe)
            .args(std::env::args_os().skip(1))
            .exec(),
        Err(error) => error,
    }
}

#[cfg(not(unix))]
pub fn exec_self() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "restart in place needs a Unix build",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn second_request_is_refused_until_cleared() {
        let controller = RestartController::new();
        assert!(controller.request());
        assert!(!controller.request());
        assert_eq!(controller.accepted_count(), 1);
        controller.clear_pending();
        assert!(controller.request());
        assert_eq!(controller.accepted_count(), 2);
    }

    #[tokio::test]
    async fn request_wakes_the_waiter_even_before_it_waits() {
        let controller = RestartController::new();
        controller.request();
        let reason = wait_for_stop(&controller, std::future::pending()).await;
        assert_eq!(reason, StopReason::Restart);
    }

    #[tokio::test]
    async fn signal_wins_when_no_restart_is_pending() {
        let controller = RestartController::new();
        let reason = wait_for_stop(&controller, std::future::ready(())).await;
        assert_eq!(reason, StopReason::Signal);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_listener_does_not_survive_exec() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let std_listener = listener.into_std().unwrap();
        use std::os::fd::AsRawFd;
        // SAFETY: fcntl on a descriptor this test owns.
        let flags = unsafe { libc::fcntl(std_listener.as_raw_fd(), libc::F_GETFD) };
        assert!(flags >= 0);
        assert_ne!(flags & libc::FD_CLOEXEC, 0);
    }
}
