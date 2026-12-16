#[cfg(unix)]
mod unix_umask_tests {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process::Command,
        sync::atomic::{AtomicU64, Ordering},
    };

    use server::{
        db::Database,
        keys::{FileExternalKeyProvider, InMemoryKeyProvider},
    };

    fn unique_dir(name: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "routrix-umask-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[tokio::test]
    async fn child_umask_probe() {
        let Ok(umask_str) = std::env::var("ROUTRIX_UMASK_MODE") else {
            return;
        };
        let root = PathBuf::from(std::env::var("ROUTRIX_UMASK_DIR").unwrap());
        let mask = u16::from_str_radix(&umask_str, 8).unwrap();
        // Safe in this isolated child process before spawning async DB work.
        unsafe {
            libc::umask(mask as libc::mode_t);
        }

        let key_path = root.join("external.key");
        FileExternalKeyProvider::provision(&key_path, &[33u8; 32], 1).unwrap();
        let data_dir = root.join("data");
        let db = Database::open(&data_dir).await.unwrap();
        let keys = InMemoryKeyProvider::single(1, [33u8; 32]).unwrap();
        db.migrate(&keys).await.unwrap();
        db.insert_api_key(&keys, "k1", "secret-val", "n1", "2026-12-09T00:00:00Z")
            .await
            .unwrap();
        let backup_path = data_dir.join("backups/umask-backup.sqlite");
        db.backup_live_to(&backup_path).await.unwrap();

        assert_eq!(mode(&key_path), 0o600);
        assert_eq!(mode(&data_dir), 0o700);
        assert_eq!(mode(&data_dir.join("db")), 0o700);
        assert_eq!(mode(&data_dir.join("backups")), 0o700);
        assert_eq!(mode(db.db_path()), 0o600);
        assert_eq!(mode(&backup_path), 0o600);
        for suffix in ["-wal", "-shm"] {
            let mut os = db.db_path().as_os_str().to_os_string();
            os.push(suffix);
            let sidecar = PathBuf::from(os);
            if sidecar.exists() {
                assert_eq!(mode(&sidecar), 0o600);
            }
        }
        db.close().await;
    }

    #[test]
    fn restrictive_modes_hold_under_permissive_and_strict_child_umasks() {
        let exe = std::env::current_exe().unwrap();
        for umask in ["0002", "0077"] {
            let root = unique_dir(umask);
            fs::create_dir_all(&root).unwrap();
            let output = Command::new(&exe)
                .args([
                    "--exact",
                    "unix_umask_tests::child_umask_probe",
                    "--nocapture",
                ])
                .env("ROUTRIX_UMASK_MODE", umask)
                .env("ROUTRIX_UMASK_DIR", &root)
                .output()
                .unwrap();
            let _ = fs::remove_dir_all(&root);
            assert!(
                output.status.success(),
                "umask {umask} child failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}
