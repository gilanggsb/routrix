use std::{fs, path::PathBuf};

#[cfg(unix)]
use std::os::unix;

use super::super::{
    SecurityError, create_new_private_file, create_private_dir, write_private_file,
};

fn unique_test_path(name: &str) -> PathBuf {
    fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("routrix-{name}-{}", std::process::id()))
}

#[test]
fn restrictive_filesystem_helpers_set_modes_on_supported_platforms() {
    let root = unique_test_path("security-modes");
    let file = root.join("secret.bin");
    let result = (|| {
        create_private_dir(&root)?;
        write_private_file(&file, b"fixture")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&root)
                    .map_err(|_| SecurityError::Io)?
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(&file)
                    .map_err(|_| SecurityError::Io)?
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        #[cfg(not(unix))]
        eprintln!(
            "SKIPPED: 0700/0600 mode assertions unsupported on non-Unix platform; \
             directory/file creation behavior still exercised"
        );
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_file(&file);
    let _ = fs::remove_dir(&root);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn create_new_private_file_is_private_at_creation_and_rejects_existing() {
    use std::os::unix::fs::PermissionsExt;

    let root = unique_test_path("security-create-new-private");
    let file = root.join("secret.bin");
    let result = (|| {
        create_private_dir(&root)?;
        create_new_private_file(&file, b"fixture")?;
        assert_eq!(
            fs::metadata(&file)
                .map_err(|_| SecurityError::Io)?
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert!(create_new_private_file(&file, b"replacement").is_err());
        assert_eq!(fs::read(&file).map_err(|_| SecurityError::Io)?, b"fixture");
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_file(&file);
    let _ = fs::remove_dir(&root);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn create_new_private_file_rejects_intermediate_symlink_and_traversal() {
    let root = unique_test_path("security-create-new-path");
    let real = root.join("real");
    let linked = root.join("linked");
    let result = (|| {
        create_private_dir(&real)?;
        unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
        assert!(create_new_private_file(&linked.join("secret.bin"), b"fixture").is_err());
        assert!(
            create_new_private_file(&real.join("..").join("real").join("secret.bin"), b"fixture")
                .is_err()
        );
        assert!(!real.join("secret.bin").exists());
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_dir_all(&root);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn private_file_write_rejects_symlink_at_target() {
    let root = unique_test_path("security-symlink-target");
    let real = root.join("real.bin");
    let link = root.join("link.bin");
    let result = (|| {
        create_private_dir(&root)?;
        fs::write(&real, b"real").map_err(|_| SecurityError::Io)?;
        unix::fs::symlink(&real, &link).map_err(|_| SecurityError::Io)?;
        assert!(write_private_file(&link, b"fixture").is_err());
        assert_eq!(
            fs::read(&real).map_err(|_| SecurityError::Io)?,
            b"real".to_vec()
        );
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_file(&real);
    let _ = fs::remove_file(&link);
    let _ = fs::remove_dir(&root);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn private_file_write_rejects_symlink_parent() {
    let outer = unique_test_path("security-symlink-parent");
    let inner = outer.join("real");
    let linked = unique_test_path("security-symlink-parent-link");
    let result = (|| {
        create_private_dir(&inner)?;
        unix::fs::symlink(&inner, &linked).map_err(|_| SecurityError::Io)?;
        let target = linked.join("secret.bin");
        assert!(write_private_file(&target, b"fixture").is_err());
        assert!(!target.exists());
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_dir_all(&inner);
    let _ = fs::remove_file(&linked);
    let _ = fs::remove_dir(&outer);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn private_file_write_rejects_nested_symlink_ancestor() {
    let root = unique_test_path("security-symlink-nested");
    let real = root.join("a").join("real");
    let linked = root.join("a").join("link");
    let result = (|| {
        create_private_dir(&real)?;
        unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
        let target = linked.join("deep").join("secret.bin");
        assert!(write_private_file(&target, b"fixture").is_err());
        assert!(!target.exists());
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_dir_all(&root);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn private_file_write_rejects_traversal_through_symlinked_component() {
    let root = unique_test_path("security-symlink-traversal");
    let real = root.join("real");
    let linked = root.join("link");
    let result = (|| {
        create_private_dir(&real)?;
        unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
        let smuggled = root.join("link").join("..").join("secret.bin");
        assert!(write_private_file(&smuggled, b"fixture").is_err());
        assert!(!smuggled.exists());
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_dir_all(&root);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn private_file_write_rejects_parent_dir_component() {
    let root = unique_test_path("security-parent-component");
    let result = (|| {
        create_private_dir(&root)?;
        let with_dotdot = root
            .join("..")
            .join(format!("routrix-r3-{}", std::process::id()));
        assert!(write_private_file(&with_dotdot, b"fixture").is_err());
        let with_dot = root.join(".").join("secret.bin");
        assert!(write_private_file(&with_dot, b"fixture").is_err());
        assert!(!root.join("secret.bin").exists());
        let _ = fs::remove_dir_all(&with_dotdot);
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_dir(&root);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn create_private_dir_enforces_0700_on_every_created_level() {
    let root = unique_test_path("security-nested-modes");
    let deep = root.join("l1").join("l2").join("l3");
    let result = (|| {
        create_private_dir(&deep)?;
        use std::os::unix::fs::PermissionsExt;
        for level in [
            root.clone(),
            root.join("l1"),
            root.join("l1").join("l2"),
            deep.clone(),
        ] {
            let mode = fs::metadata(&level)
                .map_err(|_| SecurityError::Io)?
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700, "level {level:?} not 0700");
        }
        fs::set_permissions(&deep, fs::Permissions::from_mode(0o755))
            .map_err(|_| SecurityError::Io)?;
        create_private_dir(&deep)?;
        let mode = fs::metadata(&deep)
            .map_err(|_| SecurityError::Io)?
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_dir_all(&root);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn create_private_dir_rejects_existing_symlink() {
    let root = unique_test_path("security-dir-symlink");
    let real = root.join("real");
    let linked = root.join("link");
    let result = (|| {
        create_private_dir(&real)?;
        unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
        assert!(create_private_dir(&linked).is_err());
        assert!(create_private_dir(&linked.join("sub")).is_err());
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_dir_all(&root);
    result.unwrap();
}

#[cfg(unix)]
#[test]
fn create_private_dir_rejects_symlinked_ancestor() {
    let root = unique_test_path("security-dir-symlink-ancestor");
    let real = root.join("real");
    let linked = root.join("linked");
    let result = (|| {
        create_private_dir(&real)?;
        unix::fs::symlink(&real, &linked).map_err(|_| SecurityError::Io)?;
        assert!(create_private_dir(&linked.join("sub")).is_err());
        assert!(!linked.join("sub").exists());
        Ok::<(), SecurityError>(())
    })();
    let _ = fs::remove_dir_all(&root);
    result.unwrap();
}
