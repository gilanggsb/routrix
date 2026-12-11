use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
};

use super::SecurityError;

pub fn create_private_dir(path: &Path) -> Result<(), SecurityError> {
    reject_symlink(path)?;
    reject_symlink_ancestors(path)?;
    let mut accumulated = PathBuf::new();
    for component in path.components() {
        ensure_dir_component(&mut accumulated, component)?;
    }
    // Also enforce the policy when the requested directory already existed.
    set_directory_mode(path)
}

fn ensure_dir_component(
    accumulated: &mut PathBuf,
    component: Component<'_>,
) -> Result<(), SecurityError> {
    match component {
        Component::Prefix(_) | Component::RootDir => {
            accumulated.push(component);
            Ok(())
        }
        Component::Normal(part) => {
            accumulated.push(part);
            reject_symlink(accumulated)?;
            create_missing_dir_with_mode(accumulated)
        }
        Component::CurDir | Component::ParentDir => Err(SecurityError::Io),
    }
}

fn create_missing_dir_with_mode(path: &Path) -> Result<(), SecurityError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(SecurityError::Io),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path).map_err(|_| SecurityError::Io)?;
            set_directory_mode(path)
        }
        Err(_) => Err(SecurityError::Io),
    }
}

/// Validates that `path` contains no explicit traversal or symlinked component.
///
/// This std-based component walk is not atomic against concurrent ancestor
/// replacement. The final open performed by callers must still use
/// `O_NOFOLLOW` on Unix.
pub fn validate_private_path(path: &Path) -> Result<(), SecurityError> {
    reject_symlink(path)?;
    reject_symlink_ancestors(path)
}

/// Creates a new private file and refuses to reuse an existing destination.
pub fn create_new_private_file(path: &Path, contents: &[u8]) -> Result<(), SecurityError> {
    validate_private_path(path)?;
    ensure_parent_dir(path)?;
    let mut file = open_private_writer(path, true)?;
    file.write_all(contents).map_err(|_| SecurityError::Io)?;
    file.sync_all().map_err(|_| SecurityError::Io)
}

/// Writes without following symlinks: an existing symlink at `path` or any
/// symlinked ancestor is rejected instead of being followed.
pub fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), SecurityError> {
    validate_private_path(path)?;
    ensure_parent_dir(path)?;
    reject_symlink(path)?;
    let mut file = open_private_writer(path, false)?;
    set_file_mode(&file)?;
    file.write_all(contents).map_err(|_| SecurityError::Io)?;
    file.sync_all().map_err(|_| SecurityError::Io)
}

fn ensure_parent_dir(path: &Path) -> Result<(), SecurityError> {
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            create_private_dir(parent)?;
        }
        validate_private_path(parent)?;
    }
    Ok(())
}

fn open_private_writer(path: &Path, create_new: bool) -> Result<File, SecurityError> {
    let mut options = OpenOptions::new();
    options.write(true);
    if create_new {
        options.create_new(true);
    } else {
        options.create(true).truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    options.open(path).map_err(|_| SecurityError::Io)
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
/// symlinked component past an ancestor scan.
fn reject_symlink_ancestors(path: &Path) -> Result<(), SecurityError> {
    reject_raw_dot_segments(path)?;
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => normalized.push(component),
            Component::CurDir | Component::ParentDir => return Err(SecurityError::Io),
            Component::Normal(part) => normalized.push(part),
        }
    }
    let mut accumulated = PathBuf::new();
    for component in normalized.components() {
        if let Component::Normal(part) = component {
            accumulated.push(part);
            reject_symlink(&accumulated)?;
        } else {
            accumulated.push(component);
        }
    }
    Ok(())
}

fn reject_raw_dot_segments(path: &Path) -> Result<(), SecurityError> {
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
    #[cfg(not(unix))]
    let _ = path;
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

/// Validates and opens an existing private file read-only without following
/// symlinks. On Unix, enforces exact `0600` permissions.
pub fn open_private_file_readonly(path: &Path) -> Result<File, SecurityError> {
    validate_private_path(path)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|_| SecurityError::Io)?;
    let metadata = file.metadata().map_err(|_| SecurityError::Io)?;
    if !metadata.is_file() {
        return Err(SecurityError::Io);
    }
    enforce_private_file_mode(&metadata)?;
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
            enforce_private_file_mode(&metadata)?;
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(SecurityError::Io),
    }
}

fn enforce_private_file_mode(metadata: &fs::Metadata) -> Result<(), SecurityError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o777 != 0o600 {
            return Err(SecurityError::Io);
        }
    }
    #[cfg(not(unix))]
    let _ = metadata;
    Ok(())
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
