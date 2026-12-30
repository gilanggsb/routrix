//! External key provider and versioned ciphertext framing for P2 at-rest encryption.

mod providers;
#[cfg(test)]
mod tests;

use std::fmt;

use crate::shared::security::{REDACTED, SecretEnvelope, SecurityError, zeroize_bytes};

pub const KEY_LEN: usize = 32;
pub const KEY_MAGIC: &[u8; 8] = b"ROUKEY01";
pub const KEY_FILE_LEN: usize = KEY_MAGIC.len() + std::mem::size_of::<u32>() + KEY_LEN;
pub const CIPHERTEXT_PREFIX: &str = "rtxe:v1:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    InvalidKey,
    MissingKey,
    AuthenticationFailed,
    UnsupportedFormat,
    Io,
}

impl fmt::Display for KeyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidKey => "invalid external key material",
            Self::MissingKey => "missing external key",
            Self::AuthenticationFailed => "ciphertext authentication failed",
            Self::UnsupportedFormat => "unsupported key or ciphertext format",
            Self::Io => "external key file operation failed",
        })
    }
}

impl std::error::Error for KeyError {}

impl From<SecurityError> for KeyError {
    fn from(error: SecurityError) -> Self {
        match error {
            SecurityError::InvalidKey | SecurityError::InvalidInput => Self::InvalidKey,
            SecurityError::AuthenticationFailed => Self::AuthenticationFailed,
            SecurityError::UnsafeUrl | SecurityError::InvalidToken => Self::UnsupportedFormat,
            SecurityError::Io => Self::Io,
        }
    }
}

#[derive(Clone)]
pub struct KeyMaterial {
    version: u32,
    bytes: [u8; KEY_LEN],
}

impl KeyMaterial {
    pub fn new(version: u32, bytes: [u8; KEY_LEN]) -> Result<Self, KeyError> {
        if version == 0 {
            return Err(KeyError::InvalidKey);
        }
        Ok(Self { version, bytes })
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn bytes(&self) -> &[u8; KEY_LEN] {
        &self.bytes
    }
}

impl Drop for KeyMaterial {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.bytes);
    }
}

impl fmt::Debug for KeyMaterial {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KeyMaterial")
            .field("version", &self.version)
            .field("bytes", &REDACTED)
            .finish()
    }
}

pub trait ExternalKeyProvider: Send + Sync {
    fn active_key(&self) -> Result<KeyMaterial, KeyError>;
    fn key_for_version(&self, version: u32) -> Result<KeyMaterial, KeyError>;
}

pub use providers::{FileExternalKeyProvider, InMemoryKeyProvider};

pub fn is_encrypted_value(value: &str) -> bool {
    value.starts_with("rtxe:")
}

pub fn seal_string(key: &KeyMaterial, plaintext: &str) -> Result<String, KeyError> {
    if plaintext.is_empty() {
        return Err(KeyError::InvalidKey);
    }
    let envelope = SecretEnvelope::seal(plaintext, key.bytes())?;
    Ok(format!(
        "{CIPHERTEXT_PREFIX}{:08x}:{}",
        key.version(),
        hex_encode(envelope.as_bytes())
    ))
}

pub fn open_string(
    provider: &dyn ExternalKeyProvider,
    stored: &str,
    allow_legacy_plaintext: bool,
) -> Result<(String, bool), KeyError> {
    if !is_encrypted_value(stored) {
        return if allow_legacy_plaintext {
            Ok((stored.to_owned(), true))
        } else {
            Err(KeyError::UnsupportedFormat)
        };
    }
    let rest = stored
        .strip_prefix(CIPHERTEXT_PREFIX)
        .ok_or(KeyError::UnsupportedFormat)?;
    let (version_hex, payload_hex) = rest.split_once(':').ok_or(KeyError::UnsupportedFormat)?;
    if version_hex.len() != 8 || payload_hex.is_empty() {
        return Err(KeyError::UnsupportedFormat);
    }
    let version = u32::from_str_radix(version_hex, 16).map_err(|_| KeyError::UnsupportedFormat)?;
    let bytes = hex_decode(payload_hex)?;
    let key = provider.key_for_version(version)?;
    let plaintext = SecretEnvelope::from_bytes(bytes).open(key.bytes())?;
    Ok((plaintext, false))
}

/// Seals raw bytes by hex-encoding them first, so callers keep one string API.
pub fn seal_bytes(key: &KeyMaterial, plaintext: &[u8]) -> Result<String, KeyError> {
    seal_string(key, &hex_encode(plaintext))
}

/// Opens a value made by [`seal_bytes`]. Plaintext values are rejected. Also
/// returns the key version the value was sealed with.
pub fn open_bytes(
    provider: &dyn ExternalKeyProvider,
    stored: &str,
) -> Result<(Vec<u8>, u32), KeyError> {
    let version = sealed_key_version(stored)?;
    let (hex, _) = open_string(provider, stored, false)?;
    Ok((hex_decode(&hex)?, version))
}

/// Key version named in a sealed value, without opening it.
pub fn sealed_key_version(stored: &str) -> Result<u32, KeyError> {
    let rest = stored
        .strip_prefix(CIPHERTEXT_PREFIX)
        .ok_or(KeyError::UnsupportedFormat)?;
    let (version_hex, _) = rest.split_once(':').ok_or(KeyError::UnsupportedFormat)?;
    if version_hex.len() != 8 {
        return Err(KeyError::UnsupportedFormat);
    }
    u32::from_str_radix(version_hex, 16).map_err(|_| KeyError::UnsupportedFormat)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode(hex: &str) -> Result<Vec<u8>, KeyError> {
    if !hex.len().is_multiple_of(2) {
        return Err(KeyError::UnsupportedFormat);
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for &[high, low] in bytes.as_chunks::<2>().0 {
        let high = hex_nibble(high)?;
        let low = hex_nibble(low)?;
        out.push((high << 4) | low);
    }
    Ok(out)
}

fn hex_nibble(byte: u8) -> Result<u8, KeyError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(KeyError::UnsupportedFormat),
    }
}
