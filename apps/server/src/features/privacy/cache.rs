//! Per-message scan cache.
//!
//! Agents resend the whole conversation on every turn, so the same message text is scanned
//! again and again. This cache keeps the hits of one text, keyed by the SHA-256 of the text
//! and a version derived from the policy. A policy or custom-rule change gives a new version,
//! so old entries are never used again and age out.
//!
//! It stores hashes and positions only (`TextHit`: category, rule id, byte range). It never
//! stores the text or a matched value. The size is bounded by approximate bytes, and the
//! least recently used entries go first.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, OnceLock};

use ring::digest::{SHA256, digest};

use super::pii::TextHit;
use super::policy::PrivacyPolicy;

/// Total size bound for the shared cache.
pub(super) const MAX_CACHE_BYTES: usize = 16 * 1024 * 1024;
/// Fixed cost counted for each entry (key, order index, map overhead).
const ENTRY_OVERHEAD_BYTES: usize = 160;

type Hash = [u8; 32];

/// Identifies one scan result: the policy version and the hash of the text.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct CacheKey {
    version: Hash,
    text: Hash,
}

impl CacheKey {
    pub(super) fn new(version: Hash, text: &str) -> Self {
        Self {
            version,
            text: sha256(text.as_bytes()),
        }
    }
}

fn sha256(bytes: &[u8]) -> Hash {
    let mut out = [0u8; 32];
    out.copy_from_slice(digest(&SHA256, bytes).as_ref());
    out
}

/// Version of everything in the policy that can change a scan. It hashes the whole policy
/// value, so a new policy field joins the version without a code change here.
pub(super) fn policy_version(policy: &PrivacyPolicy) -> Hash {
    let mut categories: Vec<_> = policy.categories.iter().map(|(c, a)| (*c, *a)).collect();
    categories.sort_by_key(|(category, _)| *category);
    let mut plain = policy.clone();
    plain.categories.clear();
    sha256(format!("{plain:?}|{categories:?}").as_bytes())
}

struct Entry {
    hits: Vec<TextHit>,
    bytes: usize,
    tick: u64,
}

#[derive(Default)]
struct Lru {
    entries: HashMap<CacheKey, Entry>,
    /// Use order: smallest tick is the least recently used.
    order: BTreeMap<u64, CacheKey>,
    bytes: usize,
    tick: u64,
}

fn entry_bytes(hits: &[TextHit]) -> usize {
    let hits_bytes: usize = hits
        .iter()
        .map(|hit| std::mem::size_of::<TextHit>() + hit.rule_id.len())
        .sum();
    ENTRY_OVERHEAD_BYTES + hits_bytes
}

impl Lru {
    fn get(&mut self, key: &CacheKey) -> Option<Vec<TextHit>> {
        self.tick += 1;
        let tick = self.tick;
        let entry = self.entries.get_mut(key)?;
        self.order.remove(&entry.tick);
        entry.tick = tick;
        self.order.insert(tick, *key);
        Some(entry.hits.clone())
    }

    fn put(&mut self, key: CacheKey, hits: Vec<TextHit>, limit: usize) {
        let bytes = entry_bytes(&hits);
        if bytes > limit {
            return;
        }
        self.remove(&key);
        while self.bytes + bytes > limit {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some(gone) = self.entries.remove(&oldest) {
                self.bytes -= gone.bytes;
            }
        }
        self.tick += 1;
        self.order.insert(self.tick, key);
        self.bytes += bytes;
        self.entries.insert(
            key,
            Entry {
                hits,
                bytes,
                tick: self.tick,
            },
        );
    }

    fn remove(&mut self, key: &CacheKey) {
        if let Some(old) = self.entries.remove(key) {
            self.order.remove(&old.tick);
            self.bytes -= old.bytes;
        }
    }
}

/// A shared, size-bounded cache of scan hits. No lock is held outside these methods, so a
/// caller never awaits or scans while holding it.
pub(super) struct ScanCache {
    inner: Mutex<Lru>,
    limit: usize,
}

impl ScanCache {
    pub(super) fn with_limit(limit: usize) -> Self {
        Self {
            inner: Mutex::new(Lru::default()),
            limit,
        }
    }

    /// A poisoned lock means a thread panicked while it changed the cache, so the state is not
    /// trusted: drop everything and go on.
    fn lock(&self) -> MutexGuard<'_, Lru> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                *guard = Lru::default();
                self.inner.clear_poison();
                guard
            }
        }
    }

    pub(super) fn get(&self, key: &CacheKey) -> Option<Vec<TextHit>> {
        self.lock().get(key)
    }

    /// Whether `key` is stored. It does not change the use order.
    pub(super) fn contains(&self, key: &CacheKey) -> bool {
        self.lock().entries.contains_key(key)
    }

    pub(super) fn put(&self, key: CacheKey, hits: &[TextHit]) {
        self.lock().put(key, hits.to_vec(), self.limit);
    }

    #[cfg(test)]
    pub(super) fn forget(&self, key: &CacheKey) {
        self.lock().remove(key);
    }

    #[cfg(test)]
    pub(super) fn used_bytes(&self) -> usize {
        self.lock().bytes
    }

    #[cfg(test)]
    pub(super) fn debug_dump(&self) -> String {
        let lru = self.lock();
        let mut out = String::new();
        for (key, entry) in &lru.entries {
            out.push_str(&format!("{key:?} {:?}\n", entry.hits));
        }
        out
    }
}

/// The process-wide cache.
pub(super) fn global() -> &'static ScanCache {
    static CACHE: OnceLock<ScanCache> = OnceLock::new();
    CACHE.get_or_init(|| ScanCache::with_limit(MAX_CACHE_BYTES))
}
