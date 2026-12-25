//! In-memory pricing table: user overrides plus the synced `models.dev` rates.
//!
//! The cost path (`calculate_usage_cost`, `backfill_zero_usage_costs`) reads
//! this table instead of querying `kv` and parsing JSON on every request. The
//! table loads lazily on first use and lives on `Database`, so every clone
//! shares one cache.
//!
//! Invalidation points (each calls `PricingCache::invalidate` after commit):
//! - `Database::save_pricing_catalog` (catalog sync write)
//! - `Database::patch_pricing` and `Database::delete_pricing` (override edits)
//! - `Database::import_database*` and the monitoring worker import (restore)
//! - `Database::import_legacy_json_inner` (legacy JSON import)
//!
//! Any new code that writes `kv` scope `pricing` or `pricing_catalog` must
//! call `db.pricing_cache.invalidate()` after its commit.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::shared::db_core::{Database, DbError, PricingRate};

/// Snapshot of both rate sources. Precedence is applied by the resolver:
/// override > provider static > free > synced > canonical > pattern.
#[derive(Debug, Default)]
pub(crate) struct PricingTable {
    pub(crate) overrides: BTreeMap<String, PricingRate>,
    pub(crate) synced: BTreeMap<String, PricingRate>,
}

/// Lazily filled slot for the `PricingTable`.
///
/// `generation` guards against a loader that read the database before an
/// invalidation: its result is dropped instead of stored.
#[derive(Debug, Default)]
pub(crate) struct PricingCache {
    slot: RwLock<Option<Arc<PricingTable>>>,
    generation: AtomicU64,
}

impl PricingCache {
    pub(crate) fn get(&self) -> Option<Arc<PricingTable>> {
        self.slot
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    fn store_if_current(&self, generation: u64, table: &Arc<PricingTable>) {
        let mut slot = self
            .slot
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.generation() == generation {
            *slot = Some(Arc::clone(table));
        }
    }

    /// Drops the table; the next cost lookup reloads it from `kv`.
    pub(crate) fn invalidate(&self) {
        let mut slot = self
            .slot
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.generation.fetch_add(1, Ordering::AcqRel);
        *slot = None;
    }
}

impl Database {
    /// Returns the cached table, loading it from `kv` on first use.
    pub(crate) async fn pricing_table(&self) -> Result<Arc<PricingTable>, DbError> {
        if let Some(table) = self.pricing_cache.get() {
            return Ok(table);
        }
        let generation = self.pricing_cache.generation();
        let table = Arc::new(PricingTable {
            overrides: self.load_pricing_overrides().await?,
            synced: self.load_synced_pricing_catalog().await?,
        });
        self.pricing_cache.store_if_current(generation, &table);
        Ok(table)
    }
}
