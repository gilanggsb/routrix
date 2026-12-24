//! Safe prefix of heuristic findings. Fake keys only.

use std::collections::HashMap;

use super::heuristic_prefix::safe_prefix;
use super::known::KnownCredentials;
use super::policy::{Action, Mode, PrivacyPolicy};
use super::rules::RuleSet;
use super::{Category, run_pipeline};
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

const TAIL: &str = "Zk3QpW9xLm2VbN7cTr5YhJ8d";

#[test]
fn prefix_keeps_only_the_leading_words() {
    assert_eq!(safe_prefix("tok_Zk3QpW9x").as_deref(), Some("tok_"));
    assert_eq!(safe_prefix("pk_live_Zk3QpW9x").as_deref(), Some("pk_live_"));
    assert_eq!(safe_prefix("sk-proj-Zk3Qp").as_deref(), Some("sk-proj-"));
    assert_eq!(safe_prefix("Zk3QpW9xLm2V"), None);
    assert_eq!(safe_prefix("verylongwordhere_abc"), None);
    assert_eq!(safe_prefix("_abc"), None);
}

fn policy() -> PrivacyPolicy {
    PrivacyPolicy {
        mode: Mode::LogOnly,
        categories: HashMap::from([(Category::Secret, Action::LogOnly)]),
        custom_rules: Vec::new(),
        controls: Default::default(),
        on_guard_failure: Default::default(),
        ner: Default::default(),
    }
}

#[test]
fn pipeline_report_holds_prefix_and_actions_but_not_the_value() {
    let content = format!("use xyz_live_{TAIL} for the call");
    let mut req = NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "user".into(),
            content: ContentPart::from_text(content),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
        }],
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    };
    let policy = policy();
    let outcome = run_pipeline(
        &policy,
        &RuleSet::from_policy(&policy),
        &KnownCredentials::default(),
        &mut req,
        std::time::Instant::now(),
    );
    let detail = outcome.report.to_detail_json();
    assert_eq!(outcome.report.heuristic_prefixes, vec!["xyz_live_"]);
    assert_eq!(detail["actions"]["secret:heuristic-key-shape"], "log_only");
    assert!(!detail.to_string().contains(TAIL));
}
