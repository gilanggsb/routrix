use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

use super::{MAX_REDIRECTS, SecurityError};

/// Deterministic resolver used by the SSRF policy. Real DNS lookups are never
/// performed; callers inject a mapping from hostname to addresses. A hostname
/// missing from the mapping fails closed.
pub struct Resolver {
    fixture: Vec<(String, Vec<IpAddr>)>,
}

impl Resolver {
    pub fn new(fixture: Vec<(String, Vec<IpAddr>)>) -> Self {
        Self {
            fixture: fixture
                .into_iter()
                .map(|(host, addresses)| (host.to_ascii_lowercase(), addresses))
                .collect(),
        }
    }

    fn lookup(&self, hostname: &str) -> Result<&[IpAddr], SecurityError> {
        let addresses = self
            .fixture
            .iter()
            .find(|(name, _)| name == &hostname.to_ascii_lowercase())
            .map(|(_, addresses)| addresses.as_slice())
            .ok_or(SecurityError::UnsafeUrl)?;
        if addresses.is_empty() {
            return Err(SecurityError::UnsafeUrl);
        }
        Ok(addresses)
    }
}

/// A URL validated against a resolver-backed SSRF policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedUrl {
    url: Url,
}

impl AllowedUrl {
    pub fn url(&self) -> &Url {
        &self.url
    }
}

pub fn parse_and_validate_url_base(value: &str) -> Result<(Url, String), SecurityError> {
    if value.split_once("://").is_none() {
        return Err(SecurityError::UnsafeUrl);
    }
    let parsed = Url::parse(value).map_err(|_| SecurityError::UnsafeUrl)?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
        return Err(SecurityError::UnsafeUrl);
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(SecurityError::UnsafeUrl);
    }
    let bare_host = {
        let bare = parsed
            .host_str()
            .ok_or(SecurityError::UnsafeUrl)?
            .trim_end_matches('.');
        if bare.is_empty()
            || bare.eq_ignore_ascii_case("localhost")
            || bare.to_ascii_lowercase().ends_with(".localhost")
        {
            return Err(SecurityError::UnsafeUrl);
        }
        bare.to_owned()
    };
    Ok((parsed, bare_host))
}

fn validate_with(
    value: &str,
    resolver: Option<&Resolver>,
    allow_unresolved_domain: bool,
) -> Result<AllowedUrl, SecurityError> {
    let (parsed, bare_host) = parse_and_validate_url_base(value)?;
    match parsed.host() {
        Some(Host::Ipv4(ip)) if is_non_public_ip(IpAddr::V4(ip)) => Err(SecurityError::UnsafeUrl),
        Some(Host::Ipv6(ip)) if is_non_public_ip(IpAddr::V6(ip)) => Err(SecurityError::UnsafeUrl),
        Some(Host::Ipv4(_)) | Some(Host::Ipv6(_)) => Ok(AllowedUrl { url: parsed }),
        Some(Host::Domain(_)) => {
            validate_domain_addresses(&bare_host, resolver, allow_unresolved_domain)?;
            Ok(AllowedUrl { url: parsed })
        }
        None => Err(SecurityError::UnsafeUrl),
    }
}

fn validate_domain_addresses(
    bare_host: &str,
    resolver: Option<&Resolver>,
    allow_unresolved_domain: bool,
) -> Result<(), SecurityError> {
    let Some(resolver) = resolver else {
        return if allow_unresolved_domain {
            Ok(())
        } else {
            Err(SecurityError::UnsafeUrl)
        };
    };
    if resolver
        .lookup(bare_host)?
        .iter()
        .any(|ip| is_non_public_ip(*ip))
    {
        return Err(SecurityError::UnsafeUrl);
    }
    Ok(())
}

pub fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_multicast()
                || ip.is_documentation()
                || ip.is_unspecified()
                || ip.octets()[0] == 0
                || in_ipv4_range(ip, [100, 64, 0, 0], 10)
                || in_ipv4_range(ip, [198, 18, 0, 0], 15)
                || in_ipv4_range(ip, [240, 0, 0, 0], 4)
        }
        // Ruling: default-deny IPv6. Only documented globally-routable unicast
        // (2000::/3) is allowed, minus reserved/documentation/6to4 ranges.
        IpAddr::V6(ip) => {
            !(in_ipv6_range(ip, 0x2000u128 << 112, 3)
                && !in_ipv6_range(ip, 0x2001_0000u128 << 96, 23)
                && !in_ipv6_range(ip, 0x2001_0db8u128 << 96, 32)
                && !in_ipv6_range(ip, 0x2002_0000u128 << 96, 16))
        }
    }
}

/// Inclusive CIDR membership for `prefix` bits of a network base address.
fn in_ipv4_range(ip: Ipv4Addr, base: [u8; 4], prefix: u32) -> bool {
    if prefix == 0 {
        return true;
    }
    let mask = u32::MAX << (32 - prefix);
    (u32::from(ip) & mask) == (u32::from(Ipv4Addr::from(base)) & mask)
}

/// Inclusive CIDR membership for IPv6, with `base` as the full 128-bit
/// network address whose top `prefix` bits are significant.
fn in_ipv6_range(ip: Ipv6Addr, base: u128, prefix: u32) -> bool {
    if prefix == 0 {
        return true;
    }
    let mask = u128::MAX << (128 - prefix);
    (u128::from(ip) & mask) == (base & mask)
}

/// Literal and syntactic URL validation used at storage boundaries before
/// async DNS resolution runs on the transport boundary.
pub fn validate_url_literal(value: &str) -> Result<AllowedUrl, SecurityError> {
    validate_with(value, None, true)
}

/// Save-boundary validation: every hostname must resolve through the injected
/// deterministic resolver to only public addresses. No DNS or network access.
pub fn validate_url_for_save(
    value: &str,
    resolver: &Resolver,
) -> Result<AllowedUrl, SecurityError> {
    validate_with(value, Some(resolver), false)
}

/// Use-boundary validation shares the same core as save validation.
pub fn validate_url_for_use(value: &str, resolver: &Resolver) -> Result<AllowedUrl, SecurityError> {
    validate_with(value, Some(resolver), false)
}

/// Redirect policy: the target URL is revalidated with the same core, and the
/// chain public -> public is capped and public -> internal is rejected.
pub fn validate_redirect_chain(
    initial: &AllowedUrl,
    redirects: &[&str],
    resolver: &Resolver,
) -> Result<AllowedUrl, SecurityError> {
    if redirects.len() > MAX_REDIRECTS {
        return Err(SecurityError::UnsafeUrl);
    }
    let mut current = initial.clone();
    for target in redirects {
        current = validate_with(target, Some(resolver), false)?;
    }
    Ok(current)
}
