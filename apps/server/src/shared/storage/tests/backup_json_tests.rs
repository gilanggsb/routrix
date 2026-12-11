use std::{fs, path::PathBuf};

#[cfg(unix)]
use std::fs::OpenOptions;

use serde_json::json;

#[cfg(unix)]
use crate::shared::security::set_file_mode;
use crate::shared::{
    keys::{ExternalKeyProvider, InMemoryKeyProvider, is_encrypted_value},
    security::create_private_dir,
};

use super::super::{
    StorageError,
    backup::{BackupFailpoint, temp_path, write_backup_inner},
    open_sensitive_json_fields, seal_preserving_sensitive_json_fields, write_backup,
};

const KEY: [u8; 32] = [7; 32];

fn unique_path(name: &str) -> PathBuf {
    fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("routrix-storage-{name}-{}", std::process::id()))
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
        assert!(write_backup_inner(&destination, b"replacement", operation, failpoint).is_err());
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
    assert_eq!(fs::read(&destination).unwrap(), b"replacement");
    assert!(!temp_path(&destination, 400, 0).exists());
    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn set_private_file_mode_enforces_0600_regardless_of_initial_mode() {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let root = unique_path("file-mode-enforcement");
    create_private_dir(&root).unwrap();
    let victim = root.join("permissive.bin");
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o666)
        .open(&victim)
        .unwrap();
    fs::set_permissions(&victim, fs::Permissions::from_mode(0o666)).unwrap();
    assert_eq!(
        fs::metadata(&victim).unwrap().permissions().mode() & 0o777,
        0o666
    );
    set_file_mode(&file).unwrap();
    assert_eq!(
        fs::metadata(&victim).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn seal_preserving_retains_sealed_secrets_without_double_sealing_and_replaces_new() {
    let provider = InMemoryKeyProvider::single(1, KEY).unwrap();
    let active = provider.active_key().unwrap();

    let mut initial = json!({
        "baseUrl": "https://api.example.com/v1",
        "apiKey": "sk-original-secret",
        "token": { "accessToken": "tok-nested-secret" }
    });
    seal_preserving_sensitive_json_fields(None, &mut initial, &active).unwrap();
    let sealed_api_key = initial["apiKey"].as_str().unwrap().to_owned();
    let sealed_nested = initial["token"]["accessToken"].as_str().unwrap().to_owned();
    assert!(is_encrypted_value(&sealed_api_key));
    assert!(is_encrypted_value(&sealed_nested));

    let mut partial_omit = json!({ "baseUrl": "https://updated.example.com/v1" });
    seal_preserving_sensitive_json_fields(Some(&initial), &mut partial_omit, &active).unwrap();
    assert_eq!(partial_omit["apiKey"], sealed_api_key);
    assert_eq!(partial_omit["token"]["accessToken"], sealed_nested);

    let mut partial_redacted = json!({
        "baseUrl": "https://updated.example.com/v1",
        "apiKey": "[REDACTED]",
        "token": { "accessToken": "" }
    });
    seal_preserving_sensitive_json_fields(Some(&initial), &mut partial_redacted, &active).unwrap();
    assert_eq!(partial_redacted["apiKey"], sealed_api_key);
    assert_eq!(partial_redacted["token"]["accessToken"], sealed_nested);

    let mut opened = partial_redacted.clone();
    open_sensitive_json_fields(&mut opened, &provider, false).unwrap();
    assert_eq!(opened["apiKey"], "sk-original-secret");
    assert_eq!(opened["token"]["accessToken"], "tok-nested-secret");

    let mut rotated_secret = json!({
        "baseUrl": "https://updated.example.com/v1",
        "apiKey": "sk-new-secret"
    });
    seal_preserving_sensitive_json_fields(Some(&initial), &mut rotated_secret, &active).unwrap();
    assert_ne!(rotated_secret["apiKey"], sealed_api_key);
    open_sensitive_json_fields(&mut rotated_secret, &provider, false).unwrap();
    assert_eq!(rotated_secret["apiKey"], "sk-new-secret");
    assert_eq!(rotated_secret["token"]["accessToken"], "tok-nested-secret");

    let mut bogus = json!({ "baseUrl": "https://api.example.com/v1", "apiKey": "[REDACTED]" });
    assert_eq!(
        seal_preserving_sensitive_json_fields(None, &mut bogus, &active).unwrap_err(),
        StorageError::InvalidInput
    );
    let mut bogus_nested = json!([{ "apiKey": "[REDACTED]" }]);
    assert_eq!(
        seal_preserving_sensitive_json_fields(None, &mut bogus_nested, &active).unwrap_err(),
        StorageError::InvalidInput
    );

    let mut spoofed = json!({ "apiKey": "rtxe:v1:00000001:deadbeef" });
    seal_preserving_sensitive_json_fields(None, &mut spoofed, &active).unwrap();
    assert_ne!(spoofed["apiKey"], "rtxe:v1:00000001:deadbeef");
    open_sensitive_json_fields(&mut spoofed, &provider, false).unwrap();
    assert_eq!(spoofed["apiKey"], "rtxe:v1:00000001:deadbeef");
}
