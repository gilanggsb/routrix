use std::{
    collections::{HashMap, VecDeque},
    fmt,
    future::Future,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri};
use http_body_util::{BodyExt, Full, LengthLimitError};
use hyper::body::Bytes;
use rustls::{ClientConfig, RootCertStore};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{TlsConnector, rustls::pki_types::ServerName};
use url::{Host, Url};

use crate::security::{MAX_REDIRECTS, REDACTED, is_non_public_ip, parse_and_validate_url_base};

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const DEFAULT_MAX_STREAM_BYTES: usize = 8 * 1024 * 1024;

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

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait DnsResolver: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, Result<Vec<IpAddr>, OutboundError>>;
}

#[derive(Debug, Default)]
pub struct SystemDnsResolver;

impl DnsResolver for SystemDnsResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, Result<Vec<IpAddr>, OutboundError>> {
        let bare = host.trim_end_matches('.').to_owned();
        Box::pin(async move {
            let addrs: Vec<IpAddr> = tokio::net::lookup_host((bare.as_str(), port))
                .await
                .map_err(|_| OutboundError::DnsFailed)?
                .map(|socket| socket.ip())
                .collect();
            if addrs.is_empty() {
                return Err(OutboundError::DnsFailed);
            }
            Ok(addrs)
        })
    }
}

/// Deterministic single-answer DNS resolver for offline and fixture tests.
#[derive(Debug, Clone, Default)]
pub struct StaticDnsResolver {
    records: HashMap<String, Vec<IpAddr>>,
}

impl StaticDnsResolver {
    pub fn new(records: Vec<(String, Vec<IpAddr>)>) -> Self {
        let map = records
            .into_iter()
            .map(|(host, ips)| (normalize_hostname(&host), ips))
            .collect();
        Self { records: map }
    }
}

impl DnsResolver for StaticDnsResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        _port: u16,
    ) -> BoxFuture<'a, Result<Vec<IpAddr>, OutboundError>> {
        let key = normalize_hostname(host);
        Box::pin(async move {
            let ips = self
                .records
                .get(&key)
                .filter(|ips| !ips.is_empty())
                .cloned()
                .ok_or(OutboundError::UnsafeUrl)?;
            Ok(ips)
        })
    }
}

/// Stateful per-hostname DNS sequence resolver for pinning and DNS-rebinding tests.
#[derive(Debug, Default)]
pub struct SequenceDnsResolver {
    queues: Mutex<HashMap<String, VecDeque<Vec<IpAddr>>>>,
    calls: Mutex<HashMap<String, usize>>,
}

impl SequenceDnsResolver {
    pub fn new(records: Vec<(String, Vec<Vec<IpAddr>>)>) -> Self {
        let map = records
            .into_iter()
            .map(|(host, answers)| (normalize_hostname(&host), VecDeque::from(answers)))
            .collect();
        Self {
            queues: Mutex::new(map),
            calls: Mutex::new(HashMap::new()),
        }
    }

    pub fn call_count(&self, host: &str) -> usize {
        let key = normalize_hostname(host);
        self.calls
            .lock()
            .ok()
            .and_then(|calls| calls.get(&key).copied())
            .unwrap_or(0)
    }
}

