//! Retry and resume around one download try (see `download::fetch_once`).
//!
//! Network errors, 5xx answers and a body that ends early are retried, with a pause between tries. The partial
//! file is kept between tries so the next one can resume. Any other error, and the final
//! failure, removes it.

use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use super::{
    download::{DownloadError, fetch_once},
    manifest::Asset,
};
use crate::shared::outbound::OutboundClient;

/// Pause before each retry (retry `n` waits `BACKOFF[n - 1]`).
pub const BACKOFF: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(10),
];
/// Retries after the first try, so 4 tries in all.
pub const MAX_RETRIES: usize = BACKOFF.len();
const POLL: Duration = Duration::from_millis(50);

/// Downloads `asset` to `dest`, resuming after a dropped connection. `backoff[n]` is the
/// pause before try `n + 2`. On any final error the file is removed.
pub async fn fetch(
    client: &OutboundClient,
    asset: &Asset,
    allow_http: bool,
    dest: &Path,
    cancel: &AtomicBool,
    backoff: &[Duration],
    progress: impl Fn(u64),
) -> Result<String, DownloadError> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        let result = fetch_once(client, asset, allow_http, dest, cancel, &progress).await;
        let error = match result {
            Ok(sum) => return Ok(sum),
            Err(error) => error,
        };
        if error == DownloadError::BadRange {
            // The server would not resume. Start over, without using up a try.
            let _ = std::fs::remove_file(dest);
            attempt -= 1;
            continue;
        }
        let pause = backoff.get(attempt - 1).copied().unwrap_or_default();
        if !error.retryable() || attempt > MAX_RETRIES {
            let _ = std::fs::remove_file(dest);
            return Err(error);
        }
        if let Err(cancelled) = rest(pause, cancel).await {
            let _ = std::fs::remove_file(dest);
            return Err(cancelled);
        }
    }
}

/// Waits `pause`, but wakes up at once when the job is cancelled.
async fn rest(pause: Duration, cancel: &AtomicBool) -> Result<(), DownloadError> {
    let end = tokio::time::Instant::now() + pause;
    while tokio::time::Instant::now() < end {
        if cancel.load(Ordering::SeqCst) {
            return Err(DownloadError::Cancelled);
        }
        tokio::time::sleep(POLL.min(end - tokio::time::Instant::now())).await;
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(DownloadError::Cancelled);
    }
    Ok(())
}
