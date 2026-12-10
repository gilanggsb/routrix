use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::Write,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::{Path, PathBuf},
};

use ring::{aead, rand::SecureRandom};
use url::{Host, Url};

pub const REDACTED: &str = "[REDACTED]";
const ENVELOPE_VERSION: u8 = 1;
pub const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecurityError {
    InvalidInput,
    InvalidToken,
    InvalidKey,
    AuthenticationFailed,
    UnsafeUrl,
    Io,
}

impl fmt::Display for SecurityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidInput => "invalid security input",
            Self::InvalidToken => "invalid CLI token",
            Self::InvalidKey => "invalid secret key",
            Self::AuthenticationFailed => "secret authentication failed",
            Self::UnsafeUrl => "unsafe URL",
            Self::Io => "secure file operation failed",
        })
    }
}

impl std::error::Error for SecurityError {}

#[derive(Clone)]
pub struct CliTokenVerifier {
    configured: String,
}

impl CliTokenVerifier {
    pub fn new(configured: &str) -> Result<Self, SecurityError> {
        if configured.is_empty() {
            return Err(SecurityError::InvalidInput);
        }
        Ok(Self {
            configured: configured.to_owned(),
        })
    }

    /// `values` represents all values received for the authentication header.
    /// More than one value is rejected, including duplicate values.
    pub fn verify(&self, values: &[&str]) -> Result<(), SecurityError> {
        if values.len() != 1 || values[0].is_empty() || values[0] != self.configured {
            return Err(SecurityError::InvalidToken);
        }
        Ok(())
    }
}

pub struct Redactor {
    secrets: Vec<String>,
}

impl<const N: usize> From<[&str; N]> for Redactor {
    fn from(secrets: [&str; N]) -> Self {
        Self::new(secrets)
    }
}

impl Redactor {
    pub fn new<const N: usize>(secrets: [&str; N]) -> Self {
        Self {
            secrets: secrets
                .into_iter()
                .filter(|secret| !secret.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }

    pub fn redact(&self, value: &str) -> String {
        self.secrets
            .iter()
            .fold(value.to_owned(), |redacted, secret| {
                redacted.replace(secret, REDACTED)
            })
    }
}

/// Versioned AES-256-GCM envelope (`ring::aead`, vetted AEAD). Layout:
/// version byte `1`, 12-byte random nonce, ciphertext, 16-byte tag.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretEnvelope {
    bytes: Vec<u8>,
}

impl SecretEnvelope {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl SecretEnvelope {
    const NONCE_LEN: usize = aead::NONCE_LEN;

    pub fn seal(plaintext: &str, key: &[u8]) -> Result<Self, SecurityError> {
        if plaintext.is_empty() || key.len() != aead::AES_256_GCM.key_len() {
            return Err(SecurityError::InvalidKey);
        }
        let mut nonce = [0u8; Self::NONCE_LEN];
        ring::rand::SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| SecurityError::InvalidKey)?;
        Self::seal_with_nonce(plaintext, key, &nonce)
    }

