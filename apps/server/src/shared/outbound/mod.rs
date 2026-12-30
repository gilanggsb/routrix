//! SSRF-hardened outbound HTTP(S) client with DNS pinning, redirect validation,
//! streaming body limits, and `HTTP CONNECT` proxy tunneling.

pub(crate) mod cleanup;
mod dns;
mod http_client;
mod proxy;
mod request_builder;
mod stream_pump;
#[cfg(test)]
mod tests;
mod types;

use std::{fmt, sync::Arc, time::Duration};

use rustls::ClientConfig;
use tokio::{sync::oneshot, task::JoinHandle, time::timeout};

use crate::shared::security::MAX_REDIRECTS;
use cleanup::ConnectionTracker;

pub use dns::{
    BoxFuture, DnsResolver, PinnedTarget, SequenceDnsResolver, StaticDnsResolver,
    SystemDnsResolver, validate_and_resolve,
};
pub use types::{
    OutboundByteStream, OutboundClientConfig, OutboundError, OutboundProxyConfig, OutboundRequest,
    OutboundResponse, RedirectAllow,
};

pub(super) const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
pub(super) const DEFAULT_MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const DEFAULT_MAX_STREAM_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct OutboundClient {
    pub(super) resolver: Arc<dyn DnsResolver>,
    pub(super) config: OutboundClientConfig,
    pub(super) tls_config: Arc<ClientConfig>,
    /// When set, every redirect hop must pass this check (host list, https).
    pub(super) redirect_allow: Option<Arc<RedirectAllow>>,
    #[cfg(test)]
    pub(super) test_loopback_ports: Vec<u16>,
    #[cfg(test)]
    pub(super) termination_barrier: Option<cleanup::TestBarrier>,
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
        let tls_config = request_builder::build_tls_client_config()?;
        Ok(Self {
            resolver,
            config,
            tls_config: Arc::new(tls_config),
            redirect_allow: None,
            #[cfg(test)]
            test_loopback_ports: Vec::new(),
            #[cfg(test)]
            termination_barrier: None,
        })
    }

    /// A copy of this client that follows a redirect only to a host the policy allows.
    pub fn with_redirect_allow(&self, allow: RedirectAllow) -> Self {
        let mut client = self.clone();
        client.redirect_allow = Some(Arc::new(allow));
        client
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

    #[cfg(test)]
    pub(crate) fn with_test_barrier(mut self, barrier: cleanup::TestBarrier) -> Self {
        self.termination_barrier = Some(barrier);
        self
    }

    pub async fn validate_target(&self, raw_url: &str) -> Result<PinnedTarget, OutboundError> {
        #[cfg(test)]
        let allowed_ports = &self.test_loopback_ports;
        #[cfg(not(test))]
        let allowed_ports: &[u16] = &[];
        dns::validate_and_resolve_inner(raw_url, self.resolver.as_ref(), allowed_ports).await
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
            self.execute_pinned_inner(initial_target, request, max_bytes, total_timeout)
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
            self.execute_pinned_inner(initial_target, request, max_bytes, total_timeout),
        )
        .await
        .map_err(|_| OutboundError::Timeout)?
    }

    async fn supervise_open(
        &self,
        initial_target: Option<PinnedTarget>,
        request: OutboundRequest,
        tracker: ConnectionTracker,
        timeout_duration: Duration,
    ) -> Result<
        (
            hyper::Response<hyper::body::Incoming>,
            cleanup::ConnectionTask,
            String,
        ),
        OutboundError,
    > {
        let (mut result_tx, result_rx) = oneshot::channel();
        let client = self.clone();
        tokio::spawn(async move {
            let operation_tracker = tracker.clone();
            let mut operation: JoinHandle<_> = tokio::spawn(async move {
                let target = match initial_target {
                    Some(target) => target,
                    None => client.validate_target(&request.url).await?,
                };
                client
                    .open_final_response(target, request, operation_tracker)
                    .await
            });
            let outcome = tokio::select! {
                _ = result_tx.closed() => None,
                result = timeout(timeout_duration, &mut operation) => Some(result),
            };
            match outcome {
                Some(Ok(Ok(Ok(response)))) => {
                    if let Err(response) = result_tx.send(Ok(response)) {
                        drop(response);
                        tracker.wait_idle().await;
                    }
                }
                Some(Ok(Ok(Err(error)))) => {
                    tracker.wait_idle().await;
                    let _ = result_tx.send(Err(error));
                }
                Some(Ok(Err(_))) => {
                    tracker.wait_idle().await;
                    let _ = result_tx.send(Err(OutboundError::HttpFailed));
                }
                Some(Err(_)) => {
                    operation.abort();
                    let _ = operation.await;
                    tracker.wait_idle().await;
                    let _ = result_tx.send(Err(OutboundError::Timeout));
                }
                None => {
                    operation.abort();
                    let _ = operation.await;
                    tracker.wait_idle().await;
                    let _ = result_tx.send(Err(OutboundError::HttpFailed));
                }
            }
        });
        result_rx.await.unwrap_or(Err(OutboundError::HttpFailed))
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
        let (response, conn_handle, final_url) = self
            .supervise_open(None, request, ConnectionTracker::new(), handshake_timeout)
            .await?;
        self.spawn_stream_pump(response, conn_handle, final_url, max_bytes, chunk_idle)
            .await
    }

    pub(crate) async fn execute_pinned_stream(
        &self,
        initial_target: PinnedTarget,
        request: OutboundRequest,
        idle_timeout: Option<Duration>,
        owner: Option<Arc<dyn Send + Sync>>,
    ) -> Result<OutboundByteStream, OutboundError> {
        let handshake_timeout = request.timeout.unwrap_or(self.config.request_timeout);
        let max_bytes = request
            .max_response_bytes
            .unwrap_or(DEFAULT_MAX_STREAM_BYTES);
        let chunk_idle = idle_timeout.unwrap_or(DEFAULT_STREAM_IDLE_TIMEOUT);
        #[cfg(not(test))]
        let tracker = ConnectionTracker::with_owner(owner);
        #[cfg(test)]
        let tracker =
            ConnectionTracker::with_owner_and_test_barrier(owner, self.termination_barrier.clone());
        let (response, conn_handle, final_url) = self
            .supervise_open(Some(initial_target), request, tracker, handshake_timeout)
            .await?;
        self.spawn_stream_pump(response, conn_handle, final_url, max_bytes, chunk_idle)
            .await
    }
}
