//! The NER detector with a stub engine: offsets, thresholds, merging, failures, rule set.

use std::{sync::Arc, time::Duration};

use super::stub::{StubEngine, StubSource};
use crate::features::privacy::{
    detector::Detector,
    ner::{
        config::NerThresholds,
        detector::{DEFAULT_BUDGET, NerDetector, SourceError},
    },
};

pub(super) const PERSON: &str = "person name";
pub(super) const ADDRESS: &str = "full address";

pub(super) fn detector(engine: Arc<StubEngine>, thresholds: NerThresholds) -> NerDetector {
    detector_with(Ok(engine), thresholds, DEFAULT_BUDGET, "v1")
}

pub(super) fn detector_with(
    source: Result<Arc<StubEngine>, SourceError>,
    thresholds: NerThresholds,
    budget: Duration,
    version: &str,
) -> NerDetector {
    NerDetector::new(
        Arc::new(StubSource(source)),
        thresholds,
        budget,
        version.to_owned(),
    )
}

pub(super) fn pieces<'a>(
    text: &'a str,
    hits: &[crate::features::privacy::pii::TextHit],
) -> Vec<(&'static str, &'a str)> {
    hits.iter()
        .map(|h| (h.category.as_str(), &text[h.range.clone()]))
        .collect()
}

#[test]
fn hits_map_back_to_the_original_text_with_multibyte_bytes() {
    let text =
        "Café 東京 ☕. Tolong kirim ke Budi Santoso di Jl. Melati No. 5 segera. Terima kasih.";
    let engine = StubEngine::new(vec![
        ("Budi Santoso", PERSON, 0.9),
        ("Jl. Melati No. 5", ADDRESS, 0.4),
    ]);
    let hits = detector(engine, NerThresholds::default())
        .try_scan(text)
        .unwrap();
    assert_eq!(
        pieces(text, &hits),
        [("person", "Budi Santoso"), ("address", "Jl. Melati No. 5")]
    );
}

#[test]
fn each_label_has_its_own_threshold() {
    let text = "Budi Santoso tinggal di Jl. Melati 5";
    let phrases = vec![
        ("Budi Santoso", PERSON, 0.45),
        ("Jl. Melati 5", ADDRESS, 0.35),
    ];
    let defaults = detector(StubEngine::new(phrases.clone()), NerThresholds::default());
    // person 0.5 drops 0.45; address 0.3 keeps 0.35.
    assert_eq!(
        pieces(text, &defaults.try_scan(text).unwrap()),
        [("address", "Jl. Melati 5")]
    );
    let low = NerThresholds {
        person_milli: 400,
        address_milli: 400,
    };
    let custom = detector(StubEngine::new(phrases), low);
    assert_eq!(
        pieces(text, &custom.try_scan(text).unwrap()),
        [("person", "Budi Santoso")]
    );
}

#[test]
fn unknown_labels_and_bad_spans_are_ignored() {
    let text = "Budi Santoso hadir";
    let engine = StubEngine::new(vec![("Budi", "organization", 0.99)]);
    assert!(
        detector(engine, NerThresholds::default())
            .try_scan(text)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_name_in_a_window_overlap_becomes_one_hit() {
    // One 90-word sentence: windows of 60 words overlap by 8. The name sits in the overlap.
    let mut words: Vec<String> = (0..90).map(|i| format!("kata{i}")).collect();
    words[54] = "Budi".into();
    words[55] = "Santoso".into();
    let text = words.join(" ");
    let engine = StubEngine::new(vec![("Budi Santoso", PERSON, 0.9)]);
    let hits = detector(engine.clone(), NerThresholds::default())
        .try_scan(&text)
        .unwrap();
    assert_eq!(
        engine.calls.lock().unwrap()[0].len(),
        2,
        "two windows in one batch"
    );
    assert_eq!(pieces(&text, &hits), [("person", "Budi Santoso")]);
}

#[test]
fn many_chunks_go_in_batches() {
    let text: String = (0..100)
        .map(|i| format!("Kalimat nomor {i} selesai di sini. "))
        .collect();
    let engine = StubEngine::new(vec![]);
    detector(engine.clone(), NerThresholds::default())
        .try_scan(&text)
        .unwrap();
    let calls = engine.calls.lock().unwrap();
    assert!(calls.len() >= 2 && calls.iter().all(|batch| batch.len() <= 8));
}

#[test]
fn short_text_does_not_touch_the_engine() {
    let engine = StubEngine::new(vec![]);
    let d = detector(engine.clone(), NerThresholds::default());
    for text in ["", "  ", "ok", "\n\n"] {
        assert!(d.try_scan(text).unwrap().is_empty());
    }
    assert_eq!(engine.call_count(), 0);
}

#[test]
fn infallible_scan_finds_nothing_and_never_runs_the_model() {
    let engine = StubEngine::new(vec![("Budi", PERSON, 0.9)]);
    let d = detector(engine.clone(), NerThresholds::default());
    assert!(d.is_fallible());
    assert!(d.scan("Halo Budi Santoso apa kabar").is_empty());
    assert_eq!(engine.call_count(), 0);
}

#[test]
fn engine_error_unavailable_and_load_failure_are_failures() {
    let text = "Halo Budi Santoso apa kabar";
    let t = NerThresholds::default();
    let failure = |source| {
        detector_with(source, t, DEFAULT_BUDGET, "v1")
            .try_scan(text)
            .unwrap_err()
    };
    assert_eq!(failure(Ok(StubEngine::failing())).reason, "engine_error");
    assert_eq!(
        failure(Err(SourceError::Unavailable)).reason,
        "model_unavailable"
    );
    assert_eq!(
        failure(Err(SourceError::LoadFailed)).reason,
        "model_load_failed"
    );
    assert_eq!(failure(Err(SourceError::LoadFailed)).detector, "ner");
}

#[test]
fn a_spent_budget_between_batches_is_a_timeout() {
    // 100 sentences make several batches; each call sleeps past the 20 ms budget.
    let text: String = (0..100)
        .map(|i| format!("Kalimat nomor {i} selesai di sini. "))
        .collect();
    let engine = StubEngine::slow(Duration::from_millis(60), vec![]);
    let d = detector_with(
        Ok(engine.clone()),
        NerThresholds::default(),
        Duration::from_millis(20),
        "v1",
    );
    assert_eq!(d.try_scan(&text).unwrap_err().reason, "timeout");
    assert_eq!(engine.call_count(), 1, "stops after the first batch");
}
