//! Storage encryption, projection/redaction, and fsync-consistent backup helpers.

mod backup;
mod json_preserve;
mod json_secrets;
#[cfg(test)]
mod tests;

use std::fmt;

use crate::shared::{
    keys::KeyError,
    security::{REDACTED, SecretEnvelope, SecurityError},
};

const PAYLOAD_TAG: &str = "RTXC";
const PAYLOAD_VERSION: &str = "01";
const HEADER_LEN: usize = 22;

pub use backup::write_backup;
pub(crate) use backup::{BackupFailpoint, commit_staged_file};
pub use json_preserve::{
    preserve_missing_sensitive_json_fields, project_settings_json,
    seal_preserving_sensitive_json_fields,
};
pub use json_secrets::{
    for_each_sensitive_string, open_sensitive_json_fields, redact_sensitive_json_fields,
    seal_plaintext_proxy_passwords, seal_sensitive_json_fields,
};

/// Injected synthetic external-key handle. No provider lookup occurs.
#[derive(Clone)]
pub struct SyntheticExternalKey {
    key: [u8; 32],
}

impl SyntheticExternalKey {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key }
    }

    fn secret_key(&self) -> &[u8] {
        &self.key
    }
}

impl fmt::Debug for SyntheticExternalKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SyntheticExternalKey([REDACTED])")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    InvalidInput,
    MissingKey,
    AuthenticationFailed,
    UnsupportedFormat,
    Io,
    /// The atomic rename completed, but containing-directory fsync failed, so
    /// the replacement is visible while crash durability is unconfirmed.
    DurabilityUncertain,
}

impl fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidInput => "invalid storage input",
            Self::MissingKey => "missing external key",
            Self::AuthenticationFailed => "credential authentication failed",
            Self::UnsupportedFormat => "unsupported credential format or version",
            Self::Io => "secure backup operation failed before replacement",
            Self::DurabilityUncertain => {
                "backup replacement completed but directory durability is unconfirmed"
            }
        })
    }
}

impl std::error::Error for StorageError {}

impl From<SecurityError> for StorageError {
    fn from(error: SecurityError) -> Self {
        match error {
            SecurityError::InvalidKey | SecurityError::InvalidInput => Self::InvalidInput,
            SecurityError::AuthenticationFailed => Self::AuthenticationFailed,
            SecurityError::UnsafeUrl | SecurityError::InvalidToken => Self::UnsupportedFormat,
            SecurityError::Io => Self::Io,
        }
    }
}

impl From<KeyError> for StorageError {
    fn from(error: KeyError) -> Self {
        match error {
            KeyError::InvalidKey => Self::InvalidInput,
            KeyError::MissingKey => Self::MissingKey,
            KeyError::AuthenticationFailed => Self::AuthenticationFailed,
            KeyError::UnsupportedFormat => Self::UnsupportedFormat,
            KeyError::Io => Self::Io,
        }
    }
}

/// Ciphertext-only credential export. The authenticated payload contains only
/// account and generic credential fields; MITM state is omitted by format.
#[derive(Clone, PartialEq, Eq)]
pub struct ExportedCredentials {
    pub(super) envelope: SecretEnvelope,
}

impl ExportedCredentials {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            envelope: SecretEnvelope::from_bytes(bytes.to_vec()),
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.envelope.as_bytes()
    }
}

impl fmt::Debug for ExportedCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExportedCredentials")
            .field("envelope", &REDACTED)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct StoredCredentials {
    pub(super) account: String,
    pub(super) credential: String,
}

impl fmt::Debug for StoredCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StoredCredentials")
            .field("account", &REDACTED)
            .field("credential", &REDACTED)
            .finish()
    }
}

