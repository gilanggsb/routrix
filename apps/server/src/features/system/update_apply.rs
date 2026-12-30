//! "Update now": asks the host helper (`deploy/update-helper.sh`) for an update
//! by creating an empty request file, and reads the progress it reports. The app
//! names no version and has no access to Docker.

use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::version::{current_build, is_release_version};

/// Set only by `deploy/compose.updater.yaml`.
const DIR_ENV: &str = "ROUTRIX_UPDATER_DIR";
/// The helper writes one short line.
const MAX_STATUS_BYTES: u64 = 8 * 1024;
/// A "running" status older than this no longer blocks a retry and is reported
/// as failed: the helper is then gone or stuck. A real overlap is still safe,
/// because the helper runs one update at a time.
const STALE_RUNNING_SECS: u64 = 60 * 60;
const STALE_MESSAGE: &str = "The update stopped reporting. Check the server with: \
     journalctl -u routrix-updater";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Idle,
    Running,
    Succeeded,
    Failed,
    RolledBack,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    Check,
    Verify,
    Download,
    Backup,
    Start,
    Rollback,
}

/// `status/status.json` as `deploy/update-lib.sh` writes it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    state: State,
    step: Option<Step>,
    from: Option<String>,
    to: Option<String>,
    message: String,
    updated_at: u64,
}

#[derive(Serialize)]
pub(super) struct Snapshot {
    available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    requested: bool,
    status: Option<Status>,
}

#[derive(Debug)]
pub(super) enum RequestError {
    Unavailable(&'static str),
    Pending,
    Running,
    Write(io::ErrorKind),
}

pub(crate) struct Updater {
    dir: Option<PathBuf>,
    release: bool,
}

impl Default for Updater {
    fn default() -> Self {
        let dir = std::env::var_os(DIR_ENV).filter(|dir| !dir.is_empty());
        Self::new(dir.map(PathBuf::from), current_build().version.is_some())
    }
}

impl Updater {
    pub(crate) fn new(dir: Option<PathBuf>, release: bool) -> Self {
        Self { dir, release }
    }

    /// The updater folder, or why this server cannot update itself.
    fn dir(&self) -> Result<&Path, &'static str> {
        if !self.release {
            return Err("Updates from Settings need a release build.");
        }
        self.dir
            .as_deref()
            .filter(|dir| dir.join("request").is_dir() && status_file(dir).is_file())
            .ok_or("The update helper is not installed on this server.")
    }

    pub(super) fn snapshot(&self, now_secs: u64) -> Snapshot {
        match self.dir() {
            Ok(dir) => Snapshot {
                available: true,
                reason: None,
                requested: request_file(dir).symlink_metadata().is_ok(),
                status: read_status(dir, now_secs),
            },
            Err(reason) => Snapshot {
                available: false,
                reason: Some(reason),
                requested: false,
                status: None,
            },
        }
    }

    /// Creates the empty request file that starts the helper.
    pub(super) fn request(&self, now_secs: u64) -> Result<(), RequestError> {
        let dir = self.dir().map_err(RequestError::Unavailable)?;
        if read_status(dir, now_secs).is_some_and(|status| status.state == State::Running) {
            return Err(RequestError::Running);
        }
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(request_file(dir))
        {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                Err(RequestError::Pending)
            }
            Err(error) => Err(RequestError::Write(error.kind())),
        }
    }
}

fn request_file(dir: &Path) -> PathBuf {
    dir.join("request/request")
}

fn status_file(dir: &Path) -> PathBuf {
    dir.join("status/status.json")
}

/// `None` for a missing, too large or unknown status: the dashboard then knows
/// nothing, and the helper's own lock still prevents a second run.
fn read_status(dir: &Path, now_secs: u64) -> Option<Status> {
    let mut content = Vec::new();
    File::open(status_file(dir))
        .ok()?
        .take(MAX_STATUS_BYTES + 1)
        .read_to_end(&mut content)
        .ok()?;
    if content.len() as u64 > MAX_STATUS_BYTES {
        return None;
    }
    let mut status: Status = serde_json::from_slice(&content).ok()?;
    status.from = status.from.filter(|version| is_release_version(version));
    status.to = status.to.filter(|version| is_release_version(version));
    if status.state == State::Running
        && now_secs.saturating_sub(status.updated_at) > STALE_RUNNING_SECS
    {
        status.state = State::Failed;
        status.message = STALE_MESSAGE.to_owned();
    }
    Some(status)
}