    fn seal_with_nonce(
        plaintext: &str,
        key: &[u8],
        nonce_bytes: &[u8; Self::NONCE_LEN],
    ) -> Result<Self, SecurityError> {
        let sealing_key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, key)
                .map_err(|_| SecurityError::InvalidKey)?,
        );
        let mut in_out = plaintext.as_bytes().to_vec();
        let tag = sealing_key
            .seal_in_place_separate_tag(
                aead::Nonce::assume_unique_for_key(*nonce_bytes),
                aead::Aad::from([ENVELOPE_VERSION]),
                &mut in_out,
            )
            .map_err(|_| SecurityError::InvalidKey)?;
        let mut bytes =
            Vec::with_capacity(1 + Self::NONCE_LEN + in_out.len() + aead::AES_256_GCM.tag_len());
        bytes.push(ENVELOPE_VERSION);
        bytes.extend_from_slice(nonce_bytes);
        bytes.extend_from_slice(&in_out);
        bytes.extend_from_slice(tag.as_ref());
        Ok(Self { bytes })
    }

    pub fn open(&self, key: &[u8]) -> Result<String, SecurityError> {
        if key.len() != aead::AES_256_GCM.key_len() {
            return Err(SecurityError::InvalidKey);
        }
        let (version, nonce_bytes, ciphertext_and_tag) = self.split_parts()?;
        if version != ENVELOPE_VERSION {
            return Err(SecurityError::AuthenticationFailed);
        }
        let opening_key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, key)
                .map_err(|_| SecurityError::InvalidKey)?,
        );
        let mut buffer = ciphertext_and_tag.to_vec();
        let plaintext = opening_key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(*nonce_bytes),
                aead::Aad::from([version]),
                &mut buffer,
            )
            .map_err(|_| SecurityError::AuthenticationFailed)?;
        String::from_utf8(plaintext.to_vec()).map_err(|_| SecurityError::AuthenticationFailed)
    }

    fn split_parts(&self) -> Result<(u8, &[u8; Self::NONCE_LEN], &[u8]), SecurityError> {
        let bytes = self.bytes.as_slice();
        let version = *bytes.first().ok_or(SecurityError::AuthenticationFailed)?;
        if bytes.len() < 1 + Self::NONCE_LEN + aead::AES_256_GCM.tag_len() {
            return Err(SecurityError::AuthenticationFailed);
        }
        let nonce_bytes: &[u8; Self::NONCE_LEN] = bytes[1..1 + Self::NONCE_LEN]
            .try_into()
            .map_err(|_| SecurityError::AuthenticationFailed)?;
        Ok((version, nonce_bytes, &bytes[1 + Self::NONCE_LEN..]))
    }
}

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
        let host = parsed.host_str().ok_or(SecurityError::UnsafeUrl)?;
        let bare = host.trim_end_matches('.');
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
        Some(Host::Ipv4(ip)) => {
            if is_non_public_ip(IpAddr::V4(ip)) {
                return Err(SecurityError::UnsafeUrl);
            }
        }
        Some(Host::Ipv6(ip)) => {
            if is_non_public_ip(IpAddr::V6(ip)) {
                return Err(SecurityError::UnsafeUrl);
            }
        }
        Some(Host::Domain(_)) => {
            if let Some(resolver) = resolver {
                for ip in resolver.lookup(&bare_host)? {
                    if is_non_public_ip(*ip) {
                        return Err(SecurityError::UnsafeUrl);
                    }
                }
            } else if !allow_unresolved_domain {
                return Err(SecurityError::UnsafeUrl);
            }
        }
        None => return Err(SecurityError::UnsafeUrl),
    }
    Ok(AllowedUrl { url: parsed })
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
        // (2000::/3) is allowed, minus the IETF-protocol/reserved 2001::/23
        // block (covering benchmarking 2001:2::/48 and ORCHID
        // 2001:10::/28 + 2001:20::/28), documentation 2001:db8::/32, and
        // deprecated 6to4 tunneling 2002::/16. Every other class fails closed:
        // loopback, unspecified, ULA fc00::/7, link-local fe80::/10,
        // deprecated site-local fec0::/10, multicast ff00::/8, and
        // IPv4-mapped/IPv4-compatible forms.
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

pub fn create_private_dir(path: &Path) -> Result<(), SecurityError> {
    reject_symlink(path)?;
    reject_symlink_ancestors(path)?;
    let mut accumulated = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                accumulated.push(component);
            }
            std::path::Component::Normal(part) => {
                accumulated.push(part);
                reject_symlink(&accumulated)?;
                match fs::symlink_metadata(&accumulated) {
                    Ok(metadata) if metadata.is_dir() => {}
                    Ok(_) => return Err(SecurityError::Io),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        fs::create_dir(&accumulated).map_err(|_| SecurityError::Io)?;
                        set_directory_mode(&accumulated)?;
                    }
                    Err(_) => return Err(SecurityError::Io),
                }
            }
            std::path::Component::CurDir | std::path::Component::ParentDir => {
                return Err(SecurityError::Io);
            }
        }
    }
    // Also enforce the policy when the requested directory already existed.
    set_directory_mode(path)
}

