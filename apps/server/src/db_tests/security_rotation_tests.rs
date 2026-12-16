use std::fs;

use serde_json::{Value, json};

use crate::{
    db::{Database, DbError, ProviderConnectionInput},
    keys::InMemoryKeyProvider,
    security::{create_new_private_file, create_private_dir},
    shared::storage::BackupFailpoint,
    storage::StorageError,
};

use super::unique_dir;

#[tokio::test]
async fn encryption_rotation_export_import_and_mitm_projection() {
    let root = unique_dir("rotation-export");
    let mut keys = InMemoryKeyProvider::single(1, [1u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    db.set_mitm_sudo_encrypted_for_test("iv:tag:secret")
        .await
        .unwrap();
    db.patch_settings(&serde_json::from_value(json!({"logLevel": "info"})).unwrap())
        .await
        .unwrap();
    let projected = db.get_settings_projected().await.unwrap();
    assert_eq!(projected["mitmSudoConfigured"], true);
    assert!(projected.get("mitmSudoEncrypted").is_none());

    db.insert_api_key(
        &keys,
        "k1",
        "issued-key-1",
        "default",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();
    db.update_api_key_metadata(
        "k1",
        None,
        None,
        None,
        None,
        [
            Some(Some(123)),
            None,
            Some(Some(999)),
            Some(Some(7)),
            Some(Some(2)),
        ],
    )
    .await
    .unwrap();
    db.upsert_provider_connection(
        &keys,
        &ProviderConnectionInput {
            id: "c1".to_owned(),
            provider: "claude".to_owned(),
            auth_type: "oauth".to_owned(),
            name: "acct".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({"accessToken": "tok-access", "nested": {"idToken": "tok-id"}}),
            created_at: "2026-12-09T00:00:00Z".to_owned(),
            updated_at: "2026-12-09T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    let runtime = db
        .resolve_api_key_for_request("issued-key-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            runtime.daily_token_limit,
            runtime.monthly_token_limit,
            runtime.lifetime_token_limit,
            runtime.rpm_limit,
            runtime.concurrent_limit
        ),
        (Some(123), None, Some(999), Some(7), Some(2))
    );
    assert_eq!(
        db.get_active_api_key_access_record("k1")
            .await
            .unwrap()
            .unwrap(),
        runtime
    );

    // Key rotation from v1 -> v2.
    keys.add_version(2, [2u8; 32], true).unwrap();
    assert_eq!(db.rotate_encryption_key(&keys, 2, false).await.unwrap(), 1);
    // The gateway key is never stored: only its hash, in both columns.
    let (raw_k1, hash_k1): (String, String) =
        sqlx::query_as("SELECT key, keyHash FROM apiKeys WHERE id = 'k1'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(raw_k1, hash_k1);
    assert!(!raw_k1.contains("issued-key-1"));
    assert!(!raw_k1.starts_with("rtxe:"));
    assert!(
        db.resolve_api_key_for_request("issued-key-1")
            .await
            .unwrap()
            .is_some()
    );

    let wrong_keys = InMemoryKeyProvider::single(2, [99u8; 32]).unwrap();

    // Export omits mitmSudoEncrypted & plaintext secrets.
    let exported = db.export_database(&keys).await.unwrap();
    let serialized = serde_json::to_string(&exported).unwrap();
    assert!(!serialized.contains("issued-key-1"));
    assert!(!serialized.contains("tok-access"));
    assert!(!serialized.contains("tok-id"));
    assert!(!serialized.contains("mitmSudoEncrypted"));
    assert!(!serialized.contains("iv:tag:secret"));
    assert_eq!(exported["settings"]["mitmSudoConfigured"], true);
    let exported_key = &exported["apiKeys"][0];
    assert_eq!(exported_key["dailyTokenLimit"], 123);
    assert_eq!(exported_key["monthlyTokenLimit"], Value::Null);
    assert_eq!(exported_key["lifetimeTokenLimit"], 999);
    assert_eq!(exported_key["rpmLimit"], 7);
    assert_eq!(exported_key["concurrentLimit"], 2);

    // Import with wrong key fails atomically and preserves target state.
    assert!(db.import_database(&wrong_keys, &exported).await.is_err());
    assert!(
        db.resolve_api_key_for_request("issued-key-1")
            .await
            .unwrap()
            .is_some()
    );
    // Export carries the hash, not the key.
    assert_eq!(exported_key["keyHash"], hash_k1);
    assert!(exported_key.get("key").is_none());

    // Import into fresh target leaves mitmSudoConfigured false.
    let fresh_root = unique_dir("rotation-fresh");
    let fresh_db = Database::open(&fresh_root).await.unwrap();
    fresh_db.migrate(&keys).await.unwrap();
    fresh_db.import_database(&keys, &exported).await.unwrap();
    assert_eq!(
        fresh_db.get_settings_projected().await.unwrap()["mitmSudoConfigured"],
        false
    );
    // Key issued on the source machine still authenticates on the target.
    assert!(
        fresh_db
            .resolve_api_key_for_request("issued-key-1")
            .await
            .unwrap()
            .is_some()
    );
    let fresh_raw: String = sqlx::query_scalar("SELECT key FROM apiKeys WHERE id = 'k1'")
        .fetch_one(&fresh_db.pool)
        .await
        .unwrap();
    assert_eq!(fresh_raw, hash_k1);

    let imported = fresh_db.get_api_key_metadata("k1").await.unwrap().unwrap();
    for field in [
        "dailyTokenLimit",
        "monthlyTokenLimit",
        "lifetimeTokenLimit",
        "rpmLimit",
        "concurrentLimit",
    ] {
        assert_eq!(imported[field], exported_key[field]);
    }
    let mut invalid_export = exported.clone();
    invalid_export["apiKeys"][0]["rpmLimit"] = json!(0);
    assert!(
        fresh_db
            .import_database(&keys, &invalid_export)
            .await
            .is_err()
    );
    assert_eq!(
        fresh_db.get_api_key_metadata("k1").await.unwrap().unwrap(),
        imported
    );
    let mut legacy = exported.clone();
    let legacy_key = legacy["apiKeys"][0].as_object_mut().unwrap();
    for field in [
        "dailyTokenLimit",
        "monthlyTokenLimit",
        "lifetimeTokenLimit",
        "rpmLimit",
        "concurrentLimit",
    ] {
        legacy_key.remove(field);
    }
    fresh_db.import_database(&keys, &legacy).await.unwrap();
    let legacy_metadata = fresh_db.get_api_key_metadata("k1").await.unwrap().unwrap();
    for field in [
        "dailyTokenLimit",
        "monthlyTokenLimit",
        "lifetimeTokenLimit",
        "rpmLimit",
        "concurrentLimit",
    ] {
        assert!(legacy_metadata.get(field).unwrap().is_null());
    }

    // Old export format (sealed `key`, no `keyHash`) is still accepted and hashed.
    let mut old_format = exported.clone();
    let old_row = old_format["apiKeys"][0].as_object_mut().unwrap();
    old_row.remove("keyHash");
    old_row.insert(
        "key".to_owned(),
        Value::String(
            crate::shared::keys::seal_string(
                &crate::shared::keys::ExternalKeyProvider::active_key(&keys).unwrap(),
                "issued-key-1",
            )
            .unwrap(),
        ),
    );
    fresh_db.import_database(&keys, &old_format).await.unwrap();
    assert!(
        fresh_db
            .resolve_api_key_for_request("issued-key-1")
            .await
            .unwrap()
            .is_some()
    );
    let mut bad_hash = exported.clone();
    bad_hash["apiKeys"][0]["keyHash"] = json!("not-a-hash");
    assert!(fresh_db.import_database(&keys, &bad_hash).await.is_err());

    // Live backup & restore + DurabilityUncertain check.
    let live_backup = root.join("backups/live.sqlite");
    db.backup_live_to(&live_backup).await.unwrap();
    assert_eq!(
        db.backup_live_inner(&live_backup, BackupFailpoint::ParentSync)
            .await
            .unwrap_err(),
        DbError::Storage(StorageError::DurabilityUncertain)
    );
    let restored_root = unique_dir("restored");
    let restored_db = Database::open(&restored_root).await.unwrap();
    restored_db.migrate(&keys).await.unwrap();
    restored_db
        .restore_live_from(&live_backup, &keys)
        .await
        .unwrap();
    assert_eq!(
        restored_db
            .get_provider_connection_decrypted(&keys, "c1", false)
            .await
            .unwrap()
            .unwrap()
            .data["nested"]["idToken"],
        "tok-id"
    );

    db.close().await;
    fresh_db.close().await;
    restored_db.close().await;
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&fresh_root);
    let _ = fs::remove_dir_all(&restored_root);
}

#[cfg(unix)]
#[tokio::test]
async fn loose_existing_db_file_and_loose_restore_source_fail_closed() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = unique_dir("loose-db");
    create_private_dir(&root).unwrap();
    create_private_dir(&root.join("db")).unwrap();
    let db_file = root.join("db/data.sqlite");
    fs::write(&db_file, b"").unwrap();
    fs::set_permissions(&db_file, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        Database::open(&root).await.unwrap_err(),
        DbError::Permission
    );

    let clean_root = unique_dir("loose-restore");
    let db = Database::open(&clean_root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    let keys = InMemoryKeyProvider::single(1, [4u8; 32]).unwrap();
    let backup = clean_root.join("backups/snapshot.sqlite");
    db.backup_live_to(&backup).await.unwrap();
    let symlink_backup = clean_root.join("backups/link.sqlite");
    symlink(&backup, &symlink_backup).unwrap();
    assert_eq!(
        db.restore_live_from(&symlink_backup, &keys)
            .await
            .unwrap_err(),
        DbError::Permission
    );
    fs::set_permissions(&backup, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        db.restore_live_from(&backup, &keys).await.unwrap_err(),
        DbError::Permission
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&clean_root);
}

#[tokio::test]
async fn rtxe_prefixed_plaintext_secrets_and_spoofed_legacy_ciphertext_are_safe() {
    let root = unique_dir("rtxe-prefix-safety");
    let keys = InMemoryKeyProvider::single(1, [12u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    db.upsert_provider_connection(
        &keys,
        &ProviderConnectionInput {
            id: "c-prefix".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "prefixed".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({
                "apiKey": "rtxe:literal-user-secret",
                "token": {"accessToken": "nested-secret"}
            }),
            created_at: "2026-12-09T00:00:00Z".to_owned(),
            updated_at: "2026-12-09T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    let raw_data: String =
        sqlx::query_scalar("SELECT data FROM providerConnections WHERE id = 'c-prefix'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(!raw_data.contains("rtxe:literal-user-secret"));
    assert!(!raw_data.contains("nested-secret"));

    let conn = db
        .get_provider_connection_decrypted(&keys, "c-prefix", false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(conn.data["apiKey"], "rtxe:literal-user-secret");
    assert_eq!(conn.data["token"]["accessToken"], "nested-secret");

    let exported = db.export_database(&keys).await.unwrap();
    let export_str = serde_json::to_string(&exported).unwrap();
    assert!(!export_str.contains("rtxe:literal-user-secret"));
    assert!(!export_str.contains("nested-secret"));
    db.import_database(&keys, &exported).await.unwrap();
    let after_import = db
        .get_provider_connection_decrypted(&keys, "c-prefix", false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after_import.data["apiKey"], "rtxe:literal-user-secret");

    // Spoofed/unauthenticated rtxe: ciphertext in legacy db.json must fail closed.
    let spoof_root = unique_dir("rtxe-spoof-legacy");
    create_private_dir(&spoof_root).unwrap();
    let spoof_legacy = json!({
        "apiKeys": [{"id": "bad", "key": "rtxe:v1:00000001:deadbeef", "name": "bad"}]
    });
    create_new_private_file(
        &spoof_root.join("db.json"),
        serde_json::to_vec(&spoof_legacy).unwrap().as_slice(),
    )
    .unwrap();
    let spoof_db = Database::open(&spoof_root).await.unwrap();
    spoof_db.migrate(&keys).await.unwrap();
    assert!(spoof_db.import_legacy_json_if_needed(&keys).await.is_err());

    db.close().await;
    spoof_db.close().await;
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&spoof_root);
}
