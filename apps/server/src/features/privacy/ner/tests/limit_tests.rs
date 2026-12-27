//! Concurrency gate and request deadline, with a counting stub engine.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

use ner_engine::{EngineError, EnginePaths, LabelSet, NerEngine, Span};

use super::detector_tests::PERSON;
use crate::features::privacy::{
    Category, GuardReason, RuleSet,
    detector::ScanOpts,
    inference_gate::InferenceGate,
    known::KnownCredentials,
    ner::{
        config::{NerConfig, NerThresholds},
        detector::{EngineSource, NerDetector, SourceError},
    },
    pipeline::evaluate_with_gate,
    policy::{Action, Mode, PrivacyPolicy},
    scan::try_scan_all,
};
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

/// Finds "Budi Santoso" as a person. Counts calls and the most calls running at once.
#[derive(Default)]
struct Counting {
    delay: Duration,
    calls: AtomicUsize,
    active: AtomicUsize,
    peak: AtomicUsize,
}

impl NerEngine for Counting {
    fn load(_paths: &EnginePaths) -> Result<Self, EngineError> {
        Err(EngineError::Load("stub".into()))
    }
    fn infer(&self, texts: &[&str], _labels: &LabelSet) -> Result<Vec<Vec<Span>>, EngineError> {
        self.calls.fetch_add(1, SeqCst);
        let now = self.active.fetch_add(1, SeqCst) + 1;
        self.peak.fetch_max(now, SeqCst);
        std::thread::sleep(self.delay);
        self.active.fetch_sub(1, SeqCst);
        Ok(texts
            .iter()
            .map(|text| {
                text.match_indices("Budi Santoso")
                    .map(|(start, found)| Span {
                        label: PERSON.to_owned(),
                        score: 0.9,
                        start,
                        end: start + found.len(),
                    })
                    .collect()
            })
            .collect())
    }
}

/// Hands out the engine after `load_delay`, and counts the loads.
struct Source {
    engine: Arc<Counting>,
    load_delay: Duration,
    loads: AtomicUsize,
}

impl EngineSource for Source {
    fn engine(&self) -> Result<Arc<dyn NerEngine>, SourceError> {
        self.loads.fetch_add(1, SeqCst);
        std::thread::sleep(self.load_delay);
        Ok(self.engine.clone())
    }
}

fn engine(delay_ms: u64) -> Arc<Counting> {
    Arc::new(Counting {
        delay: Duration::from_millis(delay_ms),
        ..Counting::default()
    })
}

fn source(engine: &Arc<Counting>, load_ms: u64) -> Arc<Source> {
    Arc::new(Source {
        engine: engine.clone(),
        load_delay: Duration::from_millis(load_ms),
        loads: AtomicUsize::new(0),
    })
}

fn policy(mode: Mode, person: Action) -> PrivacyPolicy {
    PrivacyPolicy {
        mode,
        categories: HashMap::from([
            (Category::Person, person),
            (Category::Address, person),
            (Category::Email, Action::Redact),
        ]),
        ner: NerConfig {
            enabled: true,
            thresholds: NerThresholds::default(),
            ..NerConfig::default()
        },
        ..PrivacyPolicy::default()
    }
}

fn rules(policy: &PrivacyPolicy, source: &Arc<Source>, budget: Duration, tag: &str) -> RuleSet {
    let detector = NerDetector::new(
        source.clone(),
        NerThresholds::default(),
        budget,
        tag.to_owned(),
    );
    RuleSet::from_policy_with_ner(policy, Some(Box::new(detector)))
}

fn request(texts: &[String]) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: texts
            .iter()
            .map(|text| NormalizedMessage {
                role: "user".into(),
                content: ContentPart::from_text(text.clone()),
                reasoning_content: None,
                tool_calls: Vec::new(),
                tool_call_id: None,
            })
            .collect(),
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