/// Validates that `path` contains no explicit traversal or symlinked component.
///
/// This std-based component walk is not atomic against concurrent ancestor
/// replacement. The final open performed by callers must still use
/// `O_NOFOLLOW` on Unix. Platforms without equivalent flags retain this check
/// but cannot provide the same final-component race resistance.
pub fn validate_private_path(path: &Path) -> Result<(), SecurityError> {
    reject_symlink(path)?;
    reject_symlink_ancestors(path)
}

/// Creates a new private file and refuses to reuse an existing destination.
/// On Unix, `create_new` plus mode `0600` and `O_NOFOLLOW` make the inode private
/// at creation before any bytes are written. On non-Unix platforms, `create_new`
/// still prevents reuse, but Unix permission bits and `O_NOFOLLOW` are not
/// available through the portable std API.
pub fn create_new_private_file(path: &Path, contents: &[u8]) -> Result<(), SecurityError> {
    validate_private_path(path)?;
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            create_private_dir(parent)?;
        }
        validate_private_path(parent)?;
    }

    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|_| SecurityError::Io)?
    };

    #[cfg(not(unix))]
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|_| SecurityError::Io)?;

    file.write_all(contents).map_err(|_| SecurityError::Io)?;
    file.sync_all().map_err(|_| SecurityError::Io)
}

/// Writes without following symlinks: an existing symlink at `path` or any
/// symlinked ancestor is rejected instead of being followed. The ancestor scan
/// and the open are not a single atomic step, so this is not race-free under
/// concurrent modification; the open itself still carries `O_NOFOLLOW` on Unix.
pub fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), SecurityError> {
    reject_symlink(path)?;
    reject_symlink_ancestors(path)?;
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            create_private_dir(parent)?;
            reject_symlink(parent)?;
        }
    }
    if path
        .symlink_metadata()
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(SecurityError::Io);
    }

    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|_| SecurityError::Io)?
    };

    #[cfg(not(unix))]
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(path)
        .map_err(|_| SecurityError::Io)?;

    set_file_mode(&file)?;
    file.write_all(contents).map_err(|_| SecurityError::Io)?;
    file.sync_all().map_err(|_| SecurityError::Io)
}

/// Rejects `path` when it is itself a symlink.
fn reject_symlink(path: &Path) -> Result<(), SecurityError> {
    if fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(SecurityError::Io);
    }
    Ok(())
}

/// Ruling: `.` and `..` components are rejected fail-closed instead of being
/// normalized away, so a path such as `safe/link/../target` cannot smuggle a
/// symlinked component past an ancestor scan. Callers must pass normalized
/// absolute or root-relative paths. Each ancestor component is then checked
/// individually by accumulating real components from the filesystem root, so
/// traversal cannot bypass a symlinked intermediate directory.
///
/// Not atomic against concurrent path swaps; callers requiring race-freedom
/// need OS-level guarantees beyond std.
fn reject_symlink_ancestors(path: &Path) -> Result<(), SecurityError> {
    use std::path::Component;
    // Components normalizes embedded `.` away, so inspect raw segments first.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        if path
            .as_os_str()
            .as_bytes()
            .split(|byte| *byte == b'/')
            .any(|part| part == b"." || part == b"..")
        {
            return Err(SecurityError::Io);
        }
    }
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => normalized.push(component),
            Component::CurDir | Component::ParentDir => {
                return Err(SecurityError::Io);
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    let mut accumulated = PathBuf::new();
    for component in normalized.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => accumulated.push(component),
            Component::Normal(part) => {
                accumulated.push(part);
                reject_symlink(&accumulated)?;
            }
            Component::CurDir | Component::ParentDir => {
                return Err(SecurityError::Io);
            }
        }
    }
    Ok(())
}

