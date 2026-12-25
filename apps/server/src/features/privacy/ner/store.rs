//! On-disk layout of the NER files and the installed-version record.
//!
//! ```text
//! <data>/ner/tmp/        downloads in progress (always wiped at start)
//! <data>/ner/files/      verified files, renamed in from tmp
//! <data>/ner/installed.json   written last: an install exists only when this file is valid
//! ```

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::manifest::Manifest;
use crate::shared::security::{create_private_dir, replace_private_file};

/// A disk operation failed. The caller reports a fixed message.
#[derive(Debug)]
pub struct StoreError;

const RECORD: &str = "installed.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledFile {
    pub name: String,
    pub size: u64,
}

/// What `installed.json` holds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Installed {
    pub version: String,
    pub engine_api: u32,
    pub files: Vec<InstalledFile>,
}

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("ner"),
        }
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    pub fn files_dir(&self) -> PathBuf {
        self.root.join("files")
    }

    /// Path of an installed file (the library and model that T5 loads).
    pub fn file(&self, name: &str) -> PathBuf {
        self.files_dir().join(name)
    }

    fn record(&self) -> PathBuf {
        self.root.join(RECORD)
    }

    /// Startup check. Removes partial downloads, and any install that has no valid record
    /// or lost a file. Returns the install that is left, if any.
    pub fn recover(&self) -> Option<Installed> {
        let _ = fs::remove_dir_all(self.tmp_dir());
        let installed = self.read_record().filter(|i| self.complete(i));
        if installed.is_none() {
            let _ = fs::remove_file(self.record());
            let _ = fs::remove_dir_all(self.files_dir());
        }
        installed
    }

    fn read_record(&self) -> Option<Installed> {
        serde_json::from_slice(&fs::read(self.record()).ok()?).ok()
    }

    fn complete(&self, installed: &Installed) -> bool {
        !installed.files.is_empty()
            && installed.files.iter().all(|f| {
                fs::metadata(self.file(&f.name)).is_ok_and(|m| m.is_file() && m.len() == f.size)
            })
    }

    /// A new empty temp dir (old leftovers removed first).
    pub fn fresh_tmp(&self) -> Result<PathBuf, StoreError> {
        let tmp = self.tmp_dir();
        let _ = fs::remove_dir_all(&tmp);
        create_private_dir(&tmp).map_err(|_| StoreError)?;
        Ok(tmp)
    }

    pub fn clear_tmp(&self) {
        let _ = fs::remove_dir_all(self.tmp_dir());
    }

    /// Moves the verified files from tmp into place, then writes the record last.
    pub fn promote(&self, manifest: &Manifest, files: &[InstalledFile]) -> Result<(), StoreError> {
        let _ = fs::remove_file(self.record());
        let _ = fs::remove_dir_all(self.files_dir());
        create_private_dir(&self.files_dir()).map_err(|_| StoreError)?;
        for file in files {
            fs::rename(self.tmp_dir().join(&file.name), self.file(&file.name))
                .map_err(|_| StoreError)?;
        }
        let record = Installed {
            version: manifest.version.clone(),
            engine_api: manifest.engine_api,
            files: files.to_vec(),
        };
        let bytes = serde_json::to_vec(&record).map_err(|_| StoreError)?;
        replace_private_file(&self.record(), &bytes).map_err(|_| StoreError)?;
        self.clear_tmp();
        Ok(())
    }

    /// Removes the install and any partial download.
    pub fn remove_all(&self) {
        let _ = fs::remove_file(self.record());
        let _ = fs::remove_dir_all(self.files_dir());
        self.clear_tmp();
    }
}
