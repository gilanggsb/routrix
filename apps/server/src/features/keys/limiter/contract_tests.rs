use super::*;
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

struct MockLimiter(Arc<AtomicUsize>);
struct PendingReleaseLease {
    cleanups: Arc<AtomicUsize>,
    started: Arc<AtomicBool>,
}
struct PendingReleaseLimiter {
    cleanups: Arc<AtomicUsize>,
    started: Arc<AtomicBool>,
}
struct MockLease {
    cleanups: Arc<AtomicUsize>,
    released: bool,
    fail_release: bool,
}

impl Limiter for MockLimiter {
    fn admit<'a>(
        &'a self,
        key: &'a str,
        _: Policy,
        _: Duration,
    ) -> BoxFuture<'a, Result<Permit, AdmissionError>> {
        Box::pin(async move {
            if key == "unavailable" {
                return Err(AdmissionError::Unavailable);
            }
            Ok(Permit::new(Box::new(MockLease {
                cleanups: self.0.clone(),
                released: false,
                fail_release: key == "release-error",
            })))
        })
    }
}
impl Lease for MockLease {
    fn release(&mut self) -> BoxFuture<'_, Result<(), BackendUnavailable>> {
        Box::pin(async move {
            tokio::task::yield_now().await;
            if self.fail_release {
                return Err(BackendUnavailable);
            }
            if !self.released {
                self.cleanups.fetch_add(1, Ordering::SeqCst);
                self.released = true;
            }
            Ok(())
        })
    }
}
impl Drop for MockLease {
    fn drop(&mut self) {
        if !self.released {
            self.cleanups.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl Limiter for PendingReleaseLimiter {
    fn admit<'a>(
        &'a self,
        _: &'a str,
        _: Policy,
        _: Duration,
    ) -> BoxFuture<'a, Result<Permit, AdmissionError>> {
        Box::pin(async move {
            Ok(Permit::new(Box::new(PendingReleaseLease {
                cleanups: self.cleanups.clone(),
                started: self.started.clone(),
            })))
        })
    }
}

impl Lease for PendingReleaseLease {
    fn release(&mut self) -> BoxFuture<'_, Result<(), BackendUnavailable>> {
        Box::pin(async move {
            self.started.store(true, Ordering::SeqCst);
            std::future::pending().await
        })
    }
}

impl Drop for PendingReleaseLease {
    fn drop(&mut self) {
        // Model scheduling a nonblocking cleanup, not its remote completion.
        self.cleanups.fetch_add(1, Ordering::SeqCst);
    }
}

struct PendingAdmission {
    cleanups: Arc<AtomicUsize>,
    reserved: bool,
}

impl Future for PendingAdmission {
    type Output = Result<Permit, AdmissionError>;

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        self.reserved = true;
        Poll::Pending
    }
}

impl Drop for PendingAdmission {
    fn drop(&mut self) {
        if self.reserved {
            self.cleanups.fetch_add(1, Ordering::SeqCst);
        }
    }
}

struct PendingLimiter(Arc<AtomicUsize>);

impl Limiter for PendingLimiter {
    fn admit<'a>(
        &'a self,
        _: &'a str,
        _: Policy,
        _: Duration,
    ) -> BoxFuture<'a, Result<Permit, AdmissionError>> {
        Box::pin(PendingAdmission {
            cleanups: self.0.clone(),
            reserved: false,
        })
    }
}

#[tokio::test]
async fn injected_backend_async_release_and_cancel_fallback() {
    let count = Arc::new(AtomicUsize::new(0));
    let limiter: Arc<dyn Limiter> = Arc::new(MockLimiter(count.clone()));
    assert!(matches!(
        limiter
            .admit("unavailable", Policy::default(), Duration::ZERO)
            .await,
        Err(AdmissionError::Unavailable)
    ));
    let mut permit = limiter
        .admit("internal-id", Policy::default(), Duration::ZERO)
        .await
        .unwrap();
    permit.release().await.unwrap();
    permit.release().await.unwrap();
    drop(permit);
    assert_eq!(count.load(Ordering::SeqCst), 1);

    let permit = limiter
        .admit("release-error", Policy::default(), Duration::ZERO)
        .await
        .unwrap();
    let mut permit = permit;
    assert_eq!(permit.release().await, Err(BackendUnavailable));
    drop(permit);
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn cancelled_pending_release_schedules_fallback_on_permit_drop() {
    let cleanups = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(AtomicBool::new(false));
    let limiter: Arc<dyn Limiter> = Arc::new(PendingReleaseLimiter {
        cleanups: cleanups.clone(),
        started: started.clone(),
    });
    let mut permit = limiter
        .admit("internal-id", Policy::default(), Duration::ZERO)
        .await
        .unwrap();
    let mut release = Box::pin(permit.release());
    std::future::poll_fn(|cx| {
        assert!(release.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    assert!(started.load(Ordering::SeqCst));
    drop(release);
    assert_eq!(cleanups.load(Ordering::SeqCst), 0);
    drop(permit);
    assert_eq!(cleanups.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn pending_remote_reservation_cleans_up_when_admission_is_cancelled() {
    let count = Arc::new(AtomicUsize::new(0));
    let limiter = PendingLimiter(count.clone());
    let mut admission = Box::pin(limiter.admit("internal-id", Policy::default(), Duration::ZERO));
    std::future::poll_fn(|cx| {
        assert!(admission.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    drop(admission);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
