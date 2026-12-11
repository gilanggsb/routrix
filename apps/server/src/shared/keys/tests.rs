use std::{fs, path::PathBuf};

use super::*;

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
