use std::{fmt, sync::Arc, time::Duration};

use axum::http::{HeaderMap, Method, StatusCode};
use hyper::body::Bytes;

use crate::shared::security::{MAX_REDIRECTS, REDACTED};

use super::{
    DEFAULT_CONNECT_TIMEOUT, DEFAULT_MAX_RESPONSE_BYTES, DEFAULT_REQUEST_TIMEOUT, PinnedTarget,
    proxy::base64_encode,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundError {
    UnsafeUrl,
    DnsFailed,
    ConnectFailed,
    TlsFailed,
    Timeout,
    ResponseTooLarge,
    HttpFailed,
}

impl fmt::Display for OutboundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnsafeUrl => "outbound URL blocked by SSRF policy",
            Self::DnsFailed => "outbound DNS resolution failed",
            Self::ConnectFailed => "outbound connection failed",
            Self::TlsFailed => "outbound TLS handshake failed",
            Self::Timeout => "outbound request timed out",
            Self::ResponseTooLarge => "outbound response exceeded size limit",
            Self::HttpFailed => "outbound HTTP exchange failed",
        })
    }
}

impl std::error::Error for OutboundError {}

#[derive(Debug, Clone)]
pub struct OutboundClientConfig {
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
    pub max_response_bytes: usize,
    pub max_redirects: usize,
}

impl Default for OutboundClientConfig {
    fn default() -> Self {
        Self {
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            max_redirects: MAX_REDIRECTS,
        }
    }
}

/// Limits where a redirect may lead: only to these hosts (an exact name or a subdomain of
/// it), and only over https unless `allow_http` is set (tests).
#[derive(Debug, Clone, Default)]
pub struct RedirectAllow {
    pub hosts: Vec<String>,
    pub allow_http: bool,
}

impl RedirectAllow {
    pub fn permits(&self, url: &url::Url) -> bool {
        let scheme_ok = url.scheme() == "https" || (self.allow_http && url.scheme() == "http");
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        scheme_ok
            && self
                .hosts
                .iter()
                .any(|h| host == *h || host.ends_with(&format!(".{h}")))
    }
}

#[derive(Clone)]
pub struct OutboundProxyConfig {
    pub target: PinnedTarget,
    pub auth_header: Option<String>,
}

impl fmt::Debug for OutboundProxyConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundProxyConfig")
            .field("target", &self.target)
            .field("auth_header", &self.auth_header.as_ref().map(|_| REDACTED))
            .finish()
    }
}

impl OutboundProxyConfig {
    pub fn new(target: PinnedTarget) -> Self {
        Self {
            target,
            auth_header: None,
        }
    }

    pub fn with_basic_auth(
        target: PinnedTarget,
        username: Option<&str>,
        password: Option<&str>,
    ) -> Result<Self, OutboundError> {
        let user = username.unwrap_or("").trim();
        let pass = password.unwrap_or("");
        if user.is_empty() && pass.is_empty() {
            return Ok(Self::new(target));
        }
        if user.contains(':')
            || user.contains('\r')
            || user.contains('\n')
            || pass.contains('\r')
            || pass.contains('\n')
        {
            return Err(OutboundError::UnsafeUrl);
        }
        let encoded = base64_encode(format!("{user}:{pass}").as_bytes());
        Ok(Self {
            target,
            auth_header: Some(format!("Basic {encoded}")),
        })
    }
}

#[derive(Clone)]
pub struct OutboundRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// Names in `headers` that a redirect to another origin must drop.
    pub private_header_names: Vec<String>,
    pub body: Vec<u8>,
    pub timeout: Option<Duration>,
    pub max_response_bytes: Option<usize>,
    pub max_redirects: Option<usize>,
    pub proxy: Option<OutboundProxyConfig>,
}

impl fmt::Debug for OutboundRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &REDACTED)
            .field("body", &REDACTED)
            .field("timeout", &self.timeout)
            .field("max_response_bytes", &self.max_response_bytes)
            .field("max_redirects", &self.max_redirects)
            .field("proxy", &self.proxy)
            .finish()
    }
}

impl OutboundRequest {
    pub fn post(url: impl Into<String>, body: Vec<u8>) -> Self {
        Self {
            method: Method::POST,
            url: url.into(),
            headers: Vec::new(),
            private_header_names: Vec::new(),
            body,
            timeout: None,
            max_response_bytes: None,
            max_redirects: None,
            proxy: None,
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::GET,
            url: url.into(),
            headers: Vec::new(),
            private_header_names: Vec::new(),
            body: Vec::new(),
            timeout: None,
            max_response_bytes: None,
            max_redirects: None,
            proxy: None,
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.headers = headers;
        self
    }

    /// Appends user-defined headers. Call after `with_headers`.
    pub fn with_custom_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.private_header_names
            .extend(headers.iter().map(|(name, _)| name.clone()));
        self.headers.extend(headers);
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn with_max_response_bytes(mut self, max_bytes: usize) -> Self {
        self.max_response_bytes = Some(max_bytes);
        self
    }

    pub fn with_max_redirects(mut self, max_redirects: usize) -> Self {
        self.max_redirects = Some(max_redirects);
        self
    }

    pub fn with_proxy(mut self, proxy: OutboundProxyConfig) -> Self {
        self.proxy = Some(proxy);
        self
    }
}

#[derive(Clone)]
pub struct OutboundResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
    pub final_url: String,
}

impl fmt::Debug for OutboundResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundResponse")
            .field("status", &self.status)
            .field("headers", &REDACTED)
            .field("body_len", &self.body.len())
            .field("final_url", &self.final_url)
            .finish()
    }
}

pub struct OutboundByteStream {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub final_url: String,
    pub rx: tokio::sync::mpsc::Receiver<Result<Bytes, OutboundError>>,
    pub(crate) cleanup: Option<tokio::task::JoinHandle<()>>,
    pub(crate) cleanup_owner: Option<Arc<dyn Send + Sync>>,
}

impl Drop for OutboundByteStream {
    fn drop(&mut self) {
        self.rx.close();
        if let (Some(cleanup), Some(owner), Ok(handle)) = (
            self.cleanup.take(),
            self.cleanup_owner.take(),
            tokio::runtime::Handle::try_current(),
        ) {
            handle.spawn(async move {
                let _ = cleanup.await;
                drop(owner);
            });
        }
    }
}

impl OutboundByteStream {
    pub(crate) fn hold_until_cleanup(&mut self, owner: Arc<dyn Send + Sync>) {
        self.cleanup_owner = Some(owner);
    }

    pub(crate) async fn finish_cleanup(mut self) {
        self.rx.close();
        while self.rx.recv().await.is_some() {}
        if let Some(cleanup) = self.cleanup.as_mut()
            && let Err(error) = cleanup.await
        {
            crate::shared::console_log::console_log().push_stderr(
                crate::shared::console_log::LogEntry::error(
                    "outbound",
                    format!("stream cleanup task failed: {error}"),
                ),
            );
        }
        self.cleanup.take();
        self.cleanup_owner.take();
    }
}

impl fmt::Debug for OutboundByteStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundByteStream")
            .field("status", &self.status)
            .field("headers", &REDACTED)
            .field("final_url", &self.final_url)
            .finish()
    }
}
