//! The background install job: download each asset, verify, extract, then promote.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use super::{
    Shared,
    archive::{ExtractError, extract_member},
    download::DownloadError,
    lock,
    manifest::{Asset, Manifest},
    resting,
    retry::fetch,
    store::{InstalledFile, Store},
};
use crate::shared::outbound::OutboundClient;

pub(super) struct Job {
    pub store: Store,
    pub client: OutboundClient,
    pub manifest: Arc<Manifest>,
    pub allow_http: bool,
    pub shared: Arc<Mutex<Shared>>,
    pub cancel: Arc<AtomicBool>,
    /// Pauses between download tries (tests make them short).
    pub backoff: Vec<std::time::Duration>,
}

const FAIL_ARCHIVE: &str = "The runtime archive did not contain the expected library.";

pub(super) async fn run(job: Job) {
    let result = install(&job).await;
    job.store.clear_tmp();
    let mut shared = lock(&job.shared);
    match result {
        Ok(installed) => {
            shared.installed = Some(installed);
            shared.status = super::Status::Ready;
        }
        Err(Failure::Cancelled) => {
            shared.status = resting(shared.installed.as_ref(), &job.manifest);
        }
        Err(Failure::Reason(reason)) => shared.status = super::Status::Failed(reason),
    }
}

enum Failure {
    Cancelled,
    Reason(String),
}

impl From<DownloadError> for Failure {
    fn from(error: DownloadError) -> Self {
        match error {
            DownloadError::Cancelled => Self::Cancelled,
            other => Self::Reason(other.reason().to_owned()),
        }
    }
}

fn fail(reason: &str) -> Failure {
    Failure::Reason(reason.to_owned())
}

fn set_progress(shared: &Mutex<Shared>, bytes: u64, total: u64) {
    lock(shared).status = super::Status::Downloading { bytes, total };
}

async fn install(job: &Job) -> Result<super::store::Installed, Failure> {
    let tmp = job
        .store
        .fresh_tmp()
        .map_err(|_| fail(DownloadError::Disk.reason()))?;
    let total = job.manifest.total_bytes();
    let mut done = 0u64;
    for asset in &job.manifest.assets {
        let part = tmp.join(format!("{}.part", asset.name));
        let base = done;
        let shared = job.shared.clone();
        fetch(
            &job.client,
            asset,
            job.allow_http,
            &part,
            &job.cancel,
            &job.backoff,
            move |b| {
                set_progress(&shared, base + b, total);
            },
        )
        .await?;
        done += asset.size;
    }
    lock(&job.shared).status = super::Status::Verifying;
    let mut files = Vec::new();
    for asset in &job.manifest.assets {
        files.push(finish_asset(&tmp, asset).await?);
    }
    if job.cancel.load(Ordering::SeqCst) {
        return Err(Failure::Cancelled);
    }
    job.store
        .promote(&job.manifest, &files)
        .map_err(|_| fail(DownloadError::Disk.reason()))?;
    Ok(super::store::Installed {
        version: job.manifest.version.clone(),
        engine_api: job.manifest.engine_api,
        files,
    })
}

/// Turns the verified `.part` file into the final file (extracting the library from an
/// archive). Returns the entry for the install record.
async fn finish_asset(tmp: &std::path::Path, asset: &Asset) -> Result<InstalledFile, Failure> {
    let part = tmp.join(format!("{}.part", asset.name));
    let dest = tmp.join(&asset.name);
    let size = match &asset.extract {
        None => {
            std::fs::rename(&part, &dest).map_err(|_| fail(DownloadError::Disk.reason()))?;
            asset.size
        }
        Some(extract) => {
            let (member, max) = (extract.member.clone(), extract.max_bytes);
            let (part2, dest2) = (part.clone(), dest.clone());
            let outcome =
                tokio::task::spawn_blocking(move || extract_member(&part2, &member, &dest2, max))
                    .await
                    .map_err(|_| fail(FAIL_ARCHIVE))?;
            let _ = std::fs::remove_file(&part);
            outcome.map_err(|e| match e {
                ExtractError::Io => fail(DownloadError::Disk.reason()),
                _ => fail(FAIL_ARCHIVE),
            })?
        }
    };
    Ok(InstalledFile {
        name: asset.name.clone(),
        size,
    })
}
