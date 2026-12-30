use super::cache::{CacheKey, ScanCache, policy_version};
use super::custom_rules::CustomRuleSpec;
use super::pii::TextHit;
use super::policy::{Action, PrivacyPolicy};
use super::rules::RuleSet;
use super::types::Category;

fn hit(id: &str, start: usize, end: usize) -> TextHit {
    TextHit {
        category: Category::Secret,
        rule_id: id.into(),
        range: start..end,
    }
}

#[test]
fn hit_returns_the_same_findings() {
    let cache = ScanCache::with_limit(1 << 20);
    let key = CacheKey::new(policy_version(&PrivacyPolicy::default()), "some message");
    assert!(cache.get(&key).is_none());
    let hits = vec![hit("rule-a", 1, 5), hit("rule-b", 7, 9)];
    cache.put(key, &hits);
    assert_eq!(cache.get(&key), Some(hits));
}

#[test]
fn policy_change_is_a_miss() {
    let base = PrivacyPolicy::default();
    let mut changed = base.clone();
    changed.categories.insert(Category::Email, Action::Redact);
    let mut with_rule = base.clone();
    with_rule.custom_rules.push(CustomRuleSpec {
        id: "r1".into(),
        keywords: vec!["abc".into()],
        regex: "abc[0-9]+".into(),
        category: Category::Secret,
        enabled: true,
    });
    assert_eq!(policy_version(&base), policy_version(&base.clone()));
    assert_ne!(policy_version(&base), policy_version(&changed));
    assert_ne!(policy_version(&base), policy_version(&with_rule));

    let cache = ScanCache::with_limit(1 << 20);
    let old = CacheKey::new(policy_version(&base), "text");
    cache.put(old, &[hit("x", 0, 1)]);
    assert!(
        cache
            .get(&CacheKey::new(policy_version(&changed), "text"))
            .is_none()
    );
}

#[test]
fn size_bound_evicts_the_oldest() {
    let version = policy_version(&PrivacyPolicy::default());
    let one = [hit("rule", 0, 1)];
    let cache = ScanCache::with_limit(700);
    let keys: Vec<_> = (0..4)
        .map(|i| CacheKey::new(version, &format!("message {i}")))
        .collect();
    cache.put(keys[0], &one);
    cache.put(keys[1], &one);
    assert!(
        cache.get(&keys[0]).is_some(),
        "touch key 0, so key 1 is oldest"
    );
    cache.put(keys[2], &one);
    cache.put(keys[3], &one);
    assert!(cache.used_bytes() <= 700);
    assert!(cache.get(&keys[1]).is_none(), "oldest entry was evicted");
    assert!(cache.get(&keys[3]).is_some());
}

#[test]
fn entry_larger_than_the_limit_is_not_stored() {
    let cache = ScanCache::with_limit(10);
    let key = CacheKey::new([0; 32], "x");
    cache.put(key, &[hit("rule", 0, 1)]);
    assert!(cache.get(&key).is_none());
    assert_eq!(cache.used_bytes(), 0);
}

#[test]
fn cache_never_holds_raw_text() {
    let secret = "sk-live-VERYSECRETVALUE1234567890abcdef";
    let text = format!("my key is {secret} ok");
    let rules = RuleSet::from_policy(&PrivacyPolicy::default());
    let first = rules.scan_text(&text);
    assert!(!first.is_empty(), "the key is detected");
    assert_eq!(rules.scan_text(&text), first, "second scan is a cache hit");
    let dump = super::cache::global().debug_dump();
    assert!(!dump.contains(secret));
    assert!(!dump.contains("my key is"));
}
