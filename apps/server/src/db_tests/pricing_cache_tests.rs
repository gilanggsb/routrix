//! The in-memory pricing table must never serve stale rates: every writer
//! (sync save, override patch/delete, import) has to invalidate it.

use std::{collections::BTreeMap, fs};

use serde_json::{Map, json};

use crate::{
    db::{Database, PricingRate},
    features::usage::catalog_sync::PricingCatalogMeta,
    keys::InMemoryKeyProvider,
};

use super::unique_dir;

const PROVIDER: &str = "acme";
const MODEL: &str = "zeta-1";

async fn open(name: &str) -> (Database, std::path::PathBuf, InMemoryKeyProvider) {
    let root = unique_dir(name);
    let keys = InMemoryKeyProvider::single(1, [0x42u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    (db, root, keys)
}

fn synced(input: f64) -> BTreeMap<String, PricingRate> {
    let rate = PricingRate {
        input,
        output: 0.0,
        cached: None,
    };
    BTreeMap::from([(format!("{PROVIDER}/{MODEL}"), rate)])
}

async fn save_synced(db: &Database, input: f64) {
    let rates = synced(input);
    let meta = PricingCatalogMeta {
        etag: None,
        last_synced_at: None,
        model_count: rates.len(),
        last_error: None,
    };
    db.save_pricing_catalog(&rates, &meta).await.unwrap();
}

fn override_patch(input: f64) -> Map<String, serde_json::Value> {
    let mut patch = Map::new();
    patch.insert(MODEL.to_owned(), json!({ "input": input, "output": 0.0 }));
    patch
}

/// Cost of 1M prompt tokens, so the result equals the per-million input rate.
async fn cost(db: &Database) -> f64 {
    db.calculate_usage_cost(PROVIDER, MODEL, 1_000_000, 0, 0)
        .await
        .unwrap()
}

#[tokio::test]
async fn table_loads_lazily_and_is_reused() {
    let (db, root, _keys) = open("pricing-cache-lazy").await;
    assert!(db.pricing_cache.get().is_none());
    assert_eq!(cost(&db).await, 0.0);
    let first = db.pricing_cache.get().unwrap();
    assert_eq!(cost(&db).await, 0.0);
    assert!(std::sync::Arc::ptr_eq(
        &first,
        &db.pricing_cache.get().unwrap()
    ));
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn sync_save_invalidates_and_override_wins() {
    let (db, root, _keys) = open("pricing-cache-sync").await;
    assert_eq!(cost(&db).await, 0.0);

    save_synced(&db, 3.0).await;
    assert!(db.pricing_cache.get().is_none());
    assert!((cost(&db).await - 3.0).abs() < 1e-9);

    save_synced(&db, 5.0).await;
    assert!((cost(&db).await - 5.0).abs() < 1e-9);

    // Override beats synced.
    db.patch_pricing(&override_patch(1.0)).await.unwrap();
    assert!((cost(&db).await - 1.0).abs() < 1e-9);

    // A later sync does not displace the override.
    save_synced(&db, 7.0).await;
    assert!((cost(&db).await - 1.0).abs() < 1e-9);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn override_patch_and_delete_invalidate() {
    let (db, root, _keys) = open("pricing-cache-override").await;
    save_synced(&db, 3.0).await;
    assert!((cost(&db).await - 3.0).abs() < 1e-9);

    db.patch_pricing(&override_patch(2.0)).await.unwrap();
    assert!(db.pricing_cache.get().is_none());
    assert!((cost(&db).await - 2.0).abs() < 1e-9);

    db.patch_pricing(&override_patch(4.0)).await.unwrap();
    assert!((cost(&db).await - 4.0).abs() < 1e-9);

    db.delete_pricing(Some(MODEL)).await.unwrap();
    assert!(db.pricing_cache.get().is_none());
    assert!((cost(&db).await - 3.0).abs() < 1e-9);

    db.patch_pricing(&override_patch(6.0)).await.unwrap();
    assert!((cost(&db).await - 6.0).abs() < 1e-9);
    db.delete_pricing(None).await.unwrap();
    assert!((cost(&db).await - 3.0).abs() < 1e-9);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn import_invalidates() {
    let (db, root, keys) = open("pricing-cache-import").await;
    db.patch_pricing(&override_patch(2.0)).await.unwrap();
    let exported = db.export_database(&keys).await.unwrap();

    db.patch_pricing(&override_patch(9.0)).await.unwrap();
    assert!((cost(&db).await - 9.0).abs() < 1e-9);

    db.import_database(&keys, &exported).await.unwrap();
    assert!(db.pricing_cache.get().is_none());
    assert!((cost(&db).await - 2.0).abs() < 1e-9);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn backfill_uses_the_cached_table() {
    use crate::db::UsageRecordInput;

    let (db, root, _keys) = open("pricing-cache-backfill").await;
    db.record_usage_and_detail(&UsageRecordInput {
        timestamp: "2026-12-18T08:01:00Z".to_owned(),
        date_key: "2026-12-18".to_owned(),
        provider: Some(PROVIDER.to_owned()),
        model: Some(MODEL.to_owned()),
        connection_id: None,
        api_key_id: None,
        endpoint: Some("/v1/chat/completions".to_owned()),
        prompt_tokens: 1_000_000,
        completion_tokens: 0,
        cached_tokens: 0,
        cost: 0.0,
        meta: None,
        detail_id: "det-cache".to_owned(),
        status: 200,
        detail_data: json!({}),
    })
    .await
    .unwrap();
    assert_eq!(db.backfill_zero_usage_costs().await.unwrap(), 0);
    save_synced(&db, 3.0).await;
    assert_eq!(db.backfill_zero_usage_costs().await.unwrap(), 1);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
