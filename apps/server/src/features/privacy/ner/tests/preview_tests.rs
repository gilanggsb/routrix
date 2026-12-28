//! Test text preview with the stub engine: it runs the model like the gateway. A busy gate gives
//! an error reply, never "no findings". A failing or slow model falls back to regex (`nerPartial`).

use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{http::StatusCode, response::IntoResponse};
use ner_engine::{EngineError, EnginePaths, NerEngine};
use serde_json::Value;

use super::{
    detector_tests::{PERSON, detector},
    idle_tests::{install, ready_manifest},
    server::{manager, temp_dir},
    stub::StubEngine,
};
use crate::features::privacy::{
    Category, RuleSet,
    handlers::{PreviewError, run_preview, unsaved_rules},
    inference_gate::InferenceGate,
    known::KnownCredentials,
    ner::{
        NerManager,
        config::{NerConfig, NerThresholds},
    },
    policy::{Action, PrivacyPolicy},
};

fn policy() -> PrivacyPolicy {
    PrivacyPolicy {
        categories: HashMap::from([
            (Category::Person, Action::Redact),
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

fn model_rules(policy: &PrivacyPolicy, engine: Arc<StubEngine>) -> Arc<RuleSet> {
    let detector = detector(engine, NerThresholds::default());
    Arc::new(RuleSet::from_policy_with_ner(
        policy,
        Some(Box::new(detector)),
    ))
}

fn gate() -> InferenceGate {
    InferenceGate::new(1, Duration::from_secs(1))
}

async fn preview(
    rules: Arc<RuleSet>,
    text: &str,
    gate: &InferenceGate,
) -> Result<Value, PreviewError> {
    let policy = Arc::new(policy());
    run_preview(gate, text, policy, rules, KnownCredentials::default()).await
}

fn people(body: &Value) -> usize {
    body["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["category"] == "person")
        .count()
}

#[tokio::test]
async fn the_preview_finds_a_person_with_the_saved_rules_and_frees_its_permit() {
    let engine = StubEngine::new(vec![("Budi Santoso", PERSON, 0.9)]);
    let rules = model_rules(&policy(), engine.clone());
    let gate = gate();
    let text = "preview saved: please ask Budi Santoso about it";
    let body = preview(rules, text, &gate).await.unwrap();
    assert_eq!(people(&body), 1);
    assert_eq!(body["findings"][0]["action"], "redact");
    assert_eq!(engine.call_count(), 1);
    assert_eq!(gate.available(), 1, "the permit is back");
}

fn load_stub(_: &EnginePaths) -> Result<Arc<dyn NerEngine>, EngineError> {
    Ok(StubEngine::new(vec![("Budi Santoso", PERSON, 0.9)]) as Arc<dyn NerEngine>)
}

#[tokio::test]
async fn unsaved_rules_get_the_same_model_detector() {
    let dir = temp_dir("preview-unsaved");
    install(&dir);
    let ner: Arc<NerManager> = Arc::new(manager(&dir, 1, ready_manifest()).with_loader(load_stub));
    let policy = policy();
    let rules = Arc::new(unsaved_rules(&ner, &policy));
    assert!(rules.runs_inference());
    let text = "preview unsaved: please ask Budi Santoso about it";
    let body = preview(rules, text, &gate()).await.unwrap();
    assert_eq!(people(&body), 1);
    // NER off in the unsaved policy: no model, no permit needed.
    let mut off = policy.clone();
    off.ner.enabled = false;
    assert!(!unsaved_rules(&ner, &off).runs_inference());
}

#[tokio::test]
async fn a_busy_gate_gives_busy_not_empty_findings() {
    let engine = StubEngine::new(vec![("Budi Santoso", PERSON, 0.9)]);
    let rules = model_rules(&policy(), engine.clone());
    let gate = gate();
    let held = gate.try_acquire().expect("one permit");
    let text = "preview busy: please ask Budi Santoso about it";
    assert_eq!(
        preview(rules.clone(), text, &gate).await,
        Err(PreviewError::Busy)
    );
    assert_eq!(engine.call_count(), 0, "the model did not run");
    drop(held);
    assert!(preview(rules, text, &gate).await.is_ok());
    let reply = PreviewError::Busy.into_response();
    assert_eq!(reply.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn a_cached_text_is_answered_while_the_gate_is_full() {
    let engine = StubEngine::new(vec![("Budi Santoso", PERSON, 0.9)]);
    let rules = model_rules(&policy(), engine.clone());
    let gate = gate();
    let text = "preview cached: please ask Budi Santoso about it";
    let first = preview(rules.clone(), text, &gate).await.unwrap();
    assert_eq!(engine.call_count(), 1);
    let _held = gate.try_acquire().expect("one permit");
    let again = preview(rules.clone(), text, &gate).await.unwrap();
    assert_eq!(again, first, "same findings from the cache");
    assert_eq!(engine.call_count(), 1, "the model did not run again");
    let fresh = "preview cached: a new text about Budi Santoso";
    assert_eq!(preview(rules, fresh, &gate).await, Err(PreviewError::Busy));
}

#[tokio::test]
async fn a_rule_set_without_a_model_ignores_the_gate() {
    let held_gate = gate();
    let _held = held_gate.try_acquire().unwrap();
    let rules = Arc::new(RuleSet::from_policy(&PrivacyPolicy::default()));
    let body = preview(rules, "mail a@b.co now", &held_gate).await.unwrap();
    assert_eq!(body["counts"]["total"], 1);
}

#[tokio::test]
async fn a_failing_model_falls_back_to_regex_findings() {
    // A spent budget is the same `Err` path as a failing model (the budget is 10 s, too slow here).
    let rules = model_rules(&policy(), StubEngine::failing());
    let gate = gate();
    let text = "preview failure: ask Budi Santoso, mail a@b.co";
    let body = preview(rules, text, &gate).await.unwrap();
    assert_eq!(body["nerPartial"], true);
    assert_eq!(body["counts"]["total"], 1, "the email, not the name");
    assert_eq!(body["findings"][0]["category"], "email");
    assert_eq!(gate.available(), 1, "the permit is back after a failure");
}

#[tokio::test]
async fn a_model_result_is_not_partial() {
    let engine = StubEngine::new(vec![("Budi Santoso", PERSON, 0.9)]);
    let rules = model_rules(&policy(), engine);
    let body = preview(rules, "preview full: ask Budi Santoso", &gate())
        .await
        .unwrap();
    assert_eq!(body["nerPartial"], false);
}

#[test]
fn a_failed_preview_is_a_bad_gateway() {
    let reply = PreviewError::Failed.into_response();
    assert_eq!(reply.status(), StatusCode::BAD_GATEWAY);
}
