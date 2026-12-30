//! The NER detector inside a `RuleSet`: merge with address cues, no-op states, cache version.

use super::{
    detector_tests::{PERSON, detector, detector_with, pieces},
    stub::StubEngine,
};
use crate::features::privacy::{
    Category, RuleSet,
    ner::{
        config::{NerConfig, NerThresholds},
        detector::{DEFAULT_BUDGET, NerDetector},
    },
    policy::PrivacyPolicy,
};

fn on_policy() -> PrivacyPolicy {
    PrivacyPolicy {
        ner: NerConfig {
            enabled: true,
            thresholds: NerThresholds::default(),
            ..NerConfig::default()
        },
        ..PrivacyPolicy::default()
    }
}

fn rules(policy: &PrivacyPolicy, d: NerDetector) -> RuleSet {
    RuleSet::from_policy_with_ner(policy, Some(Box::new(d)))
}

#[test]
fn rule_set_merges_model_hits_and_address_cues_and_is_fallible() {
    let text = "Tolong kirim ke Budi Santoso, Jl. Melati No. 5, RT 03/RW 07 segera.";
    let engine = StubEngine::new(vec![("Budi Santoso", PERSON, 0.9)]);
    let set = rules(&on_policy(), detector(engine, NerThresholds::default()));
    assert!(set.runs_inference());
    let hits = set.try_scan_text(text).unwrap();
    assert_eq!(
        pieces(text, &hits),
        [
            ("person", "Budi Santoso"),
            ("address", "Jl. Melati No. 5, RT 03/RW 07")
        ]
    );
    // The infallible path has the cues, not the model.
    let cheap = set.scan_text(text);
    assert_eq!(
        pieces(text, &cheap),
        [("address", "Jl. Melati No. 5, RT 03/RW 07")]
    );
}

#[test]
fn disabled_or_not_ready_is_a_no_op() {
    let text = "Tolong kirim ke Budi Santoso, Jl. Melati No. 5, RT 03/RW 07 segera.";
    let off = RuleSet::from_policy_with_ner(&PrivacyPolicy::default(), None);
    assert!(!off.runs_inference());
    // Off: no model, and the address cues still work.
    assert_eq!(
        pieces(text, &off.try_scan_text(text).unwrap()),
        [("address", "Jl. Melati No. 5, RT 03/RW 07")]
    );
    // On, but no model: the same.
    let no_model = RuleSet::from_policy_with_ner(&on_policy(), None);
    assert!(!no_model.runs_inference());
    let hits = no_model.try_scan_text(text).unwrap();
    assert_eq!(
        pieces(text, &hits),
        [("address", "Jl. Melati No. 5, RT 03/RW 07")]
    );
    // A detector passed to a policy with NER off is dropped.
    let engine = StubEngine::new(vec![("Budi Santoso", PERSON, 0.9)]);
    let ignored = rules(
        &PrivacyPolicy::default(),
        detector(engine.clone(), NerThresholds::default()),
    );
    assert!(
        ignored
            .try_scan_text(text)
            .unwrap()
            .iter()
            .all(|h| h.category != Category::Person)
    );
    assert_eq!(engine.call_count(), 0);
}

#[test]
fn another_model_version_never_reuses_cached_hits() {
    let text = "Catatan unik untuk cache: Budi Santoso dan Siti Aminah hadir.";
    let first = StubEngine::new(vec![("Budi Santoso", PERSON, 0.9)]);
    let second = StubEngine::new(vec![("Siti Aminah", PERSON, 0.9)]);
    let a = rules(
        &on_policy(),
        detector_with(Ok(first), NerThresholds::default(), DEFAULT_BUDGET, "1/20"),
    );
    let b = rules(
        &on_policy(),
        detector_with(Ok(second), NerThresholds::default(), DEFAULT_BUDGET, "2/20"),
    );
    assert_eq!(
        pieces(text, &a.try_scan_text(text).unwrap()),
        [("person", "Budi Santoso")]
    );
    assert_eq!(
        pieces(text, &b.try_scan_text(text).unwrap()),
        [("person", "Siti Aminah")]
    );
    // The same version hits the cache: a failing engine is not asked again.
    let again = rules(
        &on_policy(),
        detector_with(
            Ok(StubEngine::failing()),
            NerThresholds::default(),
            DEFAULT_BUDGET,
            "1/20",
        ),
    );
    assert_eq!(
        pieces(text, &again.try_scan_text(text).unwrap()),
        [("person", "Budi Santoso")]
    );
}

#[test]
fn a_failed_scan_is_an_error_and_is_not_cached() {
    let text = "Teks lain yang unik: Budi Santoso mengirim surat.";
    let bad = rules(
        &on_policy(),
        detector(StubEngine::failing(), NerThresholds::default()),
    );
    assert!(bad.try_scan_text(text).is_err());
    assert!(bad.try_scan_text(text).is_err());
    // The infallible path still works on the same rule set.
    assert!(bad.scan_text(text).is_empty());
}
