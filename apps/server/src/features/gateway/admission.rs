//! Gateway admission and downstream response-body lease ownership.

use std::{
    pin::Pin,
    sync::{Arc, Mutex, OnceLock},
    task::{Context, Poll},
    time::Instant,
};

use axum::{
    Json,
    body::{Body, BodyDataStream},
    http::{HeaderValue, StatusCode, header::RETRY_AFTER},
    response::{IntoResponse, Response},
};
use serde_json::json;
use tokio_stream::Stream;

use crate::{
    db::ApiKeyAccessRecord,
    features::keys::limiter::{AdmissionError, Permit, Policy},
    shared::http::ProductionState,
};

pub(super) async fn admit(
    state: &ProductionState,
    key: &ApiKeyAccessRecord,
) -> Result<Permit, Response> {
    static START: OnceLock<Instant> = OnceLock::new();
    let now = START.get_or_init(Instant::now).elapsed();
    let policy = Policy {
        rpm: key.rpm_limit.and_then(|v| u64::try_from(v).ok()),
        concurrent: key.concurrent_limit.and_then(|v| u64::try_from(v).ok()),
    };
    state
        .key_limiter
        .admit(&key.id, policy, now)
        .await
        .map_err(rejection)
}

fn rejection(error: AdmissionError) -> Response {
    let (status, code, retry) = match error {
        AdmissionError::Rpm { retry_after } => (
            StatusCode::TOO_MANY_REQUESTS,
            "rpm_limit",
            Some(retry_after),
        ),
        AdmissionError::Concurrent => (StatusCode::TOO_MANY_REQUESTS, "concurrent_limit", None),
        AdmissionError::Unavailable => {
            (StatusCode::SERVICE_UNAVAILABLE, "limiter_unavailable", None)
        }
    };
    let mut response = (
        status,
        Json(json!({"error": "local admission rejected", "code": code})),
    )
        .into_response();
    if let Some(delay) = retry {
        let seconds = delay
            .as_secs()
            .saturating_add(u64::from(delay.subsec_nanos() != 0))
            .max(1);
        if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
            response.headers_mut().insert(RETRY_AFTER, value);
        }
    }
    response
}

pub(super) type Ownership = Arc<LeaseOwner>;
pub(super) struct LeaseOwner(pub(super) Mutex<Option<Permit>>);

impl Drop for LeaseOwner {
    fn drop(&mut self) {
        let Some(mut permit) = self.0.get_mut().ok().and_then(Option::take) else {
            return;
        };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if permit.release().await.is_err() {
                    crate::shared::console_log::console_log().push_stderr(
                        crate::shared::console_log::LogEntry::warn(
                            "gateway",
                            "gateway limiter lease release failed; cancellation fallback engaged",
                        ),
                    );
                }
            });
        }
    }
}

pub(super) fn ownership(permit: Permit) -> Ownership {
    Arc::new(LeaseOwner(Mutex::new(Some(permit))))
}

struct OwnedBody {
    inner: BodyDataStream,
    owner: Option<Ownership>,
}

impl Stream for OwnedBody {
    type Item = Result<bytes::Bytes, axum::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match Pin::new(&mut self.inner).poll_next(cx) {
            Poll::Ready(None) => {
                self.owner.take();
                Poll::Ready(None)
            }
            Poll::Ready(Some(Err(error))) => {
                self.owner.take();
                Poll::Ready(Some(Err(error)))
            }
            other => other,
        }
    }
}

pub(super) fn attach(response: Response, owner: Ownership) -> Response {
    let (parts, body) = response.into_parts();
    Response::from_parts(
        parts,
        Body::from_stream(OwnedBody {
            inner: body.into_data_stream(),
            owner: Some(owner),
        }),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use axum::{
        body::{Body, to_bytes},
        http::StatusCode,
    };

    use crate::features::keys::limiter::{BackendUnavailable, BoxFuture, Lease};

    use super::*;

    struct CountingLease(Arc<AtomicUsize>, bool);

    impl Lease for CountingLease {
        fn release(&mut self) -> BoxFuture<'_, Result<(), BackendUnavailable>> {
            Box::pin(async move {
                if !self.1 {
                    self.1 = true;
                    self.0.fetch_add(1, Ordering::SeqCst);
                }
                Ok(())
            })
        }
    }

    async fn wait_for_release(count: &AtomicUsize) {
        for _ in 0..32 {
            if count.load(Ordering::SeqCst) == 1 {
                return;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn release_is_idempotent() {
        let count = Arc::new(AtomicUsize::new(0));
        let owner = ownership(Permit::new(Box::new(CountingLease(count.clone(), false))));
        drop(owner.clone());
        drop(owner);
        wait_for_release(&count).await;
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn json_body_eof_releases_once() {
        let count = Arc::new(AtomicUsize::new(0));
        let owner = ownership(Permit::new(Box::new(CountingLease(count.clone(), false))));
        let response = attach((StatusCode::OK, "ok").into_response(), owner);
        let _ = to_bytes(response.into_body(), 1024).await.unwrap();
        wait_for_release(&count).await;
    }

    #[tokio::test]
    async fn downstream_drop_releases_once() {
        let count = Arc::new(AtomicUsize::new(0));
        let owner = ownership(Permit::new(Box::new(CountingLease(count.clone(), false))));
        let response = attach(
            (StatusCode::OK, Body::from("queued")).into_response(),
            owner,
        );
        drop(response);
        wait_for_release(&count).await;
    }

    #[test]
    fn concurrent_rejection_has_no_retry_after() {
        let response = rejection(AdmissionError::Concurrent);
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(response.headers().get(RETRY_AFTER).is_none());
    }
}
