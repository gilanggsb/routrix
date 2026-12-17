//! Reverse proxies whose `X-Forwarded-For` header names the real client.
//!
//! Behind a reverse proxy every request reaches the server from the proxy's
//! address, so the per-client login lockout would share one bucket for every
//! client. When the TCP peer is one of the configured proxies, the client is
//! taken from `X-Forwarded-For` instead: the rightmost address that is not a
//! trusted proxy itself. The header is ignored for any other peer, because a
//! client that reaches the server directly can write anything in it.

use std::{fmt, net::IpAddr};

use axum::http::HeaderMap;

/// At most this many `X-Forwarded-For` entries are read, from the right.
const MAX_FORWARDED_ENTRIES: usize = 32;

/// One IP address or CIDR block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IpBlock {
    network: IpAddr,
    prefix: u8,
}

impl IpBlock {
    fn parse(raw: &str) -> Result<Self, String> {
        let (address, prefix) = match raw.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix)),
            None => (raw, None),
        };
        let network = address
            .parse::<IpAddr>()
            .map_err(|_| format!("invalid trusted proxy {raw:?}: expected an IP or CIDR"))?
            .to_canonical();
        let max = if network.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            None => max,
            Some(prefix) => prefix
                .parse::<u8>()
                .ok()
                .filter(|prefix| *prefix <= max)
                .ok_or_else(|| format!("invalid prefix length in trusted proxy {raw:?}"))?,
        };
        if prefix == 0 {
            return Err(format!(
                "trusted proxy {raw:?} matches every address; list the proxy's own address or subnet"
            ));
        }
        Ok(Self { network, prefix })
    }

    fn contains(&self, address: IpAddr) -> bool {
        match (self.network, address.to_canonical()) {
            (IpAddr::V4(network), IpAddr::V4(address)) => {
                let mask = u32::MAX << (32 - u32::from(self.prefix));
                u32::from(network) & mask == u32::from(address) & mask
            }
            (IpAddr::V6(network), IpAddr::V6(address)) => {
                let mask = u128::MAX << (128 - u32::from(self.prefix));
                u128::from(network) & mask == u128::from(address) & mask
            }
            _ => false,
        }
    }
}

impl fmt::Display for IpBlock {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.network, self.prefix)
    }
}

/// The configured reverse proxies; empty means none is trusted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies {
    blocks: Vec<IpBlock>,
}

impl TrustedProxies {
    /// Parses a list of IPs or CIDR blocks separated by commas or spaces, such
    /// as `172.30.27.2` or `10.0.0.0/8, fd00::/8`. An empty list trusts nothing.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let blocks = raw
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|entry| !entry.is_empty())
            .map(IpBlock::parse)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { blocks })
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub fn contains(&self, address: IpAddr) -> bool {
        self.blocks.iter().any(|block| block.contains(address))
    }

    /// The client named by `X-Forwarded-For`, read from the right and skipping
    /// trusted proxies. `None` when the header is missing or its rightmost
    /// untrusted entry is not an IP address.
    pub(crate) fn forwarded_client(&self, headers: &HeaderMap) -> Option<IpAddr> {
        let mut entries = Vec::new();
        for value in headers.get_all("x-forwarded-for") {
            let value = value.to_str().ok()?;
            entries.extend(value.split(',').map(str::trim));
        }
        let mut last_trusted = None;
        for entry in entries.into_iter().rev().take(MAX_FORWARDED_ENTRIES) {
            let address = entry.parse::<IpAddr>().ok()?.to_canonical();
            if !self.contains(address) {
                return Some(address);
            }
            last_trusted = Some(address);
        }
        last_trusted
    }
}

impl fmt::Display for TrustedProxies {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, block) in self.blocks.iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            write!(formatter, "{block}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn ip(raw: &str) -> IpAddr {
        raw.parse().unwrap()
    }

    fn forwarded(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append("x-forwarded-for", HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    #[test]
    fn parses_addresses_and_blocks_and_rejects_bad_input() {
        let proxies = TrustedProxies::parse("172.30.27.2, 10.0.0.0/8 fd00::/8").unwrap();
        assert_eq!(proxies.to_string(), "172.30.27.2/32, 10.0.0.0/8, fd00::/8");
        assert!(TrustedProxies::parse("").unwrap().is_empty());
        assert!(TrustedProxies::parse("  ,  ").unwrap().is_empty());
        for bad in [
            "nope",
            "10.0.0.0/33",
            "fd00::/129",
            "10.0.0.0/x",
            "0.0.0.0/0",
            "::/0",
        ] {
            assert!(
                TrustedProxies::parse(bad).is_err(),
                "{bad} should be rejected"
            );
        }
    }

    #[test]
    fn contains_matches_by_prefix_and_family_including_mapped_ipv4() {
        let proxies = TrustedProxies::parse("172.30.27.0/24, fd00::/8").unwrap();
        assert!(proxies.contains(ip("172.30.27.2")));
        assert!(proxies.contains(ip("::ffff:172.30.27.9")));
        assert!(!proxies.contains(ip("172.30.28.2")));
        assert!(proxies.contains(ip("fd12::1")));
        assert!(!proxies.contains(ip("2001:db8::1")));
        assert!(!TrustedProxies::default().contains(ip("127.0.0.1")));
    }

    #[test]
    fn forwarded_client_takes_the_rightmost_untrusted_entry() {
        let proxies = TrustedProxies::parse("172.30.27.2, 10.1.0.0/16").unwrap();
        // A client-written entry on the left cannot win over what the proxy appended.
        assert_eq!(
            proxies.forwarded_client(&forwarded(&["6.6.6.6, 203.0.113.7"])),
            Some(ip("203.0.113.7"))
        );
        // Chained trusted proxies are skipped.
        assert_eq!(
            proxies.forwarded_client(&forwarded(&["203.0.113.7, 10.1.2.3"])),
            Some(ip("203.0.113.7"))
        );
        // Several header lines read as one list.
        assert_eq!(
            proxies.forwarded_client(&forwarded(&["6.6.6.6", "2001:db8::5"])),
            Some(ip("2001:db8::5"))
        );
        assert_eq!(proxies.forwarded_client(&HeaderMap::new()), None);
        assert_eq!(
            proxies.forwarded_client(&forwarded(&["6.6.6.6, not-an-ip"])),
            None
        );
        assert_eq!(
            proxies.forwarded_client(&forwarded(&["10.1.0.9"])),
            Some(ip("10.1.0.9"))
        );
    }
}
