//! Authentication configuration, password/CLI verification, cookies, and
//! HMAC-signed session/refresh/CSRF tokens.

mod config;
mod config_codec;
mod cookies;
pub(crate) mod handlers;
mod password;
mod password_body;
mod refresh;
mod session;
#[cfg(test)]
mod tests;

use std::fmt;

use ring::rand::SecureRandom;

use password::PasswordCredential;

pub const MAX_COOKIE_HEADER_COUNT: usize = 64;
pub const MAX_COOKIE_HEADER_BYTES: usize = 4096;
pub const MAX_ORIGIN_BYTES: usize = 256;
pub const MIN_PBKDF2_ITERATIONS: u32 = 100_000;
pub const MAX_PBKDF2_ITERATIONS: u32 = 10_000_000;
/// Argon2id cost for new password hashes (OWASP minimum profile: 19 MiB, t=2, p=1).
pub(super) const ARGON2_M_COST_KIB: u32 = 19 * 1024;
pub(super) const ARGON2_T_COST: u32 = 2;
pub(super) const ARGON2_P_COST: u32 = 1;
/// Upper bounds accepted from a config file.
pub(super) const ARGON2_MAX_M_COST_KIB: u32 = 256 * 1024;
pub(super) const ARGON2_MAX_T_COST: u32 = 10;
pub(super) const ARGON2_MAX_P_COST: u32 = 4;
pub(super) const MAX_PHC_BYTES: usize = 256;
pub const MIN_SESSION_LIFETIME_SECS: u64 = 60;
pub const DEFAULT_REFRESH_LIFETIME_SECS: u64 = 7 * 24 * 60 * 60;
pub const MAX_SESSION_LIFETIME_SECS: u64 = 30 * 24 * 60 * 60;
pub const MIN_PASSWORD_BYTES: usize = 8;
pub const MAX_SECRET_BYTES: usize = 4096;
pub const DEFAULT_PASSWORD: &str = "routrix-password";
pub const LEGACY_DEV_PASSWORD: &str = "routrix-local-dev-password";
/// CLI token that older provisioning tooling wrote into every auth config.
/// It is public, so it is never accepted as a re-auth credential.
pub const LEGACY_SYNTHETIC_CLI_TOKEN: &str = "routrix-owned-production-test-cli-token";

pub(super) const SALT_LEN: usize = 16;
pub(super) const VERIFIER_LEN: usize = 32;
pub(super) const SESSION_KEY_LEN: usize = 32;
pub(super) const SESSION_ID_LEN: usize = 16;
pub(super) const CSRF_BINDING_LEN: usize = 32;
pub(super) const SESSION_TAG_LEN: usize = 32;

/// The transport expected to carry the session cookie.
///
/// HTTPS uses the hardened `__Host-` name and `Secure`. Local development over
/// loopback HTTP must use the unprefixed, non-Secure form because browsers do
/// not send Secure cookies over plain HTTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookieTransport {
    LoopbackHttp,
    Https,
}

impl CookieTransport {
    pub(super) fn encode(self) -> u8 {
        match self {
            Self::LoopbackHttp => 1,
            Self::Https => 2,
        }
    }

    pub(super) fn decode(value: u8) -> Result<Self, AuthError> {
        match value {
            1 => Ok(Self::LoopbackHttp),
            2 => Ok(Self::Https),
            _ => Err(AuthError::InvalidConfig),
        }
    }

    pub(super) fn cookie_name(self) -> &'static str {
        match self {
            Self::LoopbackHttp => "routrix_session",
            Self::Https => "__Host-routrix_session",
        }
    }

    pub(super) fn refresh_cookie_name(self) -> &'static str {
        match self {
            Self::LoopbackHttp => "routrix_refresh",
            Self::Https => "__Host-routrix_refresh",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthError {
    InvalidConfig,
    InvalidSecret,
    AuthenticationFailed,
    RandomGenerationFailed,
    InvalidSession,
    InvalidCookie,
    Io,
}

impl fmt::Display for AuthError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidConfig => "invalid authentication configuration",
            Self::InvalidSecret => "invalid authentication secret input",
            Self::AuthenticationFailed => "authentication failed",
            Self::RandomGenerationFailed => "secure random generation failed",
            Self::InvalidSession => "invalid session",
            Self::InvalidCookie => "invalid cookie header",
            Self::Io => "authentication configuration file operation failed",
        })
    }
}

impl std::error::Error for AuthError {}

pub use config::AuthConfig;
pub use refresh::{RefreshClaims, RefreshCodec, RefreshToken};
pub use session::{CsrfToken, SessionClaims, SessionCodec, SessionToken};

pub(super) trait RandomSource {
    fn fill_bytes(&self, destination: &mut [u8]) -> Result<(), AuthError>;
}

impl<T: SecureRandom + ?Sized> RandomSource for T {
    fn fill_bytes(&self, destination: &mut [u8]) -> Result<(), AuthError> {
        self.fill(destination)
            .map_err(|_| AuthError::RandomGenerationFailed)
    }
}

pub(super) fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

pub(super) fn hex_decode(encoded: &str) -> Result<Vec<u8>, AuthError> {
    if encoded.is_empty() || !encoded.len().is_multiple_of(2) {
        return Err(AuthError::InvalidSession);
    }
    let mut decoded = Vec::with_capacity(encoded.len() / 2);
    for &[high, low] in encoded.as_bytes().as_chunks::<2>().0 {
        let high = decode_nibble(high).ok_or(AuthError::InvalidSession)?;
        let low = decode_nibble(low).ok_or(AuthError::InvalidSession)?;
        decoded.push((high << 4) | low);
    }
    Ok(decoded)
}

fn decode_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(super) fn take_u8(bytes: &[u8], cursor: &mut usize) -> Result<u8, AuthError> {
    let value = *bytes.get(*cursor).ok_or(AuthError::InvalidConfig)?;
    *cursor += 1;
    Ok(value)
}

pub(super) fn take_u16(bytes: &[u8], cursor: &mut usize) -> Result<u16, AuthError> {
    Ok(u16::from_be_bytes(take_array(bytes, cursor)?))
}

pub(super) fn take_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32, AuthError> {
    Ok(u32::from_be_bytes(take_array(bytes, cursor)?))
}

pub(super) fn take_u64(bytes: &[u8], cursor: &mut usize) -> Result<u64, AuthError> {
    Ok(u64::from_be_bytes(take_array(bytes, cursor)?))
}

pub(super) fn take_array<const N: usize>(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<[u8; N], AuthError> {
    let end = cursor.checked_add(N).ok_or(AuthError::InvalidConfig)?;
    let value = bytes
        .get(*cursor..end)
        .ok_or(AuthError::InvalidConfig)?
        .try_into()
        .map_err(|_| AuthError::InvalidConfig)?;
    *cursor = end;
    Ok(value)
}

pub(super) fn put(destination: &mut [u8], cursor: &mut usize, value: &[u8]) {
    let end = *cursor + value.len();
    destination[*cursor..end].copy_from_slice(value);
    *cursor = end;
}
