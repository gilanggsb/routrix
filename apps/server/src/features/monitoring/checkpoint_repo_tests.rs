use std::{fs, path::PathBuf};

use serde_json::{Value, json};

use super::*;
use crate::{
    features::monitoring::HealthProbe,
    shared::{
        db_core::sidecar_path, http::monitoring::MonitoringTracker, keys::InMemoryKeyProvider,
    },
};

const NOW: u64 = 1_800_000_000_000;
const TTL: u64 = 3_600_000;

struct Fixture {
    db: Database,
    root: PathBuf,
    provider: InMemoryKeyProvider,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let root = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-checkpoint-{}-{name}", std::process::id()));
        let db = Database::open(&root).await.unwrap();
        let provider = InMemoryKeyProvider::single(1, [9; 32]).unwrap();
        db.migrate(&provider).await.unwrap();
        Self { db, root, provider }
    }

    async fn close(self) {
        self.db.close().await;
        fs::remove_dir_all(self.root).unwrap();
    }
}

fn sample(at: u64) -> MonitoringCheckpointV1 {
    let tracker = MonitoringTracker::new();
    MonitoringCheckpointV1::capture(&tracker, &HealthProbe::default(), at, TTL)
}

async fn put_raw(db: &Database, scope: &str, key: &str, text: &str) {
    sqlx::query("INSERT OR REPLACE INTO kv(scope,key,value) VALUES (?,?,?)")
        .bind(scope)
        .bind(key)
        .bind(text)
        .execute(&db.pool)
        .await
        .unwrap();
}