impl DnsResolver for SequenceDnsResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        _port: u16,
    ) -> BoxFuture<'a, Result<Vec<IpAddr>, OutboundError>> {
        let key = normalize_hostname(host);
        Box::pin(async move {
            {
                let mut calls = self.calls.lock().map_err(|_| OutboundError::DnsFailed)?;
                *calls.entry(key.clone()).or_insert(0) += 1;
            }
            let mut queues = self.queues.lock().map_err(|_| OutboundError::DnsFailed)?;
            let queue = queues.get_mut(&key).ok_or(OutboundError::UnsafeUrl)?;
            let next = if queue.len() > 1 {
                queue.pop_front()
            } else {
                queue.front().cloned()
            };
            next.filter(|ips| !ips.is_empty())
                .ok_or(OutboundError::UnsafeUrl)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedTarget {
    pub url: Url,
    pub pinned_addr: SocketAddr,
    pub host_header: String,
    pub server_name: String,
    pub origin_key: (String, String, u16),
}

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
    pub body: Vec<u8>,
    pub timeout: Option<Duration>,
    pub max_response_bytes: Option<usize>,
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
            body,
            timeout: None,
            max_response_bytes: None,
            proxy: None,
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::GET,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout: None,
            max_response_bytes: None,
            proxy: None,
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.headers = headers;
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

pub struct OutboundByteStream {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub final_url: String,
    pub rx: tokio::sync::mpsc::Receiver<Result<Bytes, OutboundError>>,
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

#[derive(Clone)]
pub struct OutboundClient {
    resolver: Arc<dyn DnsResolver>,
    config: OutboundClientConfig,
    tls_config: Arc<ClientConfig>,
    #[cfg(test)]
    test_loopback_ports: Vec<u16>,
}

impl fmt::Debug for OutboundClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundClient")
            .field("config", &self.config)
            .finish()
    }
}

impl OutboundClient {
    pub fn new(resolver: Arc<dyn DnsResolver>) -> Result<Self, OutboundError> {
        Self::with_config(resolver, OutboundClientConfig::default())
    }

    pub fn with_config(
        resolver: Arc<dyn DnsResolver>,
        mut config: OutboundClientConfig,
    ) -> Result<Self, OutboundError> {
        config.max_redirects = config.max_redirects.min(MAX_REDIRECTS);
        let tls_config = build_tls_client_config()?;
        Ok(Self {
            resolver,
            config,
            tls_config: Arc::new(tls_config),
            #[cfg(test)]
            test_loopback_ports: Vec::new(),
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test_loopback_ports(
        resolver: Arc<dyn DnsResolver>,
        config: OutboundClientConfig,
        allowed_ports: Vec<u16>,
    ) -> Self {
        let mut client = Self::with_config(resolver, config).expect("valid TLS client config");
        client.test_loopback_ports = allowed_ports;
        client
    }

    pub async fn validate_target(&self, raw_url: &str) -> Result<PinnedTarget, OutboundError> {
        #[cfg(test)]
        let allowed_ports = &self.test_loopback_ports;
        #[cfg(not(test))]
        let allowed_ports: &[u16] = &[];
        validate_and_resolve_inner(raw_url, self.resolver.as_ref(), allowed_ports).await
    }

    pub async fn execute(
        &self,
        request: OutboundRequest,
    ) -> Result<OutboundResponse, OutboundError> {
        let total_timeout = request.timeout.unwrap_or(self.config.request_timeout);
        let max_bytes = request
            .max_response_bytes
            .unwrap_or(self.config.max_response_bytes);
        timeout(total_timeout, async move {
            let initial_target = self.validate_target(&request.url).await?;
            self.execute_pinned_inner(initial_target, request, max_bytes)
                .await
        })
        .await
        .map_err(|_| OutboundError::Timeout)?
    }

    pub async fn execute_pinned(
        &self,
        initial_target: PinnedTarget,
        request: OutboundRequest,
    ) -> Result<OutboundResponse, OutboundError> {
        let total_timeout = request.timeout.unwrap_or(self.config.request_timeout);
        let max_bytes = request
            .max_response_bytes
            .unwrap_or(self.config.max_response_bytes);
        timeout(
            total_timeout,
            self.execute_pinned_inner(initial_target, request, max_bytes),
        )
        .await
        .map_err(|_| OutboundError::Timeout)?
    }

    pub async fn execute_stream(
        &self,
        request: OutboundRequest,
        idle_timeout: Option<Duration>,
    ) -> Result<OutboundByteStream, OutboundError> {
        let handshake_timeout = request.timeout.unwrap_or(self.config.request_timeout);
        let max_bytes = request
            .max_response_bytes
            .unwrap_or(DEFAULT_MAX_STREAM_BYTES);
        let chunk_idle = idle_timeout.unwrap_or(DEFAULT_STREAM_IDLE_TIMEOUT);
        let (response, conn_handle, final_url) = timeout(handshake_timeout, async move {
            let initial_target = self.validate_target(&request.url).await?;
            self.open_final_response(initial_target, request).await
        })
        .await
        .map_err(|_| OutboundError::Timeout)??;
        Ok(self.spawn_stream_pump(response, conn_handle, final_url, max_bytes, chunk_idle)?)
    }

    pub async fn execute_pinned_stream(
        &self,
        initial_target: PinnedTarget,
        request: OutboundRequest,
        idle_timeout: Option<Duration>,
    ) -> Result<OutboundByteStream, OutboundError> {
        let handshake_timeout = request.timeout.unwrap_or(self.config.request_timeout);
        let max_bytes = request
            .max_response_bytes
            .unwrap_or(DEFAULT_MAX_STREAM_BYTES);
        let chunk_idle = idle_timeout.unwrap_or(DEFAULT_STREAM_IDLE_TIMEOUT);

        let (response, conn_handle, final_url) = timeout(
            handshake_timeout,
            self.open_final_response(initial_target, request),
        )
        .await
        .map_err(|_| OutboundError::Timeout)??;

        self.spawn_stream_pump(response, conn_handle, final_url, max_bytes, chunk_idle)
    }

    fn spawn_stream_pump(
        &self,
        response: hyper::Response<hyper::body::Incoming>,
        conn_handle: tokio::task::JoinHandle<()>,
        final_url: String,
        max_bytes: usize,
        chunk_idle: Duration,
    ) -> Result<OutboundByteStream, OutboundError> {
        let status = response.status();
        let headers = response.headers().clone();
        if declared_content_length(&headers).is_some_and(|len| len > max_bytes) {
            conn_handle.abort();
            return Err(OutboundError::ResponseTooLarge);
        }

        let (tx, rx) = tokio::sync::mpsc::channel(16);
        let mut incoming = response.into_body();
        tokio::spawn(async move {
            let mut total_bytes = 0usize;
            loop {
                let next_frame = tokio::select! {
                    _ = tx.closed() => break,
                    frame = timeout(chunk_idle, incoming.frame()) => frame,
                };
                match next_frame {
                    Err(_) => {
                        let _ = tx.send(Err(OutboundError::Timeout)).await;
                        break;
                    }
                    Ok(None) => break,
                    Ok(Some(Err(_))) => {
                        let _ = tx.send(Err(OutboundError::HttpFailed)).await;
                        break;
                    }
                    Ok(Some(Ok(frame))) => {
                        if let Some(bytes) = frame.data_ref() {
                            total_bytes = total_bytes.saturating_add(bytes.len());
                            if total_bytes > max_bytes {
                                let _ = tx.send(Err(OutboundError::ResponseTooLarge)).await;
                                break;
                            }
                            if tx.send(Ok(bytes.clone())).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            drop(incoming);
            conn_handle.abort();
        });

        Ok(OutboundByteStream {
            status,
            headers,
            final_url,
            rx,
        })
    }

    async fn execute_pinned_inner(
        &self,
        initial_target: PinnedTarget,
        request: OutboundRequest,
        max_response_bytes: usize,
    ) -> Result<OutboundResponse, OutboundError> {
        let (response, conn_handle, final_url) =
            self.open_final_response(initial_target, request).await?;
        let status = response.status();
        let headers = response.headers().clone();

        if declared_content_length(&headers).is_some_and(|len| len > max_response_bytes) {
            conn_handle.abort();
            return Err(OutboundError::ResponseTooLarge);
        }

        let limited = http_body_util::Limited::new(response.into_body(), max_response_bytes);
        let collected = limited.collect().await;
        conn_handle.abort();
        let collected = collected.map_err(|err| {
            if err.is::<LengthLimitError>() {
                OutboundError::ResponseTooLarge
            } else {
                OutboundError::HttpFailed
            }
        })?;

        Ok(OutboundResponse {
            status,
            headers,
            body: collected.to_bytes().to_vec(),
            final_url,
        })
    }

    async fn open_final_response(
        &self,
        initial_target: PinnedTarget,
        request: OutboundRequest,
    ) -> Result<
        (
            hyper::Response<hyper::body::Incoming>,
            tokio::task::JoinHandle<()>,
            String,
        ),
        OutboundError,
    > {
        let mut method = request.method;
        let mut target = initial_target;
        let mut headers = request.headers;
        let mut body = request.body;
        let mut redirects_followed = 0usize;
        let proxy = request.proxy;

        loop {
            let (response, conn_handle) = self
                .send_single_hop_raw(&target, &method, &headers, &body, proxy.as_ref())
                .await?;

            if !is_redirect_status(response.status()) {
                return Ok((response, conn_handle, target.url.to_string()));
            }

            if redirects_followed >= self.config.max_redirects {
                conn_handle.abort();
                return Err(OutboundError::UnsafeUrl);
            }
            redirects_followed += 1;

            let location = response
                .headers()
                .get(axum::http::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            let status = response.status();
            drop(response);
            conn_handle.abort();

            let location = location.ok_or(OutboundError::HttpFailed)?;
            let next_url = target
                .url
                .join(&location)
                .map_err(|_| OutboundError::UnsafeUrl)?;
            let next_target = self.validate_target(next_url.as_str()).await?;

            if next_target.origin_key != target.origin_key {
                strip_sensitive_headers(&mut headers);
            }

            if (status == StatusCode::SEE_OTHER && !matches!(method, Method::GET | Method::HEAD))
                || (matches!(status, StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND)
                    && method == Method::POST)
            {
                method = Method::GET;
                body.clear();
                strip_body_headers(&mut headers);
            }

            target = next_target;
        }
    }

    /// Probes pinned TCP (+ TLS if `https://`) reachability to a validated proxy,
    /// and optionally verifies an HTTP `CONNECT` handshake when `connect_target` is supplied.
    pub async fn probe_proxy(
        &self,
        proxy: &OutboundProxyConfig,
        connect_target: Option<&PinnedTarget>,
    ) -> Result<(), OutboundError> {
        let tcp_stream = self.connect_pinned_tcp(&proxy.target).await?;
        if proxy.target.url.scheme() == "https" {
            let mut tls_stream = self.connect_tls(&proxy.target, tcp_stream).await?;
            if let Some(upstream) = connect_target {
                timeout(
                    self.config.connect_timeout,
                    perform_http_connect(&mut tls_stream, upstream, proxy.auth_header.as_deref()),
                )
                .await
                .map_err(|_| OutboundError::Timeout)??;
            }
            let _ = tls_stream.shutdown().await;
        } else {
            let mut tcp_stream = tcp_stream;
            if let Some(upstream) = connect_target {
                timeout(
                    self.config.connect_timeout,
                    perform_http_connect(&mut tcp_stream, upstream, proxy.auth_header.as_deref()),
                )
                .await
                .map_err(|_| OutboundError::Timeout)??;
            }
            let _ = tcp_stream.shutdown().await;
        }
        Ok(())
    }

    async fn connect_pinned_tcp(&self, target: &PinnedTarget) -> Result<TcpStream, OutboundError> {
        let tcp_stream = timeout(
            self.config.connect_timeout,
            TcpStream::connect(target.pinned_addr),
        )
        .await
        .map_err(|_| OutboundError::Timeout)?
        .map_err(|_| OutboundError::ConnectFailed)?;

        let peer = tcp_stream
            .peer_addr()
            .map_err(|_| OutboundError::ConnectFailed)?;
        if peer != target.pinned_addr {
            return Err(OutboundError::UnsafeUrl);
        }
        Ok(tcp_stream)
    }

    async fn connect_tls<IO>(
        &self,
        target: &PinnedTarget,
        stream: IO,
    ) -> Result<tokio_rustls::client::TlsStream<IO>, OutboundError>
    where
        IO: AsyncRead + AsyncWrite + Unpin,
    {
        let server_name = ServerName::try_from(target.server_name.clone())
            .map_err(|_| OutboundError::UnsafeUrl)?;
        let connector = TlsConnector::from(self.tls_config.clone());
        timeout(
            self.config.connect_timeout,
            connector.connect(server_name, stream),
        )
        .await
        .map_err(|_| OutboundError::Timeout)?
        .map_err(|_| OutboundError::TlsFailed)
    }

    async fn finish_upstream_http1<IO>(
        &self,
        stream: IO,
        target: &PinnedTarget,
        request: hyper::Request<Full<Bytes>>,
    ) -> Result<
        (
            hyper::Response<hyper::body::Incoming>,
            tokio::task::JoinHandle<()>,
        ),
        OutboundError,
    >
    where
        IO: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        if target.url.scheme() == "https" {
            let tls_stream = self.connect_tls(target, stream).await?;
            send_http1_raw(tls_stream, request).await
        } else {
            send_http1_raw(stream, request).await
        }
    }

    async fn send_single_hop_raw(
        &self,
        target: &PinnedTarget,
        method: &Method,
        headers: &[(String, String)],
        body: &[u8],
        proxy: Option<&OutboundProxyConfig>,
    ) -> Result<
        (
            hyper::Response<hyper::body::Incoming>,
            tokio::task::JoinHandle<()>,
        ),
        OutboundError,
    > {
        let request = build_hyper_request(target, method, headers, body)?;

        let Some(proxy_cfg) = proxy else {
            let tcp_stream = self.connect_pinned_tcp(target).await?;
            return self
                .finish_upstream_http1(tcp_stream, target, request)
                .await;
        };

        let proxy_tcp = self.connect_pinned_tcp(&proxy_cfg.target).await?;
        if proxy_cfg.target.url.scheme() == "https" {
            let mut proxy_tls = self.connect_tls(&proxy_cfg.target, proxy_tcp).await?;
            timeout(
                self.config.connect_timeout,
                perform_http_connect(&mut proxy_tls, target, proxy_cfg.auth_header.as_deref()),
            )
            .await
            .map_err(|_| OutboundError::Timeout)??;
            self.finish_upstream_http1(proxy_tls, target, request).await
        } else {
            let mut proxy_tcp = proxy_tcp;
            timeout(
                self.config.connect_timeout,
                perform_http_connect(&mut proxy_tcp, target, proxy_cfg.auth_header.as_deref()),
            )
            .await
            .map_err(|_| OutboundError::Timeout)??;
            self.finish_upstream_http1(proxy_tcp, target, request).await
        }
    }
}

async fn perform_http_connect<IO>(
    stream: &mut IO,
    upstream: &PinnedTarget,
    auth_header: Option<&str>,
) -> Result<(), OutboundError>
where
    IO: AsyncRead + AsyncWrite + Unpin,
{
    let host = upstream.url.host_str().ok_or(OutboundError::UnsafeUrl)?;
    let port = upstream
        .url
        .port_or_known_default()
        .ok_or(OutboundError::UnsafeUrl)?;
    if host.contains('\r') || host.contains('\n') {
        return Err(OutboundError::UnsafeUrl);
    }
    let authority = format!("{host}:{port}");
    let mut raw = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some(auth) = auth_header {
        if auth.contains('\r') || auth.contains('\n') {
            return Err(OutboundError::UnsafeUrl);
        }
        raw.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
    }
    raw.push_str("\r\n");

    stream
        .write_all(raw.as_bytes())
        .await
        .map_err(|_| OutboundError::ConnectFailed)?;
    stream
        .flush()
        .await
        .map_err(|_| OutboundError::ConnectFailed)?;

    let mut response_head = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while response_head.len() < 8192 {
        let read = stream
            .read(&mut byte)
            .await
            .map_err(|_| OutboundError::ConnectFailed)?;
        if read == 0 {
            return Err(OutboundError::ConnectFailed);
        }
        response_head.push(byte[0]);
        if response_head.ends_with(b"\r\n\r\n") {
            let head_str =
                std::str::from_utf8(&response_head).map_err(|_| OutboundError::HttpFailed)?;
            let status_line = head_str.lines().next().ok_or(OutboundError::HttpFailed)?;
            let status_code = parse_connect_status(status_line).ok_or(OutboundError::HttpFailed)?;
            if (200..300).contains(&status_code) {
                return Ok(());
            }
            return Err(OutboundError::ConnectFailed);
        }
    }
    Err(OutboundError::HttpFailed)
}

fn parse_connect_status(status_line: &str) -> Option<u16> {
    let rest = status_line
        .strip_prefix("HTTP/1.1 ")
        .or_else(|| status_line.strip_prefix("HTTP/1.0 "))?;
    let code_str = rest.get(0..3)?;
    code_str.parse::<u16>().ok()
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        out.push(TABLE[b0 >> 2] as char);
        out.push(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[b2 & 0x3f] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub async fn validate_and_resolve(
    raw_url: &str,
    resolver: &dyn DnsResolver,
) -> Result<PinnedTarget, OutboundError> {
    validate_and_resolve_inner(raw_url, resolver, &[]).await
}

async fn validate_and_resolve_inner(
    raw_url: &str,
    resolver: &dyn DnsResolver,
    test_loopback_ports: &[u16],
) -> Result<PinnedTarget, OutboundError> {
    let (parsed, bare_host) =
        parse_and_validate_url_base(raw_url).map_err(|_| OutboundError::UnsafeUrl)?;
    let scheme = parsed.scheme();
    let host = parsed.host_str().ok_or(OutboundError::UnsafeUrl)?;
    let port = parsed
        .port_or_known_default()
        .ok_or(OutboundError::UnsafeUrl)?;

    let resolved_ips = match parsed.host() {
        Some(Host::Ipv4(ip)) => {
            let addr = IpAddr::V4(ip);
            if !is_ip_allowed(addr, port, test_loopback_ports) {
                return Err(OutboundError::UnsafeUrl);
            }
            vec![addr]
        }
        Some(Host::Ipv6(ip)) => {
            let addr = IpAddr::V6(ip);
            if !is_ip_allowed(addr, port, test_loopback_ports) {
                return Err(OutboundError::UnsafeUrl);
            }
            vec![addr]
        }
        Some(Host::Domain(_)) => {
            let ips = resolver.resolve(&bare_host, port).await?;
            if ips.is_empty() {
                return Err(OutboundError::UnsafeUrl);
            }
            for ip in &ips {
                if !is_ip_allowed(*ip, port, test_loopback_ports) {
                    return Err(OutboundError::UnsafeUrl);
                }
            }
            ips
        }
        None => return Err(OutboundError::UnsafeUrl),
    };

    let pinned_addr = SocketAddr::new(resolved_ips[0], port);
    let host_header = match parsed.port() {
        Some(explicit_port) => format!("{host}:{explicit_port}"),
        None => host.to_owned(),
    };
    let server_name = bare_host.trim_matches(|c| c == '[' || c == ']').to_owned();
    let origin_key = (scheme.to_owned(), bare_host.to_ascii_lowercase(), port);

    Ok(PinnedTarget {
        url: parsed,
        pinned_addr,
        host_header,
        server_name,
        origin_key,
    })
}

fn is_ip_allowed(ip: IpAddr, port: u16, test_loopback_ports: &[u16]) -> bool {
    if !is_non_public_ip(ip) {
        return true;
    }
    #[cfg(test)]
    {
        if ip.is_loopback() && test_loopback_ports.contains(&port) {
            return true;
        }
    }
    let _ = port;
    let _ = test_loopback_ports;
    false
}

fn normalize_hostname(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

#[allow(deprecated)]
fn build_tls_client_config() -> Result<ClientConfig, OutboundError> {
    let mut root_store = RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| OutboundError::TlsFailed)
        .map(|builder| {
            builder
                .with_root_certificates(root_store)
                .with_no_client_auth()
        })
}

fn build_hyper_request(
    target: &PinnedTarget,
    method: &Method,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<hyper::Request<Full<Bytes>>, OutboundError> {
    let path_and_query = match target.url.query() {
        Some(query) => format!("{}?{query}", target.url.path()),
        None => target.url.path().to_owned(),
    };
    let uri: Uri = path_and_query
        .parse()
        .map_err(|_| OutboundError::UnsafeUrl)?;
    let mut builder = hyper::Request::builder().method(method.clone()).uri(uri);

    let host_value =
        HeaderValue::from_str(&target.host_header).map_err(|_| OutboundError::UnsafeUrl)?;
    builder = builder.header(axum::http::header::HOST, host_value);
    builder = builder.header(axum::http::header::CONNECTION, "close");

    for (name, value) in headers {
        let header_name =
            HeaderName::from_bytes(name.as_bytes()).map_err(|_| OutboundError::HttpFailed)?;
        if header_name == axum::http::header::HOST
            || header_name == axum::http::header::CONNECTION
            || header_name == axum::http::header::CONTENT_LENGTH
        {
            continue;
        }
        let header_value = HeaderValue::from_str(value).map_err(|_| OutboundError::HttpFailed)?;
        builder = builder.header(header_name, header_value);
    }

    if !body.is_empty() {
        builder = builder.header(axum::http::header::CONTENT_LENGTH, body.len().to_string());
    }

    builder
        .body(Full::new(Bytes::copy_from_slice(body)))
        .map_err(|_| OutboundError::HttpFailed)
}

fn declared_content_length(headers: &HeaderMap) -> Option<usize> {
    headers
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<usize>().ok())
}

async fn send_http1_raw<IO>(
    stream: IO,
    request: hyper::Request<Full<Bytes>>,
) -> Result<
    (
        hyper::Response<hyper::body::Incoming>,
        tokio::task::JoinHandle<()>,
    ),
    OutboundError,
>
where
    IO: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let io = hyper_util::rt::TokioIo::new(stream);
    let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
        .await
        .map_err(|_| OutboundError::HttpFailed)?;
    let conn_handle = tokio::spawn(async move {
        let _ = conn.await;
    });

    let response = match sender.send_request(request).await {
        Ok(resp) => resp,
        Err(_) => {
            conn_handle.abort();
            return Err(OutboundError::HttpFailed);
        }
    };
    Ok((response, conn_handle))
}

fn is_redirect_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}

fn strip_sensitive_headers(headers: &mut Vec<(String, String)>) {
    headers.retain(|(name, _)| {
        let lower = name.to_ascii_lowercase();
        !matches!(
            lower.as_str(),
            "authorization"
                | "proxy-authorization"
                | "cookie"
                | "cookie2"
                | "x-api-key"
                | "api-key"
        ) && !lower.starts_with("x-routrix-")
    });
}

fn strip_body_headers(headers: &mut Vec<(String, String)>) {
    headers.retain(|(name, _)| {
        let lower = name.to_ascii_lowercase();
        !matches!(lower.as_str(), "content-type" | "content-length")
    });
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    fn public_ip() -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))
    }

    async fn spawn_http_once_server(
        responses: Vec<String>,
    ) -> (u16, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_clone = Arc::clone(&captured);
        let handle = tokio::spawn(async move {
            for response in responses {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let raw_req = String::from_utf8_lossy(&buf[..n]).to_string();
                captured_clone.lock().unwrap().push(raw_req);
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        (port, captured, handle)
    }

    #[tokio::test]
    async fn validate_and_resolve_pins_public_ip_and_rejects_mixed_or_private() {
        let resolver = StaticDnsResolver::new(vec![
            ("good.example".to_owned(), vec![public_ip()]),
            (
                "mixed.example".to_owned(),
                vec![public_ip(), IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))],
            ),
        ]);

        let pinned = validate_and_resolve("https://good.example/v1/models?x=1", &resolver)
            .await
            .unwrap();
        assert_eq!(pinned.pinned_addr, SocketAddr::new(public_ip(), 443));
        assert_eq!(pinned.host_header, "good.example");
        assert_eq!(pinned.server_name, "good.example");

        assert_eq!(
            validate_and_resolve("https://mixed.example/v1", &resolver)
                .await
                .unwrap_err(),
            OutboundError::UnsafeUrl
        );
        assert_eq!(
            validate_and_resolve("https://unknown.example/v1", &resolver)
                .await
                .unwrap_err(),
            OutboundError::UnsafeUrl
        );
        assert_eq!(
            validate_and_resolve("https://user:pass@good.example/v1", &resolver)
                .await
                .unwrap_err(),
            OutboundError::UnsafeUrl
        );
    }

    #[tokio::test]
    async fn tls_client_config_loads_webpki_roots() {
        let config = build_tls_client_config().unwrap();
        assert!(config.alpn_protocols.is_empty());
    }

    #[tokio::test]
    async fn single_hop_pins_dns_result_even_if_resolver_later_rebinds() {
        let (port, captured, handle) = spawn_http_once_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_owned(),
        ])
        .await;

        let resolver = Arc::new(SequenceDnsResolver::new(vec![(
            "rebind.example".to_owned(),
            vec![
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
                vec![IpAddr::V4(Ipv4Addr::new(10, 0, 0, 9))],
            ],
        )]));

        let client = OutboundClient::for_test_loopback_ports(
            resolver.clone(),
            OutboundClientConfig::default(),
            vec![port],
        );

        let response = client
            .execute(OutboundRequest::get(format!(
                "http://rebind.example:{port}/health"
            )))
            .await
            .unwrap();
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.body, b"ok");
        assert_eq!(resolver.call_count("rebind.example"), 1);

        let recorded = captured.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert!(recorded[0].contains(&format!("host: rebind.example:{port}")));
        handle.abort();
    }

    #[tokio::test]
    async fn redirect_to_disallowed_target_and_rebinding_hop_fail_closed() {
        let (good_port, _captured, good_handle) = spawn_http_once_server(vec![
            "HTTP/1.1 302 Found\r\nLocation: http://10.0.0.1/metadata\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            "HTTP/1.1 302 Found\r\nLocation: http://rebind-hop.example:80/next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
        ])
        .await;

        let resolver = Arc::new(SequenceDnsResolver::new(vec![
            (
                "start.example".to_owned(),
                vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]],
            ),
            (
                "rebind-hop.example".to_owned(),
                vec![vec![IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))]],
            ),
        ]));
        let client = OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![good_port],
        );

        let err1 = client
            .execute(OutboundRequest::get(format!(
                "http://start.example:{good_port}/a"
            )))
            .await
            .unwrap_err();
        assert_eq!(err1, OutboundError::UnsafeUrl);

        let err2 = client
            .execute(OutboundRequest::get(format!(
                "http://start.example:{good_port}/b"
            )))
            .await
            .unwrap_err();
        assert_eq!(err2, OutboundError::UnsafeUrl);

        good_handle.abort();
    }

    #[tokio::test]
    async fn cross_origin_redirect_strips_sensitive_headers_and_enforces_max_hops() {
        let (port_b, captured_b, handle_b) = spawn_http_once_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ndone".to_owned(),
        ])
        .await;
        let (port_a, captured_a, handle_a) = spawn_http_once_server(vec![format!(
            "HTTP/1.1 302 Found\r\nLocation: http://b.example:{port_b}/final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )])
        .await;

        let resolver = Arc::new(SequenceDnsResolver::new(vec![
            (
                "a.example".to_owned(),
                vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]],
            ),
            (
                "b.example".to_owned(),
                vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]],
            ),
        ]));
        let client = OutboundClient::for_test_loopback_ports(
            resolver.clone(),
            OutboundClientConfig::default(),
            vec![port_a, port_b],
        );

        let request = OutboundRequest::get(format!("http://a.example:{port_a}/start"))
            .with_headers(vec![
                ("Authorization".to_owned(), "Bearer secret-token".to_owned()),
                ("Cookie".to_owned(), "session=abc".to_owned()),
                ("X-Api-Key".to_owned(), "top-secret".to_owned()),
                ("X-Routrix-Custom".to_owned(), "internal".to_owned()),
                ("X-Safe-Header".to_owned(), "keep-me".to_owned()),
            ]);
        let req_debug = format!("{request:?}");
        assert!(!req_debug.contains("secret-token"));
        assert!(!req_debug.contains("session=abc"));
        assert!(!req_debug.contains("top-secret"));

        let response = client.execute(request).await.unwrap();
        let res_debug = format!("{response:?}");
        assert!(!res_debug.contains("done"));
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.body, b"done");
        assert_eq!(resolver.call_count("a.example"), 1);
        assert_eq!(resolver.call_count("b.example"), 1);

        let req_a = &captured_a.lock().unwrap()[0].to_ascii_lowercase();
        assert!(req_a.contains("authorization: bearer secret-token"));

        let req_b = &captured_b.lock().unwrap()[0].to_ascii_lowercase();
        assert!(!req_b.contains("authorization:"));
        assert!(!req_b.contains("cookie:"));
        assert!(!req_b.contains("x-api-key:"));
        assert!(!req_b.contains("x-routrix-custom:"));
        assert!(req_b.contains("x-safe-header: keep-me"));

        handle_a.abort();
        handle_b.abort();
    }

    #[tokio::test]
    async fn redirect_loop_exceeding_max_hops_is_rejected() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://loop.example:{port}/next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let resolver = Arc::new(StaticDnsResolver::new(vec![(
            "loop.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        )]));
        let client = OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![port],
        );

        let err = client
            .execute(OutboundRequest::get(format!(
                "http://loop.example:{port}/start"
            )))
            .await
            .unwrap_err();
        assert_eq!(err, OutboundError::UnsafeUrl);
        handle.abort();
    }

    #[tokio::test]
    async fn response_size_limit_and_request_timeout_fail_closed() {
        let (oversize_port, _cap1, h1) = spawn_http_once_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n01234567890123456789"
                .to_owned(),
        ])
        .await;

        let slow_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let slow_port = slow_listener.local_addr().unwrap().port();
        let h2 = tokio::spawn(async move {
            let Ok((_socket, _)) = slow_listener.accept().await else {
                return;
            };
            tokio::time::sleep(Duration::from_secs(2)).await;
        });

        let resolver = Arc::new(StaticDnsResolver::new(vec![(
            "wire.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        )]));
        let client = OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![oversize_port, slow_port],
        );

        let err_big = client
            .execute(
                OutboundRequest::get(format!("http://wire.example:{oversize_port}/big"))
                    .with_max_response_bytes(16),
            )
            .await
            .unwrap_err();
        assert_eq!(err_big, OutboundError::ResponseTooLarge);

        let err_timeout = client
            .execute(
                OutboundRequest::get(format!("http://wire.example:{slow_port}/slow"))
                    .with_timeout(Duration::from_millis(50)),
            )
            .await
            .unwrap_err();
        assert_eq!(err_timeout, OutboundError::Timeout);

        h1.abort();
        h2.abort();
    }

    #[tokio::test]
    async fn outbound_stream_enforces_pinning_idle_timeout_size_cap_and_disconnect_abort() {
        // 1. Streaming delivers chunks cleanly, debug redacts headers.
        let (ok_port, _cap_ok, h_ok) = spawn_http_once_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n14\r\ndata: {\"delta\":\"a\"}\n\r\n1\r\n\n\r\n0\r\n\r\n"
                .to_owned(),
        ])
        .await;

        // 2. Idle timeout fires when stream pauses between chunks.
        let idle_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let idle_port = idle_listener.local_addr().unwrap().port();
        let h_idle = tokio::spawn(async move {
            let Ok((mut socket, _)) = idle_listener.accept().await else {
                return;
            };
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let _ = socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n6\r\nhello\n\r\n")
                .await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        });

        // 3. Disconnect abort notifies upstream socket closure quickly.
        let disc_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let disc_port = disc_listener.local_addr().unwrap().port();
        let (closed_tx, closed_rx) = tokio::sync::oneshot::channel::<()>();
        let h_disc = tokio::spawn(async move {
            let Ok((mut socket, _)) = disc_listener.accept().await else {
                return;
            };
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let _ = socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: start\n\n",
                )
                .await;
            let mut drain = [0u8; 64];
            while let Ok(n) = socket.read(&mut drain).await {
                if n == 0 {
                    break;
                }
            }
            let _ = closed_tx.send(());
        });

        // 4. Size cap aborts oversized stream.
        let (big_port, _cap_big, h_big) = spawn_http_once_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 32\r\nConnection: close\r\n\r\n01234567890123456789012345678901"
                .to_owned(),
        ])
        .await;

        let resolver = Arc::new(StaticDnsResolver::new(vec![(
            "stream.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        )]));
        let client = OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![ok_port, idle_port, disc_port, big_port],
        );

        let mut ok_stream = client
            .execute_stream(
                OutboundRequest::post(
                    format!("http://stream.example:{ok_port}/v1/chat/completions"),
                    br#"{"stream":true}"#.to_vec(),
                )
                .with_headers(vec![(
                    "Authorization".to_owned(),
                    "Bearer top-secret".to_owned(),
                )]),
                Some(Duration::from_secs(1)),
            )
            .await
            .unwrap();
        let stream_debug = format!("{ok_stream:?}");
        assert!(!stream_debug.contains("top-secret"));
        let mut collected = Vec::new();
        while let Some(chunk) = ok_stream.rx.recv().await {
            collected.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(
            String::from_utf8(collected).unwrap(),
            "data: {\"delta\":\"a\"}\n\n"
        );

        let mut idle_stream = client
            .execute_stream(
                OutboundRequest::get(format!("http://stream.example:{idle_port}/idle")),
                Some(Duration::from_millis(60)),
            )
            .await
            .unwrap();
        let first = idle_stream.rx.recv().await.unwrap().unwrap();
        assert_eq!(first.as_ref(), b"hello\n");
        let second = idle_stream.rx.recv().await.unwrap();
        assert_eq!(second, Err(OutboundError::Timeout));

        let mut disc_stream = client
            .execute_stream(
                OutboundRequest::get(format!("http://stream.example:{disc_port}/disc")),
                Some(Duration::from_secs(5)),
            )
            .await
            .unwrap();
        let _ = disc_stream.rx.recv().await.unwrap().unwrap();
        drop(disc_stream);
        tokio::time::timeout(Duration::from_millis(400), closed_rx)
            .await
            .expect("dropping stream should close upstream socket")
            .unwrap();

        let big_res = client
            .execute_stream(
                OutboundRequest::get(format!("http://stream.example:{big_port}/big"))
                    .with_max_response_bytes(16),
                None,
            )
            .await;
        assert!(matches!(big_res, Err(OutboundError::ResponseTooLarge)));

        assert_eq!(
            client
                .execute_stream(OutboundRequest::get("http://127.0.0.1:9/blocked"), None)
                .await
                .unwrap_err(),
            OutboundError::UnsafeUrl
        );

        h_ok.abort();
        h_idle.abort();
        h_disc.abort();
        h_big.abort();
    }

    #[tokio::test]
    async fn http_connect_proxy_tunnel_forwards_request_redacts_auth_and_enforces_ssrf() {
        use tokio::io::{AsyncBufReadExt, BufReader};

        let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_port = upstream_listener.local_addr().unwrap().port();
        let (seen_upstream_tx, seen_upstream_rx) = tokio::sync::oneshot::channel::<String>();
        let h_up = tokio::spawn(async move {
            let (mut sock, _) = upstream_listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).await.unwrap();
            let _ = seen_upstream_tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
            sock.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
            )
            .await
            .unwrap();
            let _ = sock.shutdown().await;
        });

        let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_port = proxy_listener.local_addr().unwrap().port();
        let (seen_proxy_auth_tx, seen_proxy_auth_rx) =
            tokio::sync::oneshot::channel::<Option<String>>();
        let h_proxy = tokio::spawn(async move {
            let (sock, _) = proxy_listener.accept().await.unwrap();
            let mut reader = BufReader::new(sock);
            let mut request_line = String::new();
            reader.read_line(&mut request_line).await.unwrap();
            assert!(request_line.starts_with(&format!("CONNECT upstream.example:{upstream_port}")));

            let mut proxy_auth = None;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("proxy-authorization")
                {
                    proxy_auth = Some(v.trim().to_owned());
                }
            }
            let _ = seen_proxy_auth_tx.send(proxy_auth);

            let mut client_sock = reader.into_inner();
            client_sock
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .unwrap();

            let mut target_sock = TcpStream::connect(("127.0.0.1", upstream_port))
                .await
                .unwrap();
            let _ = tokio::io::copy_bidirectional(&mut client_sock, &mut target_sock).await;
        });

        let resolver = Arc::new(StaticDnsResolver::new(vec![
            (
                "upstream.example".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
            (
                "proxy.example".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
        ]));
        let client = OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![upstream_port, proxy_port],
        );

        let proxy_target = client
            .validate_target(&format!("http://proxy.example:{proxy_port}"))
            .await
            .unwrap();
        let proxy_cfg = OutboundProxyConfig::with_basic_auth(
            proxy_target,
            Some("proxy-user"),
            Some("proxy-secret-pass"),
        )
        .unwrap();
        assert!(!format!("{proxy_cfg:?}").contains("proxy-secret-pass"));
        assert!(!format!("{proxy_cfg:?}").contains("cHJveHktdXNlcjpwcm94eS1zZWNyZXQtcGFzcw=="));

        let req = OutboundRequest::post(
            format!("http://upstream.example:{upstream_port}/v1/chat/completions"),
            b"{\"hello\":1}".to_vec(),
        )
        .with_proxy(proxy_cfg.clone());
        let resp = client.execute(req).await.unwrap();
        assert_eq!(resp.status, StatusCode::OK);
        assert_eq!(resp.body, b"{\"ok\":true}");

        let proxy_auth_seen = seen_proxy_auth_rx.await.unwrap().unwrap();
        assert_eq!(
            proxy_auth_seen,
            "Basic cHJveHktdXNlcjpwcm94eS1zZWNyZXQtcGFzcw=="
        );
        let upstream_seen = seen_upstream_rx.await.unwrap();
        assert!(
            !upstream_seen
                .to_ascii_lowercase()
                .contains("proxy-authorization")
        );

        // Upstream SSRF is still blocked even when a valid proxy is configured.
        let ssrf_via_proxy =
            OutboundRequest::get("http://169.254.169.254/latest/meta-data").with_proxy(proxy_cfg);
        assert_eq!(
            client.execute(ssrf_via_proxy).await.unwrap_err(),
            OutboundError::UnsafeUrl
        );

        h_proxy.abort();
        h_up.abort();
    }
}
