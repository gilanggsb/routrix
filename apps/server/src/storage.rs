//! Storage encryption, projection/redaction, and fsync-consistent backup helpers.
//!
//! Includes both the synthetic `StorageState` contract and shared P2 JSON
//! secret-field encryption/redaction, `settings` projection (`T0.6`), and
//! staged atomic backup commit helpers (`T0.8`).

use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::{Map, Value};

use crate::{
    keys::{ExternalKeyProvider, KeyError, KeyMaterial, open_string, seal_string},
    security::{
        SecretEnvelope, SecurityError, create_private_dir, set_file_mode, validate_private_path,
    },
};

const PAYLOAD_TAG: &str = "RTXC";
const PAYLOAD_VERSION: &str = "01";
const HEADER_LEN: usize = 22;
const TEMP_ATTEMPTS: u64 = 32;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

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

const SENSITIVE_FIELD_NAMES: &[&str] = &[
    "apikey",
    "api_key",
    "accesstoken",
    "access_token",
    "refreshtoken",
    "refresh_token",
    "idtoken",
    "id_token",
    "sessiontoken",
    "session_token",
    "opendesigncontrolkey",
    "secretaccesskey",
    "awssecretaccesskey",
    "clientsecret",
    "client_secret",
    "privatekey",
    "private_key",
    "password",
    "token",
];

fn is_sensitive_field(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SENSITIVE_FIELD_NAMES.contains(&lower.as_str())
}

