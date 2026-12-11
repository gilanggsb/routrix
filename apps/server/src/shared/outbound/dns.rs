use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::Mutex,
};

use url::{Host, Url};

use crate::shared::security::{is_non_public_ip, parse_and_validate_url_base};

use super::OutboundError;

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
            self.records
                .get(&key)
                .filter(|ips| !ips.is_empty())
                .cloned()
                .ok_or(OutboundError::UnsafeUrl)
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

pub async fn validate_and_resolve(
    raw_url: &str,
    resolver: &dyn DnsResolver,
) -> Result<PinnedTarget, OutboundError> {
    validate_and_resolve_inner(raw_url, resolver, &[]).await
}

pub(super) async fn validate_and_resolve_inner(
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
    let resolved_ips =
        resolve_allowed_ips(&parsed, &bare_host, port, resolver, test_loopback_ports).await?;

    let host_header = match parsed.port() {
        Some(explicit_port) => format!("{host}:{explicit_port}"),
        None => host.to_owned(),
    };
    let server_name = bare_host.trim_matches(|c| c == '[' || c == ']').to_owned();
    let origin_key = (scheme.to_owned(), bare_host.to_ascii_lowercase(), port);

    Ok(PinnedTarget {
        url: parsed,
        pinned_addr: SocketAddr::new(resolved_ips[0], port),
        host_header,
        server_name,
        origin_key,
    })
}

async fn resolve_allowed_ips(
    parsed: &Url,
    bare_host: &str,
    port: u16,
    resolver: &dyn DnsResolver,
    test_loopback_ports: &[u16],
) -> Result<Vec<IpAddr>, OutboundError> {
    match parsed.host() {
        Some(Host::Ipv4(ip)) => check_literal_ip(IpAddr::V4(ip), port, test_loopback_ports),
        Some(Host::Ipv6(ip)) => check_literal_ip(IpAddr::V6(ip), port, test_loopback_ports),
        Some(Host::Domain(_)) => {
            let ips = resolver.resolve(bare_host, port).await?;
            if ips.is_empty()
                || ips
                    .iter()
                    .any(|ip| !is_ip_allowed(*ip, port, test_loopback_ports))
            {
                return Err(OutboundError::UnsafeUrl);
            }
            Ok(ips)
        }
        None => Err(OutboundError::UnsafeUrl),
    }
}

fn check_literal_ip(
    addr: IpAddr,
    port: u16,
    test_loopback_ports: &[u16],
) -> Result<Vec<IpAddr>, OutboundError> {
    is_ip_allowed(addr, port, test_loopback_ports)
        .then(|| vec![addr])
        .ok_or(OutboundError::UnsafeUrl)
}

fn is_ip_allowed(ip: IpAddr, port: u16, test_loopback_ports: &[u16]) -> bool {
    if !is_non_public_ip(ip) {
        return true;
    }
    #[cfg(test)]
    if ip.is_loopback() && test_loopback_ports.contains(&port) {
        return true;
    }
    let _ = (port, test_loopback_ports);
    false
}

fn normalize_hostname(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}