impl StoredCredentials {
    pub(super) fn parse(plaintext: &str) -> Result<Self, StorageError> {
        let bytes = plaintext.as_bytes();
        if bytes.len() < HEADER_LEN
            || &bytes[..4] != PAYLOAD_TAG.as_bytes()
            || &bytes[4..6] != PAYLOAD_VERSION.as_bytes()
        {
            return Err(StorageError::UnsupportedFormat);
        }
        let account_len = parse_hex_len(&bytes[6..14])?;
        let credential_len = parse_hex_len(&bytes[14..22])?;
        let expected = HEADER_LEN
            .checked_add(account_len)
            .and_then(|length| length.checked_add(credential_len))
            .ok_or(StorageError::UnsupportedFormat)?;
        if expected != bytes.len() || account_len == 0 || credential_len == 0 {
            return Err(StorageError::UnsupportedFormat);
        }
        let account_end = HEADER_LEN + account_len;
        let account = std::str::from_utf8(&bytes[HEADER_LEN..account_end])
            .map_err(|_| StorageError::UnsupportedFormat)?;
        let credential = std::str::from_utf8(&bytes[account_end..])
            .map_err(|_| StorageError::UnsupportedFormat)?;
        Ok(Self {
            account: account.to_owned(),
            credential: credential.to_owned(),
        })
    }

    fn serialize(&self) -> Result<String, StorageError> {
        if self.account.is_empty() || self.credential.is_empty() {
            return Err(StorageError::InvalidInput);
        }
        if self.account.len() > u32::MAX as usize || self.credential.len() > u32::MAX as usize {
            return Err(StorageError::InvalidInput);
        }
        Ok(format!(
            "{PAYLOAD_TAG}{PAYLOAD_VERSION}{:08x}{:08x}{}{}",
            self.account.len(),
            self.credential.len(),
            self.account,
            self.credential
        ))
    }
}

fn parse_hex_len(bytes: &[u8]) -> Result<usize, StorageError> {
    let text = std::str::from_utf8(bytes).map_err(|_| StorageError::UnsupportedFormat)?;
    u32::from_str_radix(text, 16)
        .map(|value| value as usize)
        .map_err(|_| StorageError::UnsupportedFormat)
}

/// Synthetic in-memory state. MITM state is local target state and is never
/// part of export/import bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct StorageState {
    account: String,
    credential: String,
    mitm_sudo_configured: bool,
}

impl fmt::Debug for StorageState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StorageState")
            .field("account", &REDACTED)
            .field("credential", &REDACTED)
            .field("mitm_sudo_configured", &self.mitm_sudo_configured)
            .finish()
    }
}

impl StorageState {
    pub fn new(account: &str, credential: &str, mitm_sudo_configured: bool) -> Self {
        Self {
            account: account.to_owned(),
            credential: credential.to_owned(),
            mitm_sudo_configured,
        }
    }

    pub fn fresh() -> Self {
        Self::new("", "", false)
    }

    pub fn account(&self) -> &str {
        &self.account
    }

    pub fn credential(&self) -> &str {
        &self.credential
    }

    pub fn project(&self) -> StorageProjection {
        StorageProjection {
            mitm_sudo_configured: self.mitm_sudo_configured,
        }
    }

    pub fn export(&self, key: &SyntheticExternalKey) -> Result<ExportedCredentials, StorageError> {
        let plaintext = StoredCredentials {
            account: self.account.clone(),
            credential: self.credential.clone(),
        }
        .serialize()?;
        Ok(ExportedCredentials {
            envelope: SecretEnvelope::seal(&plaintext, key.secret_key())?,
        })
    }

    /// Public byte import boundary. Decryption and complete format validation
    /// happen before target replacement; MITM state is always preserved.
    pub fn import_bytes(
        &mut self,
        bytes: &[u8],
        key: Option<&SyntheticExternalKey>,
    ) -> Result<(), StorageError> {
        let key = key.ok_or(StorageError::MissingKey)?;
        let plaintext = SecretEnvelope::from_bytes(bytes.to_vec())
            .open(key.secret_key())
            .map_err(StorageError::from)?;
        let parsed = StoredCredentials::parse(&plaintext)?;
        self.account = parsed.account;
        self.credential = parsed.credential;
        Ok(())
    }

    pub fn import(
        &mut self,
        exported: &ExportedCredentials,
        key: &SyntheticExternalKey,
    ) -> Result<(), StorageError> {
        self.import_bytes(exported.as_bytes(), Some(key))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageProjection {
    pub mitm_sudo_configured: bool,
}