fn set_directory_mode(path: &Path) -> Result<(), SecurityError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| SecurityError::Io)?;
    }
    Ok(())
}

pub fn zeroize_bytes(bytes: &mut [u8]) {
    let ptr = bytes.as_mut_ptr();
    for offset in 0..bytes.len() {
        // Volatile write prevents the compiler from eliding secret zeroization.
        unsafe {
            ptr.add(offset).write_volatile(0);
        }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// Validates and opens an existing private file read-only without following
/// symlinks. On Unix, enforces exact `0600` permissions.
pub fn open_private_file_readonly(path: &Path) -> Result<File, SecurityError> {
    validate_private_path(path)?;
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|_| SecurityError::Io)?
    };
    #[cfg(not(unix))]
    let file = OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(|_| SecurityError::Io)?;

    let metadata = file.metadata().map_err(|_| SecurityError::Io)?;
    if !metadata.is_file() {
        return Err(SecurityError::Io);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o777 != 0o600 {
            return Err(SecurityError::Io);
        }
    }
    Ok(file)
}

/// Checks an optional private file path: returns `Ok(false)` when absent,
/// `Ok(true)` when present as a regular file with exact `0600` permissions on
/// Unix, and `Err(SecurityError::Io)` on symlinks, non-files, or loose modes.
pub fn verify_existing_private_file(path: &Path) -> Result<bool, SecurityError> {
    validate_private_path(path)?;
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(SecurityError::Io);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o777 != 0o600 {
                    return Err(SecurityError::Io);
                }
            }
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(SecurityError::Io),
    }
}

