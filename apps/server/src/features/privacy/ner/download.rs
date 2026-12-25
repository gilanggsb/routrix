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
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncWriteExt},
};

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
    /// The body ended before the pinned size. Worth a retry (resumes).
    Incomplete,
    HashMismatch,
    /// The URL, or a redirect, left the allowed hosts or used plain http.
    HostNotAllowed,
    Network,
    /// The server answered 5xx. Worth a retry.
    Server,
    /// The server refused the request (4xx and other non-success). Not retried.
    Http,
    /// The server did not honor the resume request. The caller restarts from zero.
    BadRange,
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
            Self::Network | Self::BadRange => {
                "The download failed. Check the connection and try again."
            }
            Self::Server => "The download server had a problem. Try again later.",
            Self::Http => "The download server refused the request.",
            Self::Disk => "The file could not be saved on disk.",
        }
    }

    /// A network error, a 5xx answer or a body that ended early is worth another try.
    pub fn retryable(&self) -> bool {
        matches!(self, Self::Network | Self::Server | Self::Incomplete)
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

/// One download try of `asset` into `dest`. `progress` gets the bytes in the file so far.
///
/// If `dest` already holds a prefix, the request asks for the rest (`Range`). Only a `206`
/// with a matching `Content-Range` is appended; a plain `200` restarts the file; any other
/// answer returns `BadRange`. The prefix is hashed again before new bytes are added. The
/// file is left in place on error, so the caller decides whether to resume or delete it.
/// Returns the SHA-256 hex of the whole file.
pub async fn fetch_once(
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
    let mut offset = std::fs::metadata(dest).map_or(0, |m| m.len());
    if offset >= asset.size {
        let _ = std::fs::remove_file(dest);
        offset = 0;
    }
    let mut headers = vec![("user-agent".to_owned(), "routrix-ner".to_owned())];
    if offset > 0 {
        headers.push(("range".to_owned(), format!("bytes={offset}-")));
    }
    let request = OutboundRequest::get(asset.url.clone())
        .with_headers(headers)
        .with_timeout(HANDSHAKE_TIMEOUT)
        .with_max_response_bytes(size);
    let mut stream = client
        .with_redirect_allow(allow)
        .execute_stream(request, Some(IDLE_TIMEOUT))
        .await?;
    let target = match open_target(&stream, dest, offset, asset.size).await {
        Ok(target) => target,
        Err(error) => {
            stream.finish_cleanup().await;
            return Err(error);
        }
    };
    let outcome = pump(&mut stream, target, asset.size, cancel, progress).await;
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

/// Where the body goes: the open file, the hash so far, and the bytes already in the file.
struct Target {
    file: File,
    digest: Context,
    start: u64,
}

/// Checks the answer and opens the file: append for a valid `206`, otherwise from zero.
async fn open_target(
    stream: &OutboundByteStream,
    dest: &Path,
    offset: u64,
    size: u64,
) -> Result<Target, DownloadError> {
    let status = stream.status.as_u16();
    if status >= 500 {
        return Err(DownloadError::Server);
    }
    if offset > 0 && status == 416 {
        return Err(DownloadError::BadRange);
    }
    if !stream.status.is_success() {
        return Err(DownloadError::Http);
    }
    if offset > 0 && status == 206 && content_range_ok(stream, offset, size) {
        let mut options = OpenOptions::new();
        options.append(true);
        let file = options.open(dest).map_err(|_| DownloadError::Disk)?;
        let digest = hash_prefix(dest, offset).await?;
        return Ok(Target {
            file: File::from_std(file),
            digest,
            start: offset,
        });
    }
    if offset > 0 && status != 200 {
        return Err(DownloadError::BadRange);
    }
    // A fresh file, or the server ignored `Range` and sends the whole body again.
    let _ = std::fs::remove_file(dest);
    Ok(Target {
        file: File::from_std(create_new(dest)?),
        digest: Context::new(&SHA256),
        start: 0,
    })
}

/// True when `Content-Range` is exactly `bytes <offset>-<size-1>/<size>`.
fn content_range_ok(stream: &OutboundByteStream, offset: u64, size: u64) -> bool {
    let Some(value) = stream
        .headers
        .get("content-range")
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    value.trim() == format!("bytes {offset}-{}/{size}", size - 1)
}

/// Hashes the first `len` bytes of the file.
async fn hash_prefix(path: &Path, len: u64) -> Result<Context, DownloadError> {
    let mut digest = Context::new(&SHA256);
    let mut file = File::open(path).await.map_err(|_| DownloadError::Disk)?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut left = len;
    while left > 0 {
        let want = usize::try_from(left).map_or(buf.len(), |l| l.min(buf.len()));
        let n = file
            .read(&mut buf[..want])
            .await
            .map_err(|_| DownloadError::Disk)?;
        if n == 0 {
            return Err(DownloadError::Disk);
        }
        digest.update(&buf[..n]);
        left -= n as u64;
    }
    Ok(digest)
}

/// Writes the body to the file and hashes it. Returns the file size and the SHA-256 hex.
async fn pump(
    stream: &mut OutboundByteStream,
    target: Target,
    size: u64,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<(u64, String), DownloadError> {
    let Target {
        mut file,
        mut digest,
        start,
    } = target;
    let mut written = start;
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
        if written + chunk.len() as u64 > size {
            return Err(DownloadError::TooLarge);
        }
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
