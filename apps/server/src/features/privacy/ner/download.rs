//! Streaming download of one pinned file into a new temp file.
//!
//! Only the pinned URL is fetched. A redirect may only go to a host the asset lists, over
//! https. The body is hashed while it is written and cut off at the pinned size.

use std::{
    fs::OpenOptions,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use ring::digest::{Context, SHA256};
use tokio::{fs::File, io::AsyncWriteExt};

use super::manifest::Asset;
use crate::shared::outbound::{
    OutboundByteStream, OutboundClient, OutboundError, OutboundRequest, RedirectAllow,
};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const CANCEL_POLL: Duration = Duration::from_millis(100);

#[derive(Debug, PartialEq, Eq)]
pub enum DownloadError {
    Cancelled,
    /// More bytes than the pinned size.
    TooLarge,
    /// The body ended before the pinned size.
    Incomplete,
    HashMismatch,
    /// The URL, or a redirect, left the allowed hosts or used plain http.
    HostNotAllowed,
    Network,
    Disk,
}

impl DownloadError {
    /// Plain words for the status, never a URL or a raw error.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Cancelled => "The download was cancelled.",
            Self::TooLarge => "The file is larger than expected. The download was stopped.",
            Self::Incomplete => "The download ended early. Try again.",
            Self::HashMismatch => "The file did not match its checksum. It was removed.",
            Self::HostNotAllowed => "The download was sent to a host that is not allowed.",
            Self::Network => "The download failed. Check the connection and try again.",
            Self::Disk => "The file could not be saved on disk.",
        }
    }
}

impl From<OutboundError> for DownloadError {
    fn from(error: OutboundError) -> Self {
        match error {
            OutboundError::ResponseTooLarge => Self::TooLarge,
            OutboundError::UnsafeUrl => Self::HostNotAllowed,
            _ => Self::Network,
        }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads `asset` to `dest` (must not exist). `progress` gets the bytes written so far.
/// On any error the file is removed. Returns the SHA-256 hex of the body.
pub async fn fetch(
    client: &OutboundClient,
    asset: &Asset,
    allow_http: bool,
    dest: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<String, DownloadError> {
    let result = fetch_inner(client, asset, allow_http, dest, cancel, progress).await;
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

async fn fetch_inner(
    client: &OutboundClient,
    asset: &Asset,
    allow_http: bool,
    dest: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<String, DownloadError> {
    let allow = RedirectAllow {
        hosts: asset.hosts.clone(),
        allow_http,
    };
    let first = url::Url::parse(&asset.url).map_err(|_| DownloadError::HostNotAllowed)?;
    if !allow.permits(&first) {
        return Err(DownloadError::HostNotAllowed);
    }
    let size = usize::try_from(asset.size).map_err(|_| DownloadError::TooLarge)?;
    let request = OutboundRequest::get(asset.url.clone())
        .with_headers(vec![("user-agent".to_owned(), "routrix-ner".to_owned())])
        .with_timeout(HANDSHAKE_TIMEOUT)
        .with_max_response_bytes(size);
    let mut stream = client
        .with_redirect_allow(allow)
        .execute_stream(request, Some(IDLE_TIMEOUT))
        .await?;
    if !stream.status.is_success() {
        return Err(DownloadError::Network);
    }
    let file = File::from_std(create_new(dest)?);
    let outcome = pump(&mut stream, file, cancel, progress).await;
    stream.finish_cleanup().await;
    let (written, sum) = outcome?;
    if written != asset.size {
        return Err(DownloadError::Incomplete);
    }
    if sum != asset.sha256 {
        return Err(DownloadError::HashMismatch);
    }
    Ok(sum)
}

/// Writes the body to `file` and hashes it. Returns the byte count and the SHA-256 hex.
async fn pump(
    stream: &mut OutboundByteStream,
    mut file: File,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<(u64, String), DownloadError> {
    let mut digest = Context::new(&SHA256);
    let mut written = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(DownloadError::Cancelled);
        }
        let chunk = match tokio::time::timeout(CANCEL_POLL, stream.rx.recv()).await {
            Err(_) => continue,
            Ok(None) => break,
            Ok(Some(Err(error))) => return Err(error.into()),
            Ok(Some(Ok(bytes))) => bytes,
        };
        digest.update(&chunk);
        written += chunk.len() as u64;
        file.write_all(&chunk)
            .await
            .map_err(|_| DownloadError::Disk)?;
        progress(written);
    }
    file.flush().await.map_err(|_| DownloadError::Disk)?;
    file.sync_all().await.map_err(|_| DownloadError::Disk)?;
    Ok((written, hex(digest.finish().as_ref())))
}

fn create_new(path: &Path) -> Result<std::fs::File, DownloadError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map_err(|_| DownloadError::Disk)
}
