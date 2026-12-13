//! SSRF-hardened outbound HTTP(S) client with DNS pinning, redirect validation,
//! streaming body limits, and `HTTP CONNECT` proxy tunneling.

mod cleanup;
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
use tokio::time::timeout;

use crate::shared::security::MAX_REDIRECTS;
use cleanup::ConnectionTracker;

pub use dns::{
    BoxFuture, DnsResolver, PinnedTarget, SequenceDnsResolver, StaticDnsResolver,
    SystemDnsResolver, validate_and_resolve,
};
pub use types::{
    OutboundByteStream, OutboundClientConfig, OutboundError, OutboundProxyConfig, OutboundRequest,
    OutboundResponse,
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
    #[cfg(test)]
    pub(super) test_loopback_ports: Vec<u16>,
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
        self.spawn_stream_pump(
            response,
            conn_handle,
            final_url,
            max_bytes,
            chunk_idle,
            ConnectionTracker::new(),
        )
        .await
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
        self.spawn_stream_pump(
            response,
            conn_handle,
            final_url,
            max_bytes,
            chunk_idle,
            ConnectionTracker::new(),
        )
        .await
    }
}
