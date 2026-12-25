//! A NER failure falls back to the regex detectors (O5): load failure and engine failure,
//! best effort versus strict, credentials, and the scan cache.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

use ner_engine::{EngineError, EnginePaths, LabelSet, NerEngine, Span};

use super::detector_tests::PERSON;
use crate::features::models::candidate_repo::DecryptedConnection;
use crate::features::privacy::{
    Category, GuardReason, RuleSet,
    inference_gate::InferenceGate,
    known::KnownCredentials,
    ner::{
        config::{NerConfig, NerThresholds},
        detector::{EngineSource, NerDetector, SourceError},
    },
    pipeline::evaluate_with_gate,
    policy::{Action, Mode, PrivacyPolicy},
};
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

const TEXT: &str = "mail jane.roe@acme-mail.io and ask Budi Santoso now";

/// Finds "Budi Santoso". `broken` makes the load or the run fail.
struct Flaky {
    load_fails: AtomicBool,
    infer_fails: AtomicBool,
    /// Runs shared by every engine this source hands out, and the run number that starts failing.
    runs: Arc<AtomicUsize>,
    fail_from: usize,
}

impl NerEngine for Flaky {
    fn load(_paths: &EnginePaths) -> Result<Self, EngineError> {
        Err(EngineError::Load("stub".into()))
    }
    fn infer(&self, texts: &[&str], _labels: &LabelSet) -> Result<Vec<Vec<Span>>, EngineError> {
        if self.infer_fails.load(SeqCst) || self.runs.fetch_add(1, SeqCst) >= self.fail_from {
            return Err(EngineError::Load("boom".into()));
        }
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

impl EngineSource for Flaky {
    fn engine(&self) -> Result<Arc<dyn NerEngine>, SourceError> {
        if self.load_fails.load(SeqCst) {
            return Err(SourceError::LoadFailed);
        }
        Ok(Arc::new(Self {
            load_fails: AtomicBool::new(false),
            infer_fails: AtomicBool::new(self.infer_fails.load(SeqCst)),
            runs: self.runs.clone(),
            fail_from: self.fail_from,
        }))
    }
}

fn flaky(load_fails: bool, infer_fails: bool) -> Arc<Flaky> {
    Arc::new(Flaky {
        load_fails: AtomicBool::new(load_fails),
        infer_fails: AtomicBool::new(infer_fails),
        runs: Arc::default(),
        fail_from: usize::MAX,
    })
}

fn policy(person: Action, credential: Action) -> PrivacyPolicy {
    PrivacyPolicy {
        mode: Mode::Redact,
        categories: HashMap::from([
            (Category::Person, person),
            (Category::Address, person),
            (Category::Email, Action::Redact),
            (Category::Credential, credential),
        ]),
        ner: NerConfig {
            enabled: true,
            thresholds: NerThresholds::default(),
            ..NerConfig::default()
        },
        ..PrivacyPolicy::default()
    }
}

fn rules(policy: &PrivacyPolicy, source: &Arc<Flaky>, tag: &str) -> Arc<RuleSet> {
    let detector = NerDetector::new(
        source.clone(),
        NerThresholds::default(),
        Duration::from_secs(10),
        tag.to_owned(),
    );
    Arc::new(RuleSet::from_policy_with_ner(
        policy,
        Some(Box::new(detector)),
    ))
}

fn request(text: &str) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "user".into(),
            content: ContentPart::from_text(text.to_owned()),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
        }],
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

async fn run(
    policy: &PrivacyPolicy,
    source: &Arc<Flaky>,
    tag: &str,
    text: &str,
) -> (
    crate::features::privacy::RedactionOutcome,
    NormalizedChatRequest,
) {
    let gate = InferenceGate::new(2, Duration::from_secs(30));
    let mut req = request(text);
    let known = KnownCredentials::default();
    let rules = rules(policy, source, tag);
    let out = evaluate_with_gate(&gate, policy, rules, known, &mut req).await;
    (out.expect("firewall on"), req)
}

