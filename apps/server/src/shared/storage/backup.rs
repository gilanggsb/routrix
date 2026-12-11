use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::shared::security::{create_private_dir, set_file_mode, validate_private_path};

use super::StorageError;

const TEMP_ATTEMPTS: u64 = 32;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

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

pub(super) fn temp_path(destination: &Path, operation: u64, attempt: u64) -> PathBuf {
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
    let file = open_staged_rw(staged_path)?;
    set_file_mode(&file)?;
    file.sync_all().map_err(|_| StorageError::Io)?;
    drop(file);
    finalize_atomic_rename(staged_path, destination, parent, failpoint)
}

fn open_staged_rw(staged_path: &Path) -> Result<File, StorageError> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options.open(staged_path).map_err(|_| StorageError::Io)
}

pub fn write_backup(destination: &Path, contents: &[u8]) -> Result<(), StorageError> {
    let operation = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    write_backup_inner(destination, contents, operation, BackupFailpoint::None)
}

pub(super) fn write_backup_inner(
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
    if failpoint == BackupFailpoint::Rename || fs::rename(&owned.path, destination).is_err() {
        return Err(StorageError::Io);
    }
    owned.disarm();
    if failpoint == BackupFailpoint::ParentSync {
        return Err(StorageError::DurabilityUncertain);
    }
    sync_parent_directory(parent).map_err(|_| StorageError::DurabilityUncertain)
}

fn finalize_atomic_rename(
    staged_path: &Path,
    destination: &Path,
    parent: &Path,
    failpoint: BackupFailpoint,
) -> Result<(), StorageError> {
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
