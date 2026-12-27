//! A request whose texts are all cached never reaches the model: no load, no run, no gate
//! permit. Any miss sends the request down the normal path.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

use ner_engine::{EngineError, EnginePaths, LabelSet, NerEngine, Span};

use super::detector_tests::PERSON;
use crate::features::privacy::{
    Category, RedactionOutcome, RuleSet,
    inference_gate::InferenceGate,
    known::KnownCredentials,
    ner::{
        config::{NerConfig, NerThresholds},
        detector::{EngineSource, NerDetector, SourceError},
    },
    pipeline::evaluate_with_gate,
    policy::{Action, Mode, PrivacyPolicy},
    walk::walk_request,
};
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

/// Finds "Budi Santoso". Counts the loads (`engine` calls) and the texts the model scans.
#[derive(Default)]
struct Counting {
    loads: Arc<AtomicUsize>,
    texts: Arc<AtomicUsize>,
}

impl NerEngine for Counting {
    fn load(_paths: &EnginePaths) -> Result<Self, EngineError> {
        Err(EngineError::Load("stub".into()))
    }
    fn infer(&self, texts: &[&str], _labels: &LabelSet) -> Result<Vec<Vec<Span>>, EngineError> {
        self.texts.fetch_add(texts.len(), SeqCst);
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

impl EngineSource for Counting {
    fn engine(&self) -> Result<Arc<dyn NerEngine>, SourceError> {
        self.loads.fetch_add(1, SeqCst);
        Ok(Arc::new(Self {
            loads: self.loads.clone(),
            texts: self.texts.clone(),
        }))
    }
}

fn policy(person: Action) -> PrivacyPolicy {
    PrivacyPolicy {
        mode: Mode::Redact,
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

fn rules(policy: &PrivacyPolicy, source: &Arc<Counting>, tag: &str) -> Arc<RuleSet> {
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

fn request(texts: &[&str]) -> NormalizedChatRequest {
    let message = |text: &&str| NormalizedMessage {
        role: "user".into(),
        content: ContentPart::from_text((*text).to_owned()),
        reasoning_content: None,
        tool_calls: Vec::new(),
        tool_call_id: None,
    };
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: texts.iter().map(message).collect(),
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

fn texts_of(req: &NormalizedChatRequest) -> Vec<String> {
    let mut out = Vec::new();
    walk_request(req, &mut |_, text| out.push(text.to_owned()));
    out
}

async fn run(
    gate: &InferenceGate,
    policy: &PrivacyPolicy,
    rules: &Arc<RuleSet>,
    req: &mut NormalizedChatRequest,
) -> RedactionOutcome {
    let known = KnownCredentials::default();
    let out = evaluate_with_gate(gate, policy, rules.clone(), known, req).await;
    out.expect("firewall on")
}

fn gate() -> InferenceGate {
    InferenceGate::new(1, Duration::from_millis(200))
}

fn counts(source: &Counting) -> (usize, usize) {
    (source.loads.load(SeqCst), source.texts.load(SeqCst))
}

#[tokio::test]
async fn a_second_scan_makes_no_model_call_and_no_load() {
    for (person, tag) in [(Action::LogOnly, "c-log"), (Action::Redact, "c-red")] {
        let policy = policy(person);
        let source = Arc::new(Counting::default());
        let rules = rules(&policy, &source, tag);
        let first = [
            "cached one: ask Budi Santoso about it",
            "cached two: hello there",
        ];
        let (mut a, mut b) = (request(&first), request(&first));
        let gate = gate();
        let out_a = run(&gate, &policy, &rules, &mut a).await;
        let after_first = counts(&source);
        assert!(after_first.0 >= 1 && after_first.1 >= 2, "{tag}");
        // Hold the only permit: a cached request must not wait for it.
        let held = gate.acquire().await.unwrap();
        let out_b = run(&gate, &policy, &rules, &mut b).await;
        drop(held);
        assert_eq!(counts(&source), after_first, "{tag}: the model was used");
        assert_eq!(texts_of(&a), texts_of(&b), "{tag}");
        assert_eq!(out_a.report.redacted, out_b.report.redacted, "{tag}");
        assert!(out_b.report.guard_error.is_none(), "{tag}");
        assert!(!out_b.report.ner_partial, "{tag}");
        let found = |o: &RedactionOutcome| o.report.to_detail_json()["findings"].clone();
        assert_eq!(found(&out_a), found(&out_b), "{tag}");
    }
}

#[tokio::test]
async fn one_changed_message_runs_the_model_for_that_text_only() {
    let policy = policy(Action::LogOnly);
    let source = Arc::new(Counting::default());
    let rules = rules(&policy, &source, "c-change");
    let gate = gate();
    let old = ["change one: ask Budi Santoso", "change two: all fine"];
    run(&gate, &policy, &rules, &mut request(&old)).await;
    let (loads, texts) = counts(&source);
    let new = [
        "change one: ask Budi Santoso",
        "change two: edited text now",
    ];
    run(&gate, &policy, &rules, &mut request(&new)).await;
    let (new_loads, new_texts) = counts(&source);
    assert_eq!(new_texts, texts + 1, "only the changed text");
    assert!(new_loads > loads, "a miss loads the model");
}

#[tokio::test]
async fn a_policy_or_model_version_change_misses() {
    let base = policy(Action::LogOnly);
    let source = Arc::new(Counting::default());
    let texts = ["version: ask Budi Santoso"];
    run(
        &gate(),
        &base,
        &rules(&base, &source, "v1"),
        &mut request(&texts),
    )
    .await;
    let (_, seen) = counts(&source);
    let newer = rules(&base, &source, "v2");
    run(&gate(), &base, &newer, &mut request(&texts)).await;
    assert_eq!(counts(&source).1, seen + 1, "new model version");
    let changed = policy(Action::Redact);
    run(
        &gate(),
        &changed,
        &rules(&changed, &source, "v1"),
        &mut request(&texts),
    )
    .await;
    // The new policy also redacts, so the rescan of the redacted text runs the model too.
    assert!(counts(&source).1 > seen + 1, "new policy");
}

#[tokio::test]
async fn an_evicted_text_runs_the_model_again() {
    let policy = policy(Action::LogOnly);
    let source = Arc::new(Counting::default());
    let rules = rules(&policy, &source, "c-evict");
    let texts = ["evict one: ask Budi Santoso", "evict two: all fine"];
    run(&gate(), &policy, &rules, &mut request(&texts)).await;
    let (_, seen) = counts(&source);
    rules.forget_cached(texts[1]);
    run(&gate(), &policy, &rules, &mut request(&texts)).await;
    assert_eq!(counts(&source).1, seen + 1);
}

#[tokio::test]
async fn a_rescan_miss_takes_the_normal_path_and_still_redacts() {
    let policy = policy(Action::Redact);
    let source = Arc::new(Counting::default());
    let rules = rules(&policy, &source, "c-rescan");
    let mut first = request(&["rescan: ask Budi Santoso now"]);
    let out = run(&gate(), &policy, &rules, &mut first).await;
    assert!(out.report.redacted > 0);
    let redacted = texts_of(&first);
    assert!(!redacted[0].contains("Budi"));
    // The rescan result of the redacted text is gone: the model is needed after all.
    rules.forget_cached(&redacted[0]);
    let (loads, _) = counts(&source);
    let mut again = request(&["rescan: ask Budi Santoso now"]);
    let out = run(&gate(), &policy, &rules, &mut again).await;
    assert!(out.report.guard_error.is_none());
    assert_eq!(texts_of(&again), redacted);
    assert!(counts(&source).0 > loads, "the model was not loaded");
}