fn text_of(req: &NormalizedChatRequest) -> String {
    format!("{:?}", req.messages[0].content)
}

#[tokio::test]
async fn best_effort_continues_on_a_load_or_engine_failure() {
    for (tag, load, infer) in [("be-load", true, false), ("be-infer", false, true)] {
        let policy = policy(Action::LogOnly, Action::Block);
        let (out, req) = run(&policy, &flaky(load, infer), tag, TEXT).await;
        assert!(out.report.guard_error.is_none(), "{tag}");
        assert!(out.report.ner_partial, "{tag}");
        assert!(out.report.redacted > 0, "{tag}");
        assert!(!text_of(&req).contains("jane.roe"), "{tag}");
        assert_eq!(out.report.to_detail_json()["nerPartial"], true);
    }
}

#[tokio::test]
async fn strict_fails_but_the_body_stays_regex_protected() {
    for (tag, load, infer) in [("st-load", true, false), ("st-infer", false, true)] {
        let policy = policy(Action::Redact, Action::Block);
        let (out, req) = run(&policy, &flaky(load, infer), tag, TEXT).await;
        let error = out.report.guard_error.as_ref().expect("guard error");
        assert_eq!(
            (error.stage, error.reason),
            ("scan", GuardReason::DetectorFailed)
        );
        assert!(out.report.is_strict_ner_failure(), "{tag}");
        assert!(!text_of(&req).contains("jane.roe"), "{tag}");
        assert!(
            !out.map.is_empty(),
            "{tag}: the reply can still be restored"
        );
    }
}

#[tokio::test]
async fn credentials_still_block_when_ner_fails() {
    let text = "key prov-secret-0123456789abcdef and Budi Santoso";
    let known = KnownCredentials::from_connections(&[DecryptedConnection {
        id: "c1".into(),
        provider: "openai".into(),
        data: serde_json::json!({"apiKey": "prov-secret-0123456789abcdef"}),
    }]);
    for (tag, person, load, infer) in [
        ("cr-load", Action::LogOnly, true, false),
        ("cr-infer", Action::Redact, false, true),
    ] {
        let policy = policy(person, Action::Block);
        let source = flaky(load, infer);
        let gate = InferenceGate::new(2, Duration::from_secs(30));
        let mut req = request(text);
        let rules = rules(&policy, &source, tag);
        let out = evaluate_with_gate(&gate, &policy, rules, known.clone(), &mut req).await;
        let report = out.unwrap().report;
        assert!(report.blocked, "{tag}");
        assert!(report.ner_partial, "{tag}");
    }
}

#[tokio::test]
async fn a_partial_result_is_never_cached() {
    let source = flaky(false, true);
    let policy = policy(Action::LogOnly, Action::Block);
    let text = "never cached: mail a.b@acme-mail.io and ask Budi Santoso now";
    let (out, _) = run(&policy, &source, "cache", text).await;
    assert!(out.report.ner_partial);
    // The model works again: the same rule set must run it, not reuse the fallback result.
    source.infer_fails.store(false, SeqCst);
    let again = rules(&policy, &source, "cache");
    let persons = again
        .try_scan_text(text)
        .unwrap()
        .into_iter()
        .filter(|hit| hit.category == Category::Person)
        .count();
    assert_eq!(persons, 1);
}

#[tokio::test]
async fn a_model_failure_in_the_guard_rescan_falls_back_to_the_regex_body() {
    let policy = policy(Action::Redact, Action::Block);
    // Run 0 (the scan) passes, run 1 (the guard rescan of the redacted text) fails.
    let source = Arc::new(Flaky {
        load_fails: AtomicBool::new(false),
        infer_fails: AtomicBool::new(false),
        runs: Arc::default(),
        fail_from: 1,
    });
    let (out, req) = run(&policy, &source, "rescan", TEXT).await;
    assert!(out.report.ner_partial);
    assert!(out.report.is_strict_ner_failure());
    assert!(!text_of(&req).contains("jane.roe"));
    assert!(!out.map.is_empty());
}