pub fn seal_sensitive_json_fields(
    value: &mut Value,
    key: &KeyMaterial,
) -> Result<(), StorageError> {
    match value {
        Value::Object(map) => {
            for (field, inner) in map.iter_mut() {
                if is_sensitive_field(field) {
                    if let Value::String(text) = inner {
                        if !text.is_empty() {
                            *text = seal_string(key, text)?;
                        }
                    } else {
                        seal_sensitive_json_fields(inner, key)?;
                    }
                } else {
                    seal_sensitive_json_fields(inner, key)?;
                }
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                seal_sensitive_json_fields(item, key)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub fn open_sensitive_json_fields(
    value: &mut Value,
    provider: &dyn ExternalKeyProvider,
    allow_legacy_plaintext: bool,
) -> Result<bool, StorageError> {
    let mut saw_plaintext = false;
    match value {
        Value::Object(map) => {
            for (field, inner) in map.iter_mut() {
                if is_sensitive_field(field) {
                    if let Value::String(text) = inner {
                        if !text.is_empty() {
                            let (plaintext, was_plain) =
                                open_string(provider, text, allow_legacy_plaintext)?;
                            *text = plaintext;
                            saw_plaintext |= was_plain;
                        }
                    } else {
                        saw_plaintext |=
                            open_sensitive_json_fields(inner, provider, allow_legacy_plaintext)?;
                    }
                } else {
                    saw_plaintext |=
                        open_sensitive_json_fields(inner, provider, allow_legacy_plaintext)?;
                }
            }
            Ok(saw_plaintext)
        }
        Value::Array(items) => {
            for item in items {
                saw_plaintext |=
                    open_sensitive_json_fields(item, provider, allow_legacy_plaintext)?;
            }
            Ok(saw_plaintext)
        }
        _ => Ok(false),
    }
}

pub fn redact_sensitive_json_fields(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (field, inner) in map.iter_mut() {
                if is_sensitive_field(field) {
                    if let Value::String(text) = inner {
                        if !text.is_empty() {
                            *text = "[REDACTED]".to_owned();
                        }
                    } else {
                        redact_sensitive_json_fields(inner);
                    }
                } else {
                    redact_sensitive_json_fields(inner);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_sensitive_json_fields(item);
            }
        }
        _ => {}
    }
}

pub fn project_settings_json(raw: Option<&str>) -> Result<Value, StorageError> {
    let mut object = match raw {
        Some(text) if !text.trim().is_empty() => {
            match serde_json::from_str::<Value>(text)
                .map_err(|_| StorageError::UnsupportedFormat)?
            {
                Value::Object(map) => map,
                _ => return Err(StorageError::UnsupportedFormat),
            }
        }
        _ => Map::new(),
    };
    let configured = object
        .remove("mitmSudoEncrypted")
        .and_then(|value| match value {
            Value::String(s) => Some(!s.is_empty()),
            _ => None,
        })
        .unwrap_or(false);
    object.remove("password");
    object.remove("oidcClientSecret");
    object.insert("mitmSudoConfigured".to_owned(), Value::Bool(configured));
    Ok(Value::Object(object))
}

/// Ciphertext-only credential export. The authenticated payload contains only
/// account and generic credential fields; MITM state is omitted by format.
#[derive(Clone, PartialEq, Eq)]
pub struct ExportedCredentials {
    envelope: SecretEnvelope,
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
            .field("envelope", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
struct StoredCredentials {
    account: String,
    credential: String,
}

impl fmt::Debug for StoredCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StoredCredentials")
            .field("account", &"[REDACTED]")
            .field("credential", &"[REDACTED]")
            .finish()
    }
}

impl StoredCredentials {
    fn parse(plaintext: &str) -> Result<Self, StorageError> {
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
            .field("account", &"[REDACTED]")
            .field("credential", &"[REDACTED]")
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
        let envelope = SecretEnvelope::from_bytes(bytes.to_vec());
        let plaintext = envelope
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

struct OwnedTemp {
    path: PathBuf,
    armed: bool,
}

impl OwnedTemp {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for OwnedTemp {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn temp_path(destination: &Path, operation: u64, attempt: u64) -> PathBuf {
    let base = destination
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    destination.with_file_name(format!(".{base}.routrix-tmp-{operation}-{attempt}"))
}

fn create_owned_temp(
    destination: &Path,
    operation: u64,
) -> Result<(OwnedTemp, File), StorageError> {
    for attempt in 0..TEMP_ATTEMPTS {
        let path = temp_path(destination, operation, attempt);
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        match options.open(&path) {
            Ok(file) => {
                let owned = OwnedTemp { path, armed: true };
                set_file_mode(&file)?;
                return Ok((owned, file));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(StorageError::Io),
        }
    }
    Err(StorageError::Io)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BackupFailpoint {
    None,
    AfterWrite,
    Rename,
    ParentSync,
}

pub(crate) fn commit_staged_file(
    staged_path: &Path,
    destination: &Path,
    failpoint: BackupFailpoint,
) -> Result<(), StorageError> {
    validate_private_path(staged_path)?;
    validate_private_path(destination)?;
    let parent = destination.parent().ok_or(StorageError::InvalidInput)?;
    create_private_dir(parent)?;
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(staged_path)
            .map_err(|_| StorageError::Io)?
    };
    #[cfg(not(unix))]
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(staged_path)
        .map_err(|_| StorageError::Io)?;
    set_file_mode(&file)?;
    file.sync_all().map_err(|_| StorageError::Io)?;
    drop(file);
    if failpoint == BackupFailpoint::AfterWrite {
        return Err(StorageError::Io);
    }
    if failpoint == BackupFailpoint::Rename || fs::rename(staged_path, destination).is_err() {
        return Err(StorageError::Io);
    }
    if failpoint == BackupFailpoint::ParentSync {
        return Err(StorageError::DurabilityUncertain);
    }
    sync_parent_directory(parent).map_err(|_| StorageError::DurabilityUncertain)
}

pub fn write_backup(destination: &Path, contents: &[u8]) -> Result<(), StorageError> {
    let operation = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    write_backup_inner(destination, contents, operation, BackupFailpoint::None)
}

fn write_backup_inner(
    destination: &Path,
    contents: &[u8],
    operation: u64,
    failpoint: BackupFailpoint,
) -> Result<(), StorageError> {
    let parent = destination.parent().ok_or(StorageError::InvalidInput)?;
    create_private_dir(parent)?;
    let (mut owned, mut file) = create_owned_temp(destination, operation)?;
    file.write_all(contents).map_err(|_| StorageError::Io)?;
    file.sync_all().map_err(|_| StorageError::Io)?;
    drop(file);
    if failpoint == BackupFailpoint::AfterWrite {
        return Err(StorageError::Io);
    }

    // rename is atomic within this directory; directory fsync below is the
    // separate durability step for the renamed directory entry.
    if failpoint == BackupFailpoint::Rename || fs::rename(&owned.path, destination).is_err() {
        return Err(StorageError::Io);
    }
    owned.disarm();
    if failpoint == BackupFailpoint::ParentSync {
        return Err(StorageError::DurabilityUncertain);
    }
    sync_parent_directory(parent).map_err(|_| StorageError::DurabilityUncertain)
}

#[cfg(unix)]
fn sync_parent_directory(parent: &Path) -> Result<(), StorageError> {
    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|_| StorageError::Io)
}

#[cfg(not(unix))]
fn sync_parent_directory(_parent: &Path) -> Result<(), StorageError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7; 32];
    const WRONG_KEY: [u8; 32] = [8; 32];
    const ACCOUNT: &str = "synthetic-account-secret";
    const CREDENTIAL: &str = "synthetic-credential-value";

    fn fixture(configured: bool) -> StorageState {
        StorageState::new(ACCOUNT, CREDENTIAL, configured)
    }

    fn assert_unchanged_on_failure(
        original: &StorageState,
        bytes: &[u8],
        key: Option<&SyntheticExternalKey>,
    ) {
        let mut state = original.clone();
        assert!(state.import_bytes(bytes, key).is_err());
        assert_eq!(state, *original);
    }

    fn authenticated(payload: &str) -> Vec<u8> {
        SecretEnvelope::seal(payload, &KEY)
            .unwrap()
            .as_bytes()
            .to_vec()
    }

    #[test]
    fn debug_output_redacts_state_credentials_keys_and_exports() {
        let state = fixture(true);
        let key = SyntheticExternalKey::new(KEY);
        let export = state.export(&key).unwrap();
        let stored = StoredCredentials {
            account: ACCOUNT.to_owned(),
            credential: CREDENTIAL.to_owned(),
        };
        for output in [
            format!("{state:?}"),
            format!("{stored:?}"),
            format!("{key:?}"),
            format!("{export:?}"),
        ] {
            assert!(!output.contains(ACCOUNT));
            assert!(!output.contains(CREDENTIAL));
            assert!(output.contains("REDACTED"));
        }
    }

    #[test]
    fn encrypted_export_import_roundtrips_delimiter_like_input() {
        let source = StorageState::new("account\u{1}name", "credential\u{1}value", true);
        let exported = source.export(&SyntheticExternalKey::new(KEY)).unwrap();
        let mut target = StorageState::fresh();
        target
            .import_bytes(exported.as_bytes(), Some(&SyntheticExternalKey::new(KEY)))
            .unwrap();
        assert_eq!(target.account(), "account\u{1}name");
        assert_eq!(target.credential(), "credential\u{1}value");
        assert!(!target.project().mitm_sudo_configured);
    }

    #[test]
    fn export_rejects_empty_account_or_credential() {
        assert!(
            StorageState::new("", "credential", false)
                .export(&SyntheticExternalKey::new(KEY))
                .is_err()
        );
        assert!(
            StorageState::new("account", "", false)
                .export(&SyntheticExternalKey::new(KEY))
                .is_err()
        );
    }

    #[test]
    fn export_omits_plaintext_secret_and_mitm_field() {
        let exported = fixture(true)
            .export(&SyntheticExternalKey::new(KEY))
            .unwrap();
        assert!(
            !exported
                .as_bytes()
                .windows(CREDENTIAL.len())
                .any(|window| window == CREDENTIAL.as_bytes())
        );
        let plaintext = exported.envelope.open(&KEY).unwrap();
        assert!(!plaintext.contains("mitm"));
        assert_eq!(
            StoredCredentials::parse(&plaintext).unwrap().credential,
            CREDENTIAL
        );
    }

    #[test]
    fn normal_public_import_always_preserves_target_mitm_state() {
        let configured_source = fixture(true)
            .export(&SyntheticExternalKey::new(KEY))
            .unwrap();
        let mut fresh = StorageState::fresh();
        fresh
            .import(
                &ExportedCredentials::from_bytes(configured_source.as_bytes()),
                &SyntheticExternalKey::new(KEY),
            )
            .unwrap();
        assert!(!fresh.project().mitm_sudo_configured);

        let unconfigured_source = fixture(false)
            .export(&SyntheticExternalKey::new(KEY))
            .unwrap();
        let mut configured = StorageState::new("old", "old-credential", true);
        configured
            .import_bytes(
                unconfigured_source.as_bytes(),
                Some(&SyntheticExternalKey::new(KEY)),
            )
            .unwrap();
        assert!(configured.project().mitm_sudo_configured);
    }

    #[test]
    fn byte_import_failures_are_atomic_for_envelope_and_key_errors() {
        let original = StorageState::new("original", "original-credential", true);
        let exported = fixture(false)
            .export(&SyntheticExternalKey::new(KEY))
            .unwrap();
        assert_unchanged_on_failure(&original, exported.as_bytes(), None);
        assert_unchanged_on_failure(
            &original,
            exported.as_bytes(),
            Some(&SyntheticExternalKey::new(WRONG_KEY)),
        );
        assert_unchanged_on_failure(&original, &[], Some(&SyntheticExternalKey::new(KEY)));
        assert_unchanged_on_failure(
            &original,
            &exported.as_bytes()[..8],
            Some(&SyntheticExternalKey::new(KEY)),
        );
        let mut corrupt = exported.as_bytes().to_vec();
        *corrupt.last_mut().unwrap() ^= 1;
        assert_unchanged_on_failure(&original, &corrupt, Some(&SyntheticExternalKey::new(KEY)));
        let mut unsupported = exported.as_bytes().to_vec();
        unsupported[0] = 9;
        assert_unchanged_on_failure(
            &original,
            &unsupported,
            Some(&SyntheticExternalKey::new(KEY)),
        );
    }

    #[test]
    fn authenticated_malformed_payloads_fail_atomically() {
        let original = StorageState::new("original", "original-credential", true);
        for payload in [
            "BAD!010000000100000001ab",
            "RTXC020000000100000001ab",
            "RTXC010000000100000001a",
            "RTXC010000000100000001abc",
            "RTXC01zzzzzzzz00000001ab",
        ] {
            assert_unchanged_on_failure(
                &original,
                &authenticated(payload),
                Some(&SyntheticExternalKey::new(KEY)),
            );
        }
    }

    #[test]
    fn response_projection_is_boolean_only() {
        assert_eq!(
            fixture(true).project(),
            StorageProjection {
                mitm_sudo_configured: true
            }
        );
    }

    #[test]
    fn backup_is_private_atomic_durable_and_cleans_owned_temp() {
        let root = unique_path("backup-success");
        let destination = root.join("backup.bin");
        write_backup_inner(
            &destination,
            b"synthetic-backup",
            100,
            BackupFailpoint::None,
        )
        .unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"synthetic-backup");
        assert!(!temp_path(&destination, 100, 0).exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&root).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_collision_does_not_overwrite_unrelated_file() {
        let root = unique_path("backup-collision");
        create_private_dir(&root).unwrap();
        let destination = root.join("backup.bin");
        let collision = temp_path(&destination, 200, 0);
        fs::write(&collision, b"unrelated").unwrap();
        write_backup_inner(&destination, b"replacement", 200, BackupFailpoint::None).unwrap();
        assert_eq!(fs::read(&collision).unwrap(), b"unrelated");
        assert_eq!(fs::read(&destination).unwrap(), b"replacement");
        assert!(!temp_path(&destination, 200, 1).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_post_create_failures_clean_owned_temp_and_preserve_destination() {
        let root = unique_path("backup-failpoints");
        let destination = root.join("backup.bin");
        write_backup(&destination, b"original").unwrap();
        for (operation, failpoint) in [
            (300, BackupFailpoint::AfterWrite),
            (301, BackupFailpoint::Rename),
        ] {
            assert!(
                write_backup_inner(&destination, b"replacement", operation, failpoint).is_err()
            );
            assert_eq!(fs::read(&destination).unwrap(), b"original");
            assert!(!temp_path(&destination, operation, 0).exists());
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_parent_sync_failure_reports_durability_uncertain_with_replacement() {
        let root = unique_path("backup-parentsync");
        let destination = root.join("backup.bin");
        write_backup(&destination, b"original").unwrap();
        let result = write_backup_inner(
            &destination,
            b"replacement",
            400,
            BackupFailpoint::ParentSync,
        );
        assert_eq!(result.unwrap_err(), StorageError::DurabilityUncertain);
        // The replacement is committed; the contract never claims unchanged.
        assert_eq!(fs::read(&destination).unwrap(), b"replacement");
        assert!(!temp_path(&destination, 400, 0).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn set_private_file_mode_enforces_0600_regardless_of_initial_mode() {
        let root = unique_path("file-mode-enforcement");
        create_private_dir(&root).unwrap();
        let victim = root.join("permissive.bin");
        let file = {
            use std::os::unix::fs::OpenOptionsExt;
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o666)
                .open(&victim)
                .unwrap()
        };
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&victim, fs::Permissions::from_mode(0o666)).unwrap();
            assert_eq!(
                fs::metadata(&victim).unwrap().permissions().mode() & 0o777,
                0o666
            );
        }
        set_file_mode(&file).unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&victim).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    fn unique_path(name: &str) -> PathBuf {
        fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-storage-{name}-{}", std::process::id()))
    }
}
