//! External key provider and versioned ciphertext framing for P2 at-rest encryption.

use std::{collections::BTreeMap, fmt, io::Read, path::Path};

use crate::security::{
    REDACTED, SecretEnvelope, SecurityError, create_new_private_file, open_private_file_readonly,
    zeroize_bytes,
};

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

/// File-backed external key provider. Keys live outside SQLite and are never
/// stored alongside ciphertext or logged.
pub struct FileExternalKeyProvider {
    active_version: u32,
    keys: BTreeMap<u32, KeyMaterial>,
}

impl fmt::Debug for FileExternalKeyProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FileExternalKeyProvider")
            .field("active_version", &self.active_version)
            .field("versions_loaded", &self.keys.len())
            .finish()
    }
}

impl FileExternalKeyProvider {
    pub fn load(path: &Path) -> Result<Self, KeyError> {
        let active = read_key_file(path)?;
        let active_version = active.version();
        let mut keys = BTreeMap::new();
        keys.insert(active_version, active);
        Ok(Self {
            active_version,
            keys,
        })
    }

    pub fn load_with_previous(
        active_path: &Path,
        previous_paths: &[&Path],
    ) -> Result<Self, KeyError> {
        let mut provider = Self::load(active_path)?;
        for path in previous_paths {
            let material = read_key_file(path)?;
            if material.version() == provider.active_version
                || provider.keys.contains_key(&material.version())
            {
                return Err(KeyError::InvalidKey);
            }
            provider.keys.insert(material.version(), material);
        }
        Ok(provider)
    }

    pub fn provision(path: &Path, key: &[u8; KEY_LEN], version: u32) -> Result<(), KeyError> {
        if version == 0 {
            return Err(KeyError::InvalidKey);
        }
        let mut encoded = [0u8; KEY_FILE_LEN];
        encoded[..8].copy_from_slice(KEY_MAGIC);
        encoded[8..12].copy_from_slice(&version.to_be_bytes());
        encoded[12..].copy_from_slice(key);
        let result = create_new_private_file(path, &encoded).map_err(KeyError::from);
        zeroize_bytes(&mut encoded);
        result
    }
}

impl ExternalKeyProvider for FileExternalKeyProvider {
    fn active_key(&self) -> Result<KeyMaterial, KeyError> {
        self.keys
            .get(&self.active_version)
            .cloned()
            .ok_or(KeyError::MissingKey)
    }

    fn key_for_version(&self, version: u32) -> Result<KeyMaterial, KeyError> {
        self.keys.get(&version).cloned().ok_or(KeyError::MissingKey)
    }
}

/// In-memory key provider for unit and rotation tests.
#[derive(Default)]
pub struct InMemoryKeyProvider {
    active_version: u32,
    keys: BTreeMap<u32, KeyMaterial>,
}

impl fmt::Debug for InMemoryKeyProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InMemoryKeyProvider")
            .field("active_version", &self.active_version)
            .field("versions_loaded", &self.keys.len())
            .finish()
    }
}

impl InMemoryKeyProvider {
    pub fn single(version: u32, key: [u8; KEY_LEN]) -> Result<Self, KeyError> {
        let material = KeyMaterial::new(version, key)?;
        let mut keys = BTreeMap::new();
        keys.insert(version, material);
        Ok(Self {
            active_version: version,
            keys,
        })
    }

    pub fn add_version(
        &mut self,
        version: u32,
        key: [u8; KEY_LEN],
        make_active: bool,
    ) -> Result<(), KeyError> {
        let material = KeyMaterial::new(version, key)?;
        self.keys.insert(version, material);
        if make_active {
            self.active_version = version;
        }
        Ok(())
    }
}

impl ExternalKeyProvider for InMemoryKeyProvider {
    fn active_key(&self) -> Result<KeyMaterial, KeyError> {
        self.keys
            .get(&self.active_version)
            .cloned()
            .ok_or(KeyError::MissingKey)
    }

    fn key_for_version(&self, version: u32) -> Result<KeyMaterial, KeyError> {
        self.keys.get(&version).cloned().ok_or(KeyError::MissingKey)
    }
}