fn texts(tag: &str, count: usize) -> Vec<String> {
    (0..count)
        .map(|i| format!("{tag} {i}: please ask Budi Santoso about it"))
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn never_more_than_the_limit_run_the_model_at_once() {
    let engine = engine(30);
    let source = source(&engine, 0);
    let policy = policy(Mode::LogOnly, Action::LogOnly);
    let rules = Arc::new(rules(&policy, &source, Duration::from_secs(10), "gate"));
    let gate = Arc::new(InferenceGate::new(2, Duration::from_secs(30)));
    let tasks: Vec<_> = texts("gate", 8)
        .into_iter()
        .map(|text| {
            let (gate, rules, policy) = (gate.clone(), rules.clone(), policy.clone());
            tokio::spawn(async move {
                let mut req = request(&[text]);
                let known = KnownCredentials::default();
                let out = evaluate_with_gate(&gate, &policy, rules, known, &mut req).await;
                out.expect("on").report.guard_error
            })
        })
        .collect();
    for task in tasks {
        assert!(task.await.unwrap().is_none());
    }
    // The shadow pass reruns the model inside the same permit, so it cannot deadlock.
    assert!(engine.calls.load(SeqCst) >= 8);
    assert_eq!(engine.peak.load(SeqCst), 2);
    assert_eq!(gate.available(), 2);
}

#[test]
fn one_deadline_covers_every_field() {
    let engine = engine(100);
    let source = source(&engine, 0);
    let policy = policy(Mode::LogOnly, Action::LogOnly);
    let rules = rules(&policy, &source, Duration::from_secs(10), "shared");
    let req = request(&texts("shared", 4));
    // Compile the regex detectors first, so the first field does not eat the deadline.
    rules.scan_text("warm up");
    let opts = ScanOpts {
        deadline: Some(Instant::now() + Duration::from_millis(150)),
        regex_only: false,
        cache_only: false,
    };
    let known = KnownCredentials::default();
    let failure = try_scan_all(&req, &rules, &known, opts).unwrap_err();
    assert_eq!(failure.reason, "timeout");
    // 100 ms per field: the third field starts past 150 ms. A budget per field would pass.
    assert_eq!(engine.calls.load(SeqCst), 2);
}

#[test]
fn model_load_time_is_not_counted() {
    let engine = engine(0);
    let source = source(&engine, 300);
    let policy = policy(Mode::LogOnly, Action::LogOnly);
    let rules = rules(&policy, &source, Duration::from_millis(100), "load");
    let deadline = rules.begin_inference().unwrap();
    assert_eq!(source.loads.load(SeqCst), 1);
    let opts = ScanOpts {
        deadline,
        regex_only: false,
        cache_only: false,
    };
    let hits = rules
        .try_scan_text_with("load: please ask Budi Santoso about it", opts)
        .unwrap();
    assert_eq!(hits.len(), 1);
    // Without a request deadline the detector's own budget starts after the load too.
    let own = rules
        .try_scan_text("load own: please ask Budi Santoso about it")
        .unwrap();
    assert_eq!(own.len(), 1);
}

#[tokio::test]
async fn a_permit_wait_over_the_cap_is_a_strict_ner_failure() {
    let engine = engine(0);
    let source = source(&engine, 0);
    // Person redacts, so the missing permit is a strict NER failure.
    let policy = policy(Mode::Redact, Action::Redact);
    let rules = Arc::new(rules(&policy, &source, Duration::from_secs(10), "cap"));
    let gate = InferenceGate::new(1, Duration::from_millis(50));
    let held = gate.acquire().await.unwrap();
    let mut req = request(&texts("cap", 1));
    let known = KnownCredentials::default();
    let out = evaluate_with_gate(&gate, &policy, rules, known, &mut req).await;
    let error = out.unwrap().report.guard_error.expect("guard failure");
    assert_eq!(error.reason, GuardReason::DetectorFailed);
    assert_eq!(engine.calls.load(SeqCst), 0);
    assert_eq!(req.messages.len(), 1);
    drop(held);
    assert_eq!(gate.available(), 1);
}

#[tokio::test]
async fn rescan_runs_the_model_only_when_a_model_rule_redacts() {
    let mut calls = Vec::new();
    for (tag, person) in [("keep", Action::LogOnly), ("redact", Action::Redact)] {
        let engine = engine(0);
        let source = source(&engine, 0);
        let policy = policy(Mode::Redact, person);
        let rules = Arc::new(rules(&policy, &source, Duration::from_secs(10), tag));
        let gate = InferenceGate::new(2, Duration::from_secs(30));
        let text = format!("{tag}: mail jane.roe@acme-mail.io and ask Budi Santoso now");
        let mut req = request(&[text]);
        let known = KnownCredentials::default();
        let out = evaluate_with_gate(&gate, &policy, rules, known, &mut req).await;
        let report = out.unwrap().report;
        assert!(
            report.guard_error.is_none(),
            "{tag}: {:?}",
            report.guard_error
        );
        assert!(report.redacted > 0);
        calls.push(engine.calls.load(SeqCst));
    }
    // Scan only, versus scan plus the rescan of the redacted text and of the added system hint.
    assert_eq!(calls, [1, 3]);
}

/// Model runs and shadow result of one request, with a fake name in it or not.
async fn runs(mode: Mode, person: Action, text: &str) -> (usize, Option<bool>, String) {
    let engine = engine(0);
    let source = source(&engine, 0);
    let policy = policy(mode, person);
    let rules = Arc::new(rules(&policy, &source, Duration::from_secs(10), "shadow"));
    let gate = InferenceGate::new(2, Duration::from_secs(30));
    let mut req = request(&[text.to_owned()]);
    let known = KnownCredentials::default();
    let out = evaluate_with_gate(&gate, &policy, rules, known, &mut req).await;
    let report = out.unwrap().report;
    assert!(report.guard_error.is_none(), "{:?}", report.guard_error);
    let shadow = report.shadow.as_ref().map(|s| s.ok);
    (
        engine.calls.load(SeqCst),
        shadow,
        format!("{:?}", req.messages[0].content),
    )
}

#[tokio::test]
async fn log_only_shadow_check_does_not_run_the_model_again() {
    let name = "shadow: ask Budi Santoso about it";
    let (calls, shadow, _) = runs(Mode::LogOnly, Action::LogOnly, name).await;
    assert_eq!((calls, shadow), (1, Some(true)));
    let (calls, shadow, _) = runs(Mode::LogOnly, Action::LogOnly, "shadow: nothing here").await;
    assert_eq!((calls, shadow), (1, None));
}

#[tokio::test]
async fn redact_keeps_the_model_rescan() {
    let (calls, shadow, out) = runs(
        Mode::Redact,
        Action::Redact,
        "shadow: ask Budi Santoso about it",
    )
    .await;
    assert!(calls >= 2, "calls {calls}");
    assert_eq!(shadow, None);
    assert!(!out.contains("Budi Santoso"));
}

#[tokio::test]
async fn a_panic_in_the_blocking_task_releases_the_permit() {
    let engine = engine(0);
    let source = source(&engine, 0);
    let policy = policy(Mode::LogOnly, Action::LogOnly);
    let rules = Arc::new(rules(&policy, &source, Duration::from_secs(10), "panic"));
    let gate = InferenceGate::new(1, Duration::from_millis(500));
    let mut req = request(&["__force_privacy_blocking_panic__ ask Budi Santoso".to_owned()]);
    let known = KnownCredentials::default();
    let out = evaluate_with_gate(&gate, &policy, rules.clone(), known, &mut req).await;
    let error = out.unwrap().report.guard_error.expect("guard failure");
    assert_eq!(error.reason, GuardReason::ScanPanic);
    assert_eq!(gate.available(), 1);
    let mut next = request(&texts("panic", 1));
    let known = KnownCredentials::default();
    let out = evaluate_with_gate(&gate, &policy, rules, known, &mut next).await;
    assert!(out.unwrap().report.guard_error.is_none());
}
