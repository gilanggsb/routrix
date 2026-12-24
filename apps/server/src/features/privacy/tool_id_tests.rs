//! Tool call ids are structure, not user data. A redacted id on one side only breaks
//! the call/output pair upstream ("No tool call found for function call output").

use super::known::KnownCredentials;
use super::policy::PrivacyPolicy;
use super::rules::RuleSet;
use super::run_pipeline;
use super::types::FieldPath;
use super::walk::walk_request;
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage, NormalizedToolCall};

/// Same shape as a real Responses API call id: `call_` + 32 hex.
const CALL_ID: &str = "call_761b56c49340490ebcd8bf622788df88";

fn message(role: &str, content: &str) -> NormalizedMessage {
    NormalizedMessage {
        role: role.into(),
        content: ContentPart::from_text(content.into()),
        reasoning_content: None,
        tool_calls: Vec::new(),
        tool_call_id: None,
    }
}

fn tool_round_trip() -> NormalizedChatRequest {
    let mut call = message("assistant", "");
    call.tool_calls.push(NormalizedToolCall {
        id: CALL_ID.into(),
        name: "read_file".into(),
        arguments: r#"{"path":"src/main.rs"}"#.into(),
    });
    let mut output = message("tool", "fn main() {}");
    output.tool_call_id = Some(CALL_ID.into());
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![message("user", "read main"), call, output],
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

#[test]
fn the_call_id_looks_like_a_key_to_the_heuristic() {
    // Guards the premise of the tests below: without the walker skip, this id is redacted.
    assert!(!super::heuristic::scan_text(&format!("x {CALL_ID}")).is_empty());
}

#[test]
fn walker_never_visits_tool_call_ids() {
    let mut paths = Vec::new();
    walk_request(&tool_round_trip(), &mut |path: &FieldPath, text: &str| {
        paths.push((format!("{path:?}"), text.to_string()));
    });
    assert!(paths.iter().all(|(_, text)| text != CALL_ID), "{paths:?}");
    assert!(paths.iter().any(|(_, text)| text == "read_file"));
}

#[test]
fn recommended_policy_keeps_both_ids_equal() {
    let policy = PrivacyPolicy::recommended();
    let mut req = tool_round_trip();
    let outcome = run_pipeline(
        &policy,
        &RuleSet::from_policy(&policy),
        &KnownCredentials::default(),
        &mut req,
        std::time::Instant::now(),
    );
    assert!(!outcome.report.blocked);
    assert!(outcome.report.guard_error.is_none());
    assert_eq!(req.messages[1].tool_calls[0].id, CALL_ID);
    assert_eq!(req.messages[2].tool_call_id.as_deref(), Some(CALL_ID));
}