async fn own_rows(db: &Database) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM kv WHERE scope = ? AND key = ?")
        .bind(CHECKPOINT_SCOPE)
        .bind(CHECKPOINT_KEY)
        .fetch_one(&db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn checkpoint_invalid_v1_is_deleted() {
    let fixture = Fixture::new("invalid").await;
    let db = &fixture.db;
    let valid = sample(NOW).encode().unwrap();
    let value: Value = serde_json::from_str(&valid).unwrap();
    let invalid = [
        String::from("{"),
        json!({"buckets": {"firstEpoch": NOW, "peaks": [], "models": [], "gaps": []}, "version": 1, "savedAtMs": NOW, "recent": [], "health": []}).to_string(),
        {
            let mut invalid = value.clone();
            invalid["buckets"]["gaps"] = json!([]);
            invalid.to_string()
        },
        {
            let mut invalid = value.clone();
            invalid["health"] = json!([
                {"timestampMs": NOW, "cpuPercent": 1.0},
                {"timestampMs": NOW - 1, "cpuPercent": 1.0}
            ]);
            invalid.to_string()
        },
    ];
    for (index, raw) in invalid.iter().enumerate() {
        put_raw(db, CHECKPOINT_SCOPE, CHECKPOINT_KEY, raw).await;
        assert_eq!(db.monitoring_checkpoint_bytes().await.unwrap(), raw.len());
        assert!(
            db.load_monitoring_checkpoint(NOW, TTL)
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            own_rows(db).await,
            0,
            "invalid case {index} must be removed"
        );
    }
    put_raw(db, CHECKPOINT_SCOPE, CHECKPOINT_KEY, &valid).await;
    assert!(
        db.load_monitoring_checkpoint(NOW + TTL, TTL)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(own_rows(db).await, 0, "expired checkpoint must be removed");
    fixture.close().await;
}

#[tokio::test]
async fn checkpoint_invalid_foreign_revision_and_key_are_preserved() {
    let fixture = Fixture::new("foreign").await;
    let db = &fixture.db;
    let foreign = r#"{"version":2,"newShape":[]}"#;
    put_raw(db, CHECKPOINT_SCOPE, CHECKPOINT_KEY, foreign).await;
    put_raw(db, CHECKPOINT_SCOPE, "checkpoint.v2", "foreign").await;
    assert!(
        db.load_monitoring_checkpoint(NOW, TTL)
            .await
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        db.upsert_monitoring_checkpoint(sample(NOW)).await,
        Err(DbError::UnsupportedVersion)
    ));
    assert!(
        !db.delete_monitoring_checkpoint().await.unwrap(),
        "clear must not delete a foreign revision under the v1 key"
    );
    assert_eq!(
        db.monitoring_checkpoint_bytes().await.unwrap(),
        foreign.len()
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM kv WHERE scope = 'monitoring'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
    fixture.close().await;
}

#[tokio::test]
async fn checkpoint_invalid_oversized_unknown_is_preserved() {
    let fixture = Fixture::new("oversized").await;
    let db = &fixture.db;
    let oversized = format!(
        r#"{{"data":"{}","version":2}}"#,
        "é".repeat(MAX_CHECKPOINT_BYTES / 2)
    );
    put_raw(db, CHECKPOINT_SCOPE, CHECKPOINT_KEY, &oversized).await;
    assert!(
        db.load_monitoring_checkpoint(NOW, TTL)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        db.monitoring_checkpoint_bytes().await.unwrap(),
        oversized.len(),
        "oversized row must not be deleted"
    );
    assert!(matches!(
        db.upsert_monitoring_checkpoint(sample(NOW)).await,
        Err(DbError::UnsupportedVersion)
    ));
    assert!(!db.delete_monitoring_checkpoint().await.unwrap());
    assert_eq!(
        db.monitoring_checkpoint_bytes().await.unwrap(),
        oversized.len()
    );
    fixture.close().await;
}

#[tokio::test]
async fn checkpoint_backup_excludes_entire_scope() {
    let fixture = Fixture::new("export").await;
    let db = &fixture.db;
    put_raw(db, CHECKPOINT_SCOPE, CHECKPOINT_KEY, "fixture").await;
    put_raw(db, CHECKPOINT_SCOPE, "checkpoint.v2", "fixture").await;
    put_raw(db, "pricing_catalog", "fixture", "fixture").await;
    put_raw(db, "ordinary", CHECKPOINT_KEY, "fixture").await;

    for portable in [false, true] {
        let bundle = if portable {
            db.export_database_portable(&fixture.provider)
                .await
                .unwrap()
        } else {
            db.export_database(&fixture.provider).await.unwrap()
        };
        let rows = bundle["kv"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "only ordinary KV may be backed up");
        assert!(rows[0]["scope"] == "ordinary");
    }
    fixture.close().await;
}

#[tokio::test]
async fn checkpoint_backup_import_rejects_scope_before_mutation() {
    let fixture = Fixture::new("import").await;
    let db = &fixture.db;
    let mut native = db.export_database(&fixture.provider).await.unwrap();
    put_raw(db, CHECKPOINT_SCOPE, CHECKPOINT_KEY, "fixture").await;
    put_raw(db, "ordinary", "fixture", "fixture").await;
    // Distinguish validation before SQL from a rollback after a DELETE begins.
    sqlx::query("CREATE TRIGGER forbid_import_delete BEFORE DELETE ON kv BEGIN SELECT RAISE(ABORT, 'unexpected mutation'); END")
        .execute(&db.pool).await.unwrap();
    for key in [CHECKPOINT_KEY, "checkpoint.v2"] {
        let rows = json!([{"scope": CHECKPOINT_SCOPE, "key": key, "value": "fixture"}]);
        native["kv"] = rows.clone();
        let legacy = json!({"settings": {}, "kv": rows});
        assert!(
            matches!(
                db.import_database(&fixture.provider, &native).await,
                Err(DbError::InvalidInput)
            ),
            "native import must fail validation before DELETE"
        );
        assert!(
            matches!(
                db.import_database_portable(&fixture.provider, &native)
                    .await,
                Err(DbError::InvalidInput)
            ),
            "portable import must fail validation before DELETE"
        );
        assert!(
            matches!(
                db.import_database(&fixture.provider, &legacy).await,
                Err(DbError::InvalidInput)
            ),
            "legacy import must fail validation before DELETE"
        );
    }
    assert_eq!(own_rows(db).await, 1);
    fixture.close().await;
}

#[tokio::test]
async fn checkpoint_backup_import_leaves_internal_scope_for_coordinator() {
    let fixture = Fixture::new("import-isolation").await;
    let db = &fixture.db;
    let bundle = db.export_database(&fixture.provider).await.unwrap();
    db.upsert_monitoring_checkpoint(sample(NOW)).await.unwrap();
    put_raw(db, CHECKPOINT_SCOPE, "checkpoint.v2", "fixture").await;
    put_raw(db, "ordinary", CHECKPOINT_KEY, "fixture").await;
    db.import_database(&fixture.provider, &bundle)
        .await
        .unwrap();
    assert_eq!(own_rows(db).await, 1);
    let rows = sqlx::query_scalar::<_, String>("SELECT scope FROM kv ORDER BY scope, key")
        .fetch_all(&db.pool)
        .await
        .unwrap();
    assert_eq!(rows, vec![CHECKPOINT_SCOPE; 2]);
    fixture.close().await;
}

#[tokio::test]
async fn checkpoint_upsert_stays_bounded_and_clear_is_isolated() {
    let fixture = Fixture::new("overwrites").await;
    let db = &fixture.db;
    put_raw(db, "ordinary", CHECKPOINT_KEY, "fixture").await;
    put_raw(db, CHECKPOINT_SCOPE, "checkpoint.v2", "fixture").await;
    for sql in [
        "INSERT INTO usageHistory (timestamp) VALUES ('fixture')",
        "INSERT INTO usageDaily VALUES ('fixture', '{}')",
        "INSERT INTO apiKeyUsage VALUES ('fixture', 'fixture', 1)",
        "INSERT INTO requestDetails (id, timestamp, status, data) VALUES ('fixture', 'fixture', 200, '{}')",
    ] {
        sqlx::query(sql).execute(&db.pool).await.unwrap();
    }
    let file_sizes = || {
        [
            db.db_path().to_path_buf(),
            sidecar_path(db.db_path(), "-wal"),
        ]
        .map(|path| fs::metadata(path).map_or(0, |meta| meta.len()))
    };
    db.upsert_monitoring_checkpoint(sample(NOW - 1))
        .await
        .unwrap();
    assert_eq!(own_rows(db).await, 1);
    let logical_before = db.monitoring_checkpoint_bytes().await.unwrap();
    assert_eq!(logical_before, sample(NOW - 1).encode().unwrap().len());
    assert!(logical_before <= MAX_CHECKPOINT_BYTES);
    let before = file_sizes();
    for offset in 0..1000 {
        db.upsert_monitoring_checkpoint(sample(NOW + offset))
            .await
            .unwrap();
    }
    assert_eq!(own_rows(db).await, 1);
    let logical = db.monitoring_checkpoint_bytes().await.unwrap();
    assert_eq!(logical, sample(NOW + 999).encode().unwrap().len());
    assert!(logical <= MAX_CHECKPOINT_BYTES);
    let after = file_sizes();
    assert!(db.delete_monitoring_checkpoint().await.unwrap());
    assert!(!db.delete_monitoring_checkpoint().await.unwrap());
    assert_eq!(db.monitoring_checkpoint_bytes().await.unwrap(), 0);
    let cleared = file_sizes();
    eprintln!(
        "checkpoint measurement: overwrites=1000 rows=1 logical before={logical_before} after={logical}; DB/WAL before={before:?} after={after:?} cleared={cleared:?}"
    );

    let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM kv WHERE value = 'fixture'), (SELECT count(*) FROM usageHistory WHERE timestamp = 'fixture'), (SELECT count(*) FROM usageDaily WHERE dateKey = 'fixture'), (SELECT count(*) FROM apiKeyUsage WHERE tokens = 1), (SELECT count(*) FROM requestDetails WHERE id = 'fixture')",
    ).fetch_one(&db.pool).await.unwrap();
    assert_eq!(counts, (2, 1, 1, 1, 1));
    fixture.close().await;
}