fn read_key_file(path: &Path) -> Result<KeyMaterial, KeyError> {
    let mut file = open_private_file_readonly(path)?;
    let metadata = file.metadata().map_err(|_| KeyError::Io)?;
    if metadata.len() != KEY_FILE_LEN as u64 {
        return Err(KeyError::UnsupportedFormat);
    }
    let mut bytes = [0u8; KEY_FILE_LEN];
    let read_result = file.read_exact(&mut bytes);
    if read_result.is_err() {
        zeroize_bytes(&mut bytes);
        return Err(KeyError::Io);
    }
    let mut trailing = [0u8; 1];
    if file.read(&mut trailing).map_err(|_| KeyError::Io)? != 0 {
        zeroize_bytes(&mut bytes);
        return Err(KeyError::UnsupportedFormat);
    }
    if &bytes[..8] != KEY_MAGIC {
        zeroize_bytes(&mut bytes);
        return Err(KeyError::UnsupportedFormat);
    }
    let version = u32::from_be_bytes(bytes[8..12].try_into().unwrap());
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&bytes[12..]);
    zeroize_bytes(&mut bytes);
    let material = KeyMaterial::new(version, key);
    zeroize_bytes(&mut key);
    material
}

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
        if allow_legacy_plaintext {
            return Ok((stored.to_owned(), true));
        }
        return Err(KeyError::UnsupportedFormat);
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
    let envelope = SecretEnvelope::from_bytes(bytes);
    let plaintext = envelope.open(key.bytes())?;
    Ok((plaintext, false))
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
    for pair in bytes.chunks_exact(2) {
        let high = hex_nibble(pair[0])?;
        let low = hex_nibble(pair[1])?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn unique_path(name: &str) -> PathBuf {
        fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-keys-{name}-{}", std::process::id()))
    }

    #[test]
    fn provision_load_and_debug_redaction() {
        let root = unique_path("provision-load");
        let path = root.join("external.key");
        let key = [42u8; KEY_LEN];
        FileExternalKeyProvider::provision(&path, &key, 1).unwrap();
        let provider = FileExternalKeyProvider::load(&path).unwrap();
        let loaded = provider.active_key().unwrap();
        assert_eq!(loaded.version(), 1);
        assert_eq!(loaded.bytes(), &key);
        let debug_out = format!("{provider:?} {loaded:?}");
        assert!(!debug_out.contains("42"));
        assert!(debug_out.contains("[REDACTED]"));
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn load_rejects_permissive_mode_and_symlink() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = unique_path("reject-bad-key");
        let path = root.join("external.key");
        let link = root.join("link.key");
        FileExternalKeyProvider::provision(&path, &[9u8; KEY_LEN], 1).unwrap();
        symlink(&path, &link).unwrap();
        assert_eq!(
            FileExternalKeyProvider::load(&link).unwrap_err(),
            KeyError::Io
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            FileExternalKeyProvider::load(&path).unwrap_err(),
            KeyError::Io
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn seal_open_prefix_and_downgrade_fail_closed() {
        let mut provider = InMemoryKeyProvider::single(1, [11u8; KEY_LEN]).unwrap();
        provider.add_version(2, [22u8; KEY_LEN], true).unwrap();
        let k1 = provider.key_for_version(1).unwrap();
        let k2 = provider.active_key().unwrap();

        let sealed1 = seal_string(&k1, "secret-api-key").unwrap();
        assert!(sealed1.starts_with(CIPHERTEXT_PREFIX));
        assert_eq!(
            open_string(&provider, &sealed1, false).unwrap(),
            ("secret-api-key".to_owned(), false)
        );
        let sealed2 = seal_string(&k2, "secret-api-key").unwrap();
        assert_ne!(sealed1, sealed2);

        // Prefixed but unknown version or tampered must NEVER fall back to legacy plaintext.
        assert!(open_string(&provider, "rtxe:v1:00000009:deadbeef", true).is_err());
        assert!(open_string(&provider, "rtxe:v2:00000001:deadbeef", true).is_err());
        assert!(open_string(&provider, "legacy-plaintext", false).is_err());
        assert_eq!(
            open_string(&provider, "legacy-plaintext", true).unwrap(),
            ("legacy-plaintext".to_owned(), true)
        );
    }

    #[test]
    fn load_with_previous_supports_rotation_and_rejects_duplicate_versions() {
        let root = unique_path("load-previous");
        let k1_path = root.join("v1.key");
        let k2_path = root.join("v2.key");
        FileExternalKeyProvider::provision(&k1_path, &[1u8; KEY_LEN], 1).unwrap();
        FileExternalKeyProvider::provision(&k2_path, &[2u8; KEY_LEN], 2).unwrap();

        let provider = FileExternalKeyProvider::load_with_previous(&k2_path, &[&k1_path]).unwrap();
        assert_eq!(provider.active_key().unwrap().version(), 2);
        assert_eq!(
            provider.key_for_version(1).unwrap().bytes(),
            &[1u8; KEY_LEN]
        );

        assert_eq!(
            FileExternalKeyProvider::load_with_previous(&k2_path, &[&k2_path]).unwrap_err(),
            KeyError::InvalidKey
        );
        let _ = fs::remove_dir_all(&root);
    }
}
