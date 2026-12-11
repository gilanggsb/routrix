use std::{collections::BTreeMap, fmt, io::Read, path::Path};

use crate::shared::security::{create_new_private_file, open_private_file_readonly, zeroize_bytes};

use super::{ExternalKeyProvider, KEY_FILE_LEN, KEY_LEN, KEY_MAGIC, KeyError, KeyMaterial};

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
    if file.read_exact(&mut bytes).is_err() {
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