#[tokio::test]
async fn checkpoint_upsert_preserves_last_value_after_read_and_write_failure() {
    let fixture = Fixture::new("rollback").await;
    let db = &fixture.db;
    let last = sample(NOW).encode().unwrap();
    put_raw(db, CHECKPOINT_SCOPE, CHECKPOINT_KEY, &last).await;
    sqlx::query("ALTER TABLE kv RENAME TO kv_unavailable")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(matches!(
        db.load_monitoring_checkpoint(NOW, TTL).await,
        Err(DbError::Sqlx)
    ));
    assert!(matches!(
        db.upsert_monitoring_checkpoint(sample(NOW + 1)).await,
        Err(DbError::Sqlx)
    ));
    sqlx::query("ALTER TABLE kv_unavailable RENAME TO kv")
        .execute(&db.pool)
        .await
        .unwrap();
    let recovered = db
        .load_monitoring_checkpoint(NOW, TTL)
        .await
        .unwrap()
        .unwrap();
    assert!(
        recovered.encode().unwrap() == last,
        "transient read failure must not change the row"
    );
    let foreign = r#"{"version":2,"newShape":[]}"#;
    put_raw(db, CHECKPOINT_SCOPE, CHECKPOINT_KEY, foreign).await;
    assert!(
        matches!(
            db.upsert_monitoring_checkpoint(sample(NOW + 1)).await,
            Err(DbError::UnsupportedVersion)
        ),
        "recovered write must check the current revision before UPSERT"
    );
    assert_eq!(
        db.monitoring_checkpoint_bytes().await.unwrap(),
        foreign.len()
    );
    put_raw(db, CHECKPOINT_SCOPE, CHECKPOINT_KEY, &last).await;
    // FAIL does not undo the UPDATE performed before this AFTER trigger fires.
    // The repository transaction must roll it back.
    sqlx::query("CREATE TRIGGER fail_checkpoint_update AFTER UPDATE ON kv BEGIN SELECT RAISE(FAIL, 'fixture rollback'); END")
        .execute(&db.pool).await.unwrap();
    assert!(matches!(
        db.upsert_monitoring_checkpoint(sample(NOW + 2)).await,
        Err(DbError::Sqlx)
    ));
    let stored = db
        .load_monitoring_checkpoint(NOW + 2, TTL)
        .await
        .unwrap()
        .unwrap()
        .encode()
        .unwrap();
    assert!(
        stored == last,
        "failed transaction must preserve the prior checkpoint"
    );
    fixture.close().await;
}
