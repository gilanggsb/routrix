//! Effective privacy policy of one API key: the global policy with the key override applied.
//!
//! A parsed override is cached by key id. An entry is used only while the stored override
//! text and the global policy generation are the same, so an edit of the key or of the
//! global policy applies on the next request. An invalid override is an error and is never
//! cached.

use std::{
    collections::HashMap,
    sync::{Arc, RwLock, atomic::Ordering},
};

use crate::{
    features::privacy::key_override::apply_key_override,
    shared::db_core::{ApiKeyAccessRecord, DbError},
};

use super::{ProductionState, privacy::ActivePrivacy};

/// Keys cached at most; a bigger map is dropped, the entries are rebuilt on demand.
const MAX_CACHED_KEYS: usize = 1024;

struct KeyEntry {
    raw: String,
    generation: u64,
    active: Arc<ActivePrivacy>,
}

#[derive(Default)]
pub(crate) struct KeyOverrides {
    entries: RwLock<HashMap<String, KeyEntry>>,
}

impl KeyOverrides {
    fn get(
        &self,
        id: &str,
        raw: &str,
        generation: u64,
        ner_key: &Option<String>,
    ) -> Option<Arc<ActivePrivacy>> {
        let guard = self.entries.read().ok()?;
        let entry = guard.get(id)?;
        let fresh = entry.raw == raw && entry.generation == generation;
        (fresh && entry.active.ner_key == *ner_key).then(|| entry.active.clone())
    }

    fn put(&self, id: &str, raw: &str, generation: u64, active: Arc<ActivePrivacy>) {
        if let Ok(mut guard) = self.entries.write() {
            if guard.len() >= MAX_CACHED_KEYS {
                guard.clear();
            }
            guard.insert(
                id.to_owned(),
                KeyEntry {
                    raw: raw.to_owned(),
                    generation,
                    active,
                },
            );
        }
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut guard) = self.entries.write() {
            guard.clear();
        }
    }
}

impl ProductionState {
    /// The policy and rules for one request. A request without a key, or a key without an
    /// override, gets the global policy. A stored override that cannot be applied is an error
    /// (the request is rejected, like an invalid global policy) and is not cached.
    pub(crate) async fn privacy_active_for(
        &self,
        key: Option<&ApiKeyAccessRecord>,
    ) -> Result<Arc<ActivePrivacy>, DbError> {
        // Read the generation before the global load: a change in between makes the entry stale.
        let generation = self.privacy_cache.generation.load(Ordering::SeqCst);
        let global = self.privacy_active().await?;
        let Some((key, raw)) = key.and_then(|k| Some((k, k.privacy_policy.as_deref()?))) else {
            return Ok(global);
        };
        let overrides = &self.privacy_cache.keys;
        if let Some(active) = overrides.get(&key.id, raw, generation, &global.ner_key) {
            return Ok(active);
        }
        let policy = apply_key_override(&global.policy, raw).map_err(|error| {
            crate::shared::console_log::console_log().warn(
                "privacy",
                format!(
                    "privacy policy of an API key is invalid ({}); its requests are rejected",
                    error.message()
                ),
            );
            DbError::Internal
        })?;
        let active = Arc::new(self.build_active(policy));
        overrides.put(&key.id, raw, generation, active.clone());
        Ok(active)
    }
}