pub fn set_file_mode(file: &File) -> Result<(), SecurityError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| SecurityError::Io)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[cfg(unix)]
    use std::os::unix;

    fn resolver_with(entries: &[(&str, &[&str])]) -> Resolver {
        Resolver::new(
            entries
                .iter()
                .map(|(host, addresses)| {
                    (
                        (*host).to_owned(),
                        addresses.iter().map(|a| a.parse().unwrap()).collect(),
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn cli_token_rejects_missing_empty_forged_and_duplicate_values() {
        let verifier = CliTokenVerifier::new("configured-token").unwrap();
        assert!(verifier.verify(&[]).is_err());
        assert!(verifier.verify(&[""]).is_err());
        assert!(verifier.verify(&["forged-token"]).is_err());
        assert!(
            verifier
                .verify(&["configured-token", "configured-token"])
                .is_err()
        );
    }

    #[test]
    fn cli_token_accepts_only_the_opaque_configured_value() {
        let verifier = CliTokenVerifier::new("configured-token").unwrap();
        assert!(verifier.verify(&["configured-token"]).is_ok());
    }

    #[test]
    fn redaction_does_not_emit_secret() {
        let secret = "synthetic-secret-value";
        let redactor = Redactor::new([secret]);
        let output = redactor.redact(&format!("credential={secret}"));
        assert!(!output.contains(secret));
        assert!(output.contains(REDACTED));
    }

    #[test]
    fn aead_envelope_round_trips_with_nonce_and_version() {
        let nonce = [9u8; aead::NONCE_LEN];
        let envelope =
            SecretEnvelope::seal_with_nonce("synthetic-secret", &[7u8; 32], &nonce).unwrap();
        assert_eq!(envelope.bytes[0], ENVELOPE_VERSION);
        assert_eq!(&envelope.bytes[1..1 + aead::NONCE_LEN], &nonce);
        assert_eq!(envelope.open(&[7u8; 32]).unwrap(), "synthetic-secret");
    }

    #[test]
    fn aead_envelope_rejects_tampering_forgery_and_missing_key() {
        let envelope = SecretEnvelope::seal_with_nonce(
            "synthetic-secret",
            &[7u8; 32],
            &[9u8; aead::NONCE_LEN],
        )
        .unwrap();
        let mut tampered = envelope.clone();
        let last = tampered.bytes.len() - 1;
        tampered.bytes[last] ^= 0x01;
        assert!(tampered.open(&[7u8; 32]).is_err());
        assert!(envelope.open(&[8u8; 32]).is_err());
        assert!(envelope.open(&[]).is_err());
    }

    #[test]
    fn aead_envelope_public_seal_uses_distinct_nonces() {
        let first = SecretEnvelope::seal("synthetic-secret", &[7u8; 32]).unwrap();
        let second = SecretEnvelope::seal("synthetic-secret", &[7u8; 32]).unwrap();
        assert_ne!(
            &first.bytes[1..1 + aead::NONCE_LEN],
            &second.bytes[1..1 + aead::NONCE_LEN]
        );
    }

    #[test]
    fn aead_envelope_rejects_reversioned_bytes() {
        let envelope = SecretEnvelope::seal_with_nonce(
            "synthetic-secret",
            &[7u8; 32],
            &[9u8; aead::NONCE_LEN],
        )
        .unwrap();
        let mut reversioned = envelope.clone();
        reversioned.bytes[0] = 2;
        assert!(reversioned.open(&[7u8; 32]).is_err());
    }

    #[test]
    fn ssrf_policy_rejects_private_classes_and_malformed_urls() {
        let resolver = resolver_with(&[]);
        for url in [
            "http://localhost/",
            "http://127.0.0.1/",
            "http://10.0.0.1/",
            "http://172.16.0.1/",
            "http://192.168.1.1/",
            "http://169.254.1.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/",
            "http://[fc00::1]/",
            "http://[fe80::1]/",
            "not a url",
            "https://",
        ] {
            assert!(
                validate_url_for_save(url, &resolver).is_err(),
                "accepted unsafe URL: {url}"
            );
            assert!(
                validate_url_for_use(url, &resolver).is_err(),
                "used unsafe URL: {url}"
            );
        }
    }

    #[test]
    fn ssrf_policy_fails_closed_for_unresolved_hostnames() {
        let resolver = resolver_with(&[]);
        assert!(validate_url_for_save("https://example.com/", &resolver).is_err());
        assert!(validate_url_for_use("https://example.com/", &resolver).is_err());
    }

    #[test]
    fn ssrf_policy_rejects_hostnames_resolving_to_internal_classes() {
        let cases: &[(&str, &[&str])] = &[
            ("internal-loopback.test", &["127.0.0.1"]),
            ("internal-private.test", &["10.0.0.2"]),
            ("internal-linklocal.test", &["169.254.169.254"]),
            ("internal-v4mapped.test", &["::ffff:10.0.0.3"]),
        ];
        for (host, addresses) in cases {
            let resolver = resolver_with(&[(host, addresses)]);
            let url = format!("https://{host}/provider");
            assert!(
                validate_url_for_save(&url, &resolver).is_err(),
                "accepted resolving host: {url}"
            );
            assert!(
                validate_url_for_use(&url, &resolver).is_err(),
                "used resolving host: {url}"
            );
        }
    }

    #[test]
    fn ssrf_policy_rejects_extended_non_public_ip_categories() {
        for url in [
            "http://224.0.0.1/",
            "http://239.255.255.250/",
            "http://100.64.0.1/",
            "http://100.100.100.100/",
            "http://198.18.0.1/",
            "http://198.19.255.255/",
            "http://240.0.0.1/",
            "http://255.255.255.255/",
            "http://192.0.2.1/",
            "http://198.51.100.1/",
            "http://203.0.113.1/",
            "http://0.0.0.0/",
            "http://[ff02::1]/",
            "http://[ff00::1]/",
            "http://[::ffff:224.0.0.1]/",
            "http://[::ffff:100.64.0.1]/",
        ] {
            assert!(
                validate_url_for_save(url, &resolver_with(&[])).is_err(),
                "accepted unsafe URL: {url}"
            );
            assert!(
                validate_url_for_use(url, &resolver_with(&[])).is_err(),
                "used unsafe URL: {url}"
            );
        }
    }

    #[test]
    fn ssrf_policy_rejects_extended_special_use_ipv6_categories() {
        for url in [
            "http://[2001:db8::1]/",
            "http://[2001:2::1]/",
            "http://[2001:10::1]/",
            "http://[2001:20::1]/",
            "http://[2002:7f00:0001::1]/",
            "http://[fec0::1]/",
            "http://[::ffff:2001:db8::1]/",
            "http://[::ffff:fec0::1]/",
        ] {
            assert!(
                validate_url_for_save(url, &resolver_with(&[])).is_err(),
                "accepted unsafe URL: {url}"
            );
            assert!(
                validate_url_for_use(url, &resolver_with(&[])).is_err(),
                "used unsafe URL: {url}"
            );
        }
    }

    #[test]
    fn ssrf_policy_rejects_resolving_hostnames_in_extended_categories() {
        let cases: &[(&str, &[&str])] = &[
            ("internal-multicast.test", &["224.0.0.1"]),
            ("internal-cgnat.test", &["100.64.0.2"]),
            ("internal-benchmark.test", &["198.18.0.3"]),
            ("internal-reserved.test", &["240.0.0.4"]),
            ("internal-broadcast.test", &["255.255.255.255"]),
            ("internal-v6multicast.test", &["ff00::2"]),
            ("internal-v4mapped-cgnat.test", &["::ffff:100.64.0.3"]),
            ("internal-v6doc.test", &["2001:db8::1"]),
            ("internal-v6benchmark.test", &["2001:2::1"]),
            ("internal-v6orchid.test", &["2001:10::1"]),
            ("internal-v6sitelocal.test", &["fec0::1"]),
        ];
        for (host, addresses) in cases {
            let resolver = resolver_with(&[(host, addresses)]);
            let url = format!("https://{host}/provider");
            assert!(
                validate_url_for_save(&url, &resolver).is_err(),
                "accepted resolving host: {url}"
            );
            assert!(
                validate_url_for_use(&url, &resolver).is_err(),
                "used resolving host: {url}"
            );
        }
    }

    #[test]
    fn ssrf_policy_accepts_controlled_public_fixture_at_save_and_use() {
        let resolver = resolver_with(&[("public.test", &["93.184.216.34"])]);
        let url = "https://public.test/provider";
        assert!(validate_url_for_save(url, &resolver).is_ok());
        assert!(validate_url_for_use(url, &resolver).is_ok());
    }

    #[test]
    fn redirect_policy_revalidates_and_rejects_public_to_internal() {
        let public = resolver_with(&[("public.test", &["93.184.216.34"])]);
        let initial = validate_url_for_save("https://public.test/provider", &public).unwrap();
        assert!(validate_redirect_chain(&initial, &["https://public.test/next"], &public).is_ok());

        let mixed = resolver_with(&[
            ("public.test", &["93.184.216.34"]),
            ("internal.test", &["10.0.0.5"]),
        ]);
        let initial = validate_url_for_save("https://public.test/provider", &mixed).unwrap();
        assert!(
            validate_redirect_chain(&initial, &["https://internal.test/admin"], &mixed).is_err()
        );

        let empty = resolver_with(&[]);
        let initial = validate_url_for_save("https://public.test/provider", &public).unwrap();
        assert!(validate_redirect_chain(&initial, &["https://unknown.test/x"], &empty).is_err());
    }

    #[test]
    fn redirect_policy_rejects_relative_targets_and_redirect_loops() {
        let public = resolver_with(&[("public.test", &["93.184.216.34"])]);
        let initial = validate_url_for_save("https://public.test/provider", &public).unwrap();
        assert!(validate_redirect_chain(&initial, &["relative/path"], &public).is_err());
        let many: Vec<&str> = (0..=MAX_REDIRECTS)
            .map(|_| "https://public.test/hop")
            .collect();
        assert!(validate_redirect_chain(&initial, &many, &public).is_err());
    }

    #[test]
    fn restrictive_filesystem_helpers_set_modes_on_supported_platforms() {
        let root = unique_test_path("security-modes");
        let file = root.join("secret.bin");
        let result = (|| {
            create_private_dir(&root)?;
            write_private_file(&file, b"fixture")?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    fs::metadata(&root)
                        .map_err(|_| SecurityError::Io)?
                        .permissions()
                        .mode()
                        & 0o777,
                    0o700
                );
                assert_eq!(
                    fs::metadata(&file)
                        .map_err(|_| SecurityError::Io)?
                        .permissions()
                        .mode()
                        & 0o777,
                    0o600
                );
            }
            #[cfg(not(unix))]
            {
                // Unix-only permission bits cannot be asserted here; the mode
                // helpers compile as no-ops on this platform.
                eprintln!(
                    "SKIPPED: 0700/0600 mode assertions unsupported on non-Unix platform; \
                     directory/file creation behavior still exercised"
                );
            }
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_file(&file);
        let _ = fs::remove_dir(&root);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn create_new_private_file_is_private_at_creation_and_rejects_existing() {
        use std::os::unix::fs::PermissionsExt;

        let root = unique_test_path("security-create-new-private");
        let file = root.join("secret.bin");
        let result = (|| {
            create_private_dir(&root)?;
            create_new_private_file(&file, b"fixture")?;
            assert_eq!(
                fs::metadata(&file)
                    .map_err(|_| SecurityError::Io)?
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert!(create_new_private_file(&file, b"replacement").is_err());
            assert_eq!(fs::read(&file).map_err(|_| SecurityError::Io)?, b"fixture");
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_file(&file);
        let _ = fs::remove_dir(&root);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn create_new_private_file_rejects_intermediate_symlink_and_traversal() {
        let root = unique_test_path("security-create-new-path");
        let real = root.join("real");
        let linked = root.join("linked");
        let result = (|| {
            create_private_dir(&real)?;
            unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
            assert!(create_new_private_file(&linked.join("secret.bin"), b"fixture").is_err());
            assert!(
                create_new_private_file(
                    &real.join("..").join("real").join("secret.bin"),
                    b"fixture"
                )
                .is_err()
            );
            assert!(!real.join("secret.bin").exists());
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_dir_all(&root);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn private_file_write_rejects_symlink_at_target() {
        let root = unique_test_path("security-symlink-target");
        let real = root.join("real.bin");
        let link = root.join("link.bin");
        let result = (|| {
            create_private_dir(&root)?;
            fs::write(&real, b"real").map_err(|_| SecurityError::Io)?;
            unix::fs::symlink(&real, &link).map_err(|_| SecurityError::Io)?;
            assert!(write_private_file(&link, b"fixture").is_err());
            assert_eq!(
                fs::read(&real).map_err(|_| SecurityError::Io)?,
                b"real".to_vec()
            );
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_file(&real);
        let _ = fs::remove_file(&link);
        let _ = fs::remove_dir(&root);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn private_file_write_rejects_symlink_parent() {
        let outer = unique_test_path("security-symlink-parent");
        let inner = outer.join("real");
        let linked = unique_test_path("security-symlink-parent-link");
        let result = (|| {
            create_private_dir(&inner)?;
            unix::fs::symlink(&inner, &linked).map_err(|_| SecurityError::Io)?;
            let target = linked.join("secret.bin");
            assert!(write_private_file(&target, b"fixture").is_err());
            assert!(!target.exists());
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_dir_all(&inner);
        let _ = fs::remove_file(&linked);
        let _ = fs::remove_dir(&outer);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn private_file_write_rejects_nested_symlink_ancestor() {
        let root = unique_test_path("security-symlink-nested");
        let real = root.join("a").join("real");
        let linked = root.join("a").join("link");
        let result = (|| {
            create_private_dir(&real)?;
            unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
            let target = linked.join("deep").join("secret.bin");
            assert!(write_private_file(&target, b"fixture").is_err());
            assert!(!target.exists());
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_dir_all(&root);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn private_file_write_rejects_traversal_through_symlinked_component() {
        let root = unique_test_path("security-symlink-traversal");
        let real = root.join("real");
        let linked = root.join("link");
        let result = (|| {
            create_private_dir(&real)?;
            unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
            let smuggled = root.join("link").join("..").join("secret.bin");
            assert!(write_private_file(&smuggled, b"fixture").is_err());
            assert!(!smuggled.exists());
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_dir_all(&root);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn private_file_write_rejects_parent_dir_component() {
        let root = unique_test_path("security-parent-component");
        let result = (|| {
            create_private_dir(&root)?;
            let with_dotdot = root
                .join("..")
                .join(format!("routrix-r3-{}", std::process::id()));
            assert!(write_private_file(&with_dotdot, b"fixture").is_err());
            let with_dot = root.join(".").join("secret.bin");
            assert!(write_private_file(&with_dot, b"fixture").is_err());
            assert!(!root.join("secret.bin").exists());
            let _ = fs::remove_dir_all(&with_dotdot);
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_dir(&root);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn create_private_dir_enforces_0700_on_every_created_level() {
        let root = unique_test_path("security-nested-modes");
        let deep = root.join("l1").join("l2").join("l3");
        let result = (|| {
            create_private_dir(&deep)?;
            use std::os::unix::fs::PermissionsExt;
            for level in [
                root.clone(),
                root.join("l1"),
                root.join("l1").join("l2"),
                deep.clone(),
            ] {
                let mode = fs::metadata(&level)
                    .map_err(|_| SecurityError::Io)?
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o777, 0o700, "level {level:?} not 0700");
            }
            // An existing directory also gets forced back to 0700.
            fs::set_permissions(&deep, fs::Permissions::from_mode(0o755))
                .map_err(|_| SecurityError::Io)?;
            create_private_dir(&deep)?;
            let mode = fs::metadata(&deep)
                .map_err(|_| SecurityError::Io)?
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700);
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_dir_all(&root);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn create_private_dir_rejects_existing_symlink() {
        let root = unique_test_path("security-dir-symlink");
        let real = root.join("real");
        let linked = root.join("link");
        let result = (|| {
            create_private_dir(&real)?;
            unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
            assert!(create_private_dir(&linked).is_err());
            assert!(create_private_dir(&linked.join("sub")).is_err());
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_dir_all(&root);
        result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn create_private_dir_rejects_symlinked_ancestor() {
        let root = unique_test_path("security-dir-symlink-ancestor");
        let real = root.join("real");
        let linked = root.join("linked");
        let result = (|| {
            create_private_dir(&real)?;
            unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
            assert!(create_private_dir(&linked.join("sub")).is_err());
            assert!(!linked.join("sub").exists());
            Ok::<(), SecurityError>(())
        })();
        let _ = fs::remove_dir_all(&root);
        result.unwrap();
    }

    #[test]
    fn ssrf_policy_rejects_userinfo_trailing_dot_localhost_and_obfuscated_ips() {
        let resolver = resolver_with(&[("public.example", &["93.184.216.34"])]);
        for url in [
            "https://user:secret@93.184.216.34/v1",
            "https://user@public.example/v1",
            "https://public.example@127.0.0.1/v1",
            "http://localhost./",
            "http://api.localhost./",
            "http://2130706433/",
            "http://0177.0.0.1/",
            "http://0x7f.0.0.1/",
            "http://0x7f000001/",
            "http://127.1/",
        ] {
            assert!(
                validate_url_for_save(url, &resolver).is_err(),
                "save should reject {url}"
            );
            assert!(
                validate_url_for_use(url, &resolver).is_err(),
                "use should reject {url}"
            );
            assert!(
                validate_url_literal(url).is_err(),
                "literal guard should reject {url}"
            );
        }
        assert!(validate_url_literal("https://public.example/v1").is_ok());
        assert!(validate_url_literal("https://93.184.216.34/v1").is_ok());
    }

    fn unique_test_path(name: &str) -> PathBuf {
        fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-{name}-{}", std::process::id()))
    }
}
