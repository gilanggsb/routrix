use std::{
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use crate::{
    features::privacy::{
        RuleSet, inference_gate::InferenceGate, known::KnownCredentials, ner::idle::TimeoutSource,
        policy::PrivacyPolicy,
    },
    shared::db_core::{Database, DbError},
};

use super::ProductionState;

/// The policy and the rule set built from it. They are cached and replaced together, so a
/// scan and its guard rescan never use rules from a different policy.
pub(crate) struct ActivePrivacy {
    pub(crate) policy: Arc<PrivacyPolicy>,
    pub(crate) rules: Arc<RuleSet>,
    /// Model key the rule set was built with (`None`: NER off or not ready). A different key
    /// means the rules are stale.
    pub(crate) ner_key: Option<String>,
}

#[derive(Default)]
pub(crate) struct PrivacyCache {
    active: RwLock<Option<Arc<ActivePrivacy>>>,
    pub(super) generation: AtomicU64,
    /// Parsed per-key overrides, see `privacy_key`.
    pub(super) keys: super::privacy_key::KeyOverrides,
    /// Matcher over the provider secrets of ALL active connections, plus its own generation.
    known: RwLock<Option<Arc<KnownCredentials>>>,
    known_generation: AtomicU64,
}

/// Idle timeout of the NER model from the stored policy, read fresh on each call so a
/// settings change applies at the next idle tick. It also applies the parallel scans limit
/// to the gate. `None` when the policy cannot be read: the
/// idle task then keeps the model. No database means the default policy.
pub(super) fn ner_idle_timeout_source(db: Option<Arc<Database>>) -> TimeoutSource {
    Arc::new(move || {
        let db = db.clone();
        Box::pin(async move {
            let policy = match db {
                None => PrivacyPolicy::default(),
                Some(db) => {
                    let settings = db.get_settings_projected().await.ok()?;
                    PrivacyPolicy::from_settings_lenient(&settings).ok()?.0
                }
            };
            InferenceGate::global().set_limit(policy.ner.concurrency as usize);
            Some(Duration::from_secs(
                u64::from(policy.ner.idle_unload_minutes) * 60,
            ))
        })
    })
}

impl ProductionState {
    /// Global privacy policy, cached. A missing setting gives the default.
    #[cfg(test)]
    pub(crate) async fn privacy_policy(&self) -> Arc<PrivacyPolicy> {
        self.privacy_active().await.unwrap().policy.clone()
    }

    /// The cached policy with its rule set. A policy that cannot be loaded is an error and is
    /// not cached: falling back to the default would silently turn off redact and block.
    pub(crate) async fn privacy_active(&self) -> Result<Arc<ActivePrivacy>, DbError> {
        let cache = &self.privacy_cache;
        if let Some(active) = cache.active.read().ok().and_then(|g| g.clone()) {
            if active.ner_key == self.ner_key(active.policy.ner.enabled) {
                return Ok(active);
            }
            // The model was installed, updated or removed: rebuild with the right detectors.
            self.invalidate_privacy_policy();
        }
        let generation = cache.generation.load(Ordering::SeqCst);
        let policy = self.load_privacy_policy().await?;
        InferenceGate::global().set_limit(policy.ner.concurrency as usize);
        let active = Arc::new(self.build_active(policy));
        if let Ok(mut guard) = cache.active.write()
            && cache.generation.load(Ordering::SeqCst) == generation
        {
            *guard = Some(active.clone());
        }
        Ok(active)
    }

    /// Model key a rule set of this policy depends on. `None` while NER is off or not ready.
    pub(super) fn ner_key(&self, enabled: bool) -> Option<String> {
        enabled.then(|| self.ner.ready_key()).flatten()
    }

    /// The policy with a rule set that has the model detector when NER is on and ready.
    pub(super) fn build_active(&self, policy: PrivacyPolicy) -> ActivePrivacy {
        let ner_key = self.ner_key(policy.ner.enabled);
        let detector = self.ner.detector(&policy.ner);
        ActivePrivacy {
            rules: Arc::new(RuleSet::from_policy_with_ner(&policy, detector)),
            policy: Arc::new(policy),
            ner_key,
        }
    }

    /// Drops the cached policy. Call after a settings patch or restore/import.
    pub(crate) fn invalidate_privacy_policy(&self) {
        let cache = &self.privacy_cache;
        cache.generation.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = cache.active.write() {
            *guard = None;
        }
        cache.keys.clear();
    }

    /// Known provider secrets of every active connection, whatever model is requested.
    /// Cached; the connections are decrypted only on a cache miss.
    pub(crate) async fn known_credentials(&self) -> Result<KnownCredentials, DbError> {
        let cache = &self.privacy_cache;
        if let Some(known) = cache.known.read().ok().and_then(|g| g.clone()) {
            return Ok((*known).clone());
        }
        let (Some(db), Some(keys)) = (self.db.as_ref(), self.keys.as_ref()) else {
            return Ok(KnownCredentials::default());
        };
        let generation = cache.known_generation.load(Ordering::SeqCst);
        let connections = db.load_active_connections_decrypted(keys.as_ref()).await?;
        let known = Arc::new(KnownCredentials::from_connections(&connections));
        drop(connections);
        if let Ok(mut guard) = cache.known.write()
            && cache.known_generation.load(Ordering::SeqCst) == generation
        {
            *guard = Some(known.clone());
        }
        Ok((*known).clone())
    }

    /// Drops the cached provider secrets. Call after any write to provider connections
    /// (create, update, activate, deactivate, delete) and after a restore/import.
    pub(crate) fn invalidate_known_credentials(&self) {
        let cache = &self.privacy_cache;
        cache.known_generation.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = cache.known.write() {
            *guard = None;
        }
    }

    async fn load_privacy_policy(&self) -> Result<PrivacyPolicy, DbError> {
        let Some(db) = self.db.as_ref() else {
            return Ok(PrivacyPolicy::default());
        };
        let loaded = match db.get_settings_projected().await {
            Ok(settings) => PrivacyPolicy::from_settings_lenient(&settings).map_err(|()| "invalid"),
            Err(_) => Err("unreadable"),
        };
        match loaded {
            Ok((policy, skipped)) => {
                // The message names the rule and a fixed reason, never keyword or regex text.
                for error in skipped {
                    crate::shared::console_log::console_log().warn(
                        "privacy",
                        format!(
                            "{}; rule skipped, the rest of the policy is enforced",
                            error.message()
                        ),
                    );
                }
                Ok(policy)
            }
            Err(reason) => {
                crate::shared::console_log::console_log().warn(
                    "privacy",
                    format!("privacy policy setting is {reason}; gateway requests are rejected"),
                );
                Err(DbError::Internal)
            }
        }
    }
}
