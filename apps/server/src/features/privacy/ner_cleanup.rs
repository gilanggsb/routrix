//! Deletes the model files the removed NER feature left in the data directory.
//!
//! Only `ner/files`, `ner/tmp` and `ner/installed.json` belonged to it. `ner` itself goes
//! only when empty, and no symlink is followed, so nothing else can be deleted.

use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
};

use crate::shared::console_log::{LogEntry, console_log};

const ROOT: &str = "ner";
const DIRS: [&str; 2] = ["files", "tmp"];
const RECORD: &str = "installed.json";

/// What one pass did. Paths are relative to the data directory.
#[derive(Debug, Default)]
struct Report {
    removed: Vec<String>,
    failed: Vec<String>,
}

impl Report {
    fn record(&mut self, path: String, outcome: io::Result<()>) {
        match outcome {
            Ok(()) => self.removed.push(path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => self.failed.push(format!("{path}: {}", error.kind())),
        }
    }

    fn log(&self) {
        if !self.removed.is_empty() {
            console_log().push_stderr(LogEntry::info(
                "startup",
                format!("removed old NER files: {}", self.removed.join(", ")),
            ));
        }
        if !self.failed.is_empty() {
            console_log().push_stderr(LogEntry::warn(
                "startup",
                format!("could not remove old NER files: {}", self.failed.join("; ")),
            ));
        }
    }
}

/// Runs the cleanup on its own thread, so startup never waits for it or fails with it.
pub(crate) fn spawn(data_dir: Option<&Path>) -> Option<thread::JoinHandle<()>> {
    let data_dir: PathBuf = data_dir?.to_path_buf();
    thread::Builder::new()
        .name("ner-cleanup".to_owned())
        .spawn(move || clean(&data_dir).log())
        .inspect_err(|error| {
            console_log().push_stderr(LogEntry::warn(
                "startup",
                format!("could not start the old NER file cleanup: {}", error.kind()),
            ));
        })
        .ok()
}

fn clean(data_dir: &Path) -> Report {
    let mut report = Report::default();
    let root = data_dir.join(ROOT);
    match fs::symlink_metadata(&root) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            report
                .failed
                .push(format!("{ROOT}: not a real directory, left as is"));
            return report;
        }
        Err(error) => {
            report.record(ROOT.to_owned(), Err(error));
            return report;
        }
    }
    for name in DIRS {
        remove_entry(&root, name, |path| fs::remove_dir_all(path), &mut report);
    }
    remove_entry(&root, RECORD, |path| fs::remove_file(path), &mut report);
    remove_root_if_empty(&root, &mut report);
    report
}

fn remove_entry(
    root: &Path,
    name: &str,
    remove: impl Fn(&Path) -> io::Result<()>,
    report: &mut Report,
) {
    let path = root.join(name);
    let label = format!("{ROOT}/{name}");
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_symlink() => {
            report.failed.push(format!("{label}: symlink, left as is"))
        }
        Ok(_) => report.record(label, remove(&path)),
        Err(error) => report.record(label, Err(error)),
    }
}

/// `remove_dir` only removes an empty directory; anything unknown keeps `ner` alive.
fn remove_root_if_empty(root: &Path, report: &mut Report) {
    match fs::remove_dir(root) {
        Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {}
        outcome => report.record(ROOT.to_owned(), outcome),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::{clean, spawn};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "routrix-ner-cleanup-{}-{nanos}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    fn old_layout(data: &Path) {
        write(&data.join("ner/files/model.onnx"));
        write(&data.join("ner/tmp/model.onnx"));
        write(&data.join("ner/installed.json"));
    }

    #[test]
    fn removes_the_full_old_layout_in_the_background() {
        let data = TempDir::new();
        old_layout(&data.0);
        write(&data.0.join("db/routrix.db"));

        spawn(Some(&data.0)).unwrap().join().unwrap();

        assert!(!data.0.join("ner").exists());
        assert!(data.0.join("db/routrix.db").exists());
    }

    #[test]
    fn keeps_unknown_entries_and_other_data() {
        let data = TempDir::new();
        old_layout(&data.0);
        let kept = ["ner/notes.txt", "files/a", "tmp/b", "installed.json"];
        for path in kept {
            write(&data.0.join(path));
        }

        let report = clean(&data.0);

        assert_eq!(
            report.removed,
            ["ner/files", "ner/tmp", "ner/installed.json"]
        );
        assert!(report.failed.is_empty());
        for path in kept {
            assert!(data.0.join(path).exists(), "{path}");
        }
        assert!(!data.0.join("ner/files").exists());
    }

    #[test]
    fn missing_folder_no_data_dir_and_second_run_are_silent() {
        let data = TempDir::new();
        let missing = clean(&data.0);
        old_layout(&data.0);
        clean(&data.0);
        let second = clean(&data.0);

        for report in [missing, second] {
            assert!(report.removed.is_empty() && report.failed.is_empty());
        }
        assert!(spawn(None).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_root_is_left_alone() {
        let data = TempDir::new();
        let outside = TempDir::new();
        old_layout(&outside.0);
        std::os::unix::fs::symlink(outside.0.join("ner"), data.0.join("ner")).unwrap();

        let report = clean(&data.0);

        assert!(report.removed.is_empty());
        assert_eq!(report.failed, ["ner: not a real directory, left as is"]);
        assert!(data.0.join("ner").is_symlink());
        assert!(outside.0.join("ner/files/model.onnx").exists());
        assert!(outside.0.join("ner/tmp/model.onnx").exists());
        assert!(outside.0.join("ner/installed.json").exists());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_entries_keep_their_targets() {
        let data = TempDir::new();
        let outside = TempDir::new();
        fs::create_dir(data.0.join("ner")).unwrap();
        for (name, target) in [
            ("files", "files/model.onnx"),
            ("tmp", "tmp/part"),
            ("installed.json", "installed.json"),
        ] {
            write(&outside.0.join(target));
            std::os::unix::fs::symlink(outside.0.join(name), data.0.join("ner").join(name))
                .unwrap();
        }

        let report = clean(&data.0);

        assert!(report.removed.is_empty());
        assert_eq!(report.failed.len(), 3);
        assert!(outside.0.join("files/model.onnx").exists());
        assert!(outside.0.join("tmp/part").exists());
        assert!(outside.0.join("installed.json").exists());
    }

    #[cfg(unix)]
    #[test]
    fn permission_error_is_reported_with_a_relative_path() {
        use std::os::unix::fs::PermissionsExt;

        let data = TempDir::new();
        old_layout(&data.0);
        let files = data.0.join("ner/files");
        fs::set_permissions(&files, fs::Permissions::from_mode(0o500)).unwrap();
        // Root ignores the mode, so the failure cannot be produced.
        if fs::write(files.join("probe"), b"x").is_ok() {
            return;
        }

        let report = clean(&data.0);
        fs::set_permissions(&files, fs::Permissions::from_mode(0o700)).unwrap();

        assert_eq!(report.failed, ["ner/files: permission denied"]);
        assert_eq!(report.removed, ["ner/tmp", "ner/installed.json"]);
        assert!(files.join("model.onnx").exists());
    }
}
