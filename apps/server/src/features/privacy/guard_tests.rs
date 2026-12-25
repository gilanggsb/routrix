//! Guard tests. Assertions compare reasons and paths only, so a failure never prints a
//! planted value.

use super::guard::{GuardReason, check};
use super::known::KnownCredentials;
use super::policy::{Mode, PrivacyPolicy};
use super::redact::redact_request;
use super::{RedactionMap, RuleSet, scan_all};
use crate::translate::{
    ContentPart, NormalizedChatRequest, NormalizedMessage, NormalizedTool, NormalizedToolCall,
};

const EMAIL: &str = "planted.person@corp-test.id";

fn redact_policy() -> PrivacyPolicy {
    PrivacyPolicy {
        mode: Mode::Redact,
        categories: std::collections::HashMap::new(),
        custom_rules: Vec::new(),
        controls: Default::default(),
        on_guard_failure: Default::default(),
        ner: Default::default(),
    }
}

fn request(content: &str, arguments: Option<&str>) -> NormalizedChatRequest {
    let tool_calls = arguments
        .map(|args| {
            vec![NormalizedToolCall {
                id: "call_1".into(),
                name: "lookup".into(),
                arguments: args.into(),
            }]
        })
        .unwrap_or_default();
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "user".into(),
            content: ContentPart::from_text(content.into()),
            reasoning_content: None,
            tool_calls,
            tool_call_id: None,
        }],
        tools: Vec::<NormalizedTool>::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

/// Redacts a request the normal way and returns the pieces the guard needs.
fn redacted(original: &NormalizedChatRequest) -> (NormalizedChatRequest, RedactionMap) {
    let known = KnownCredentials::default();
    let findings = scan_all(original, &RuleSet::built_in(), &known);
    let mut req = original.clone();
    let map = redact_request(&mut req, &findings, &redact_policy());
    (req, map)
}

fn run(
    original: &NormalizedChatRequest,
    redacted: &NormalizedChatRequest,
    map: &RedactionMap,
) -> Result<(), super::GuardError> {
    check(
        original,
        redacted,
        map,
        &redact_policy(),
        &RuleSet::built_in(),
        &KnownCredentials::default(),
    )
}

#[test]
fn clean_redaction_passes() {
    let original = request(
        &format!("mail {EMAIL}"),
        Some(&format!(r#"{{"to":"{EMAIL}"}}"#)),
    );
    let (red, map) = redacted(&original);
    assert!(!map.is_empty());
    assert!(run(&original, &red, &map).is_ok());
}

#[test]
fn value_left_in_the_request_is_found_by_the_rescan() {
    let original = request(&format!("mail {EMAIL}"), None);
    let (_, map) = redacted(&original);
    // Pretend redaction missed the field.
    let error = run(&original, &original, &map).unwrap_err();
    assert_eq!(error.reason, GuardReason::RescanFoundValue);
    assert_eq!(error.field, "messages[0].content");
    assert_eq!(error.category.map(|c| c.as_str()), Some("email"));
}

#[test]
fn broken_tool_arguments_are_reported() {
    let original = request("hi", Some(r#"{"a":"b"}"#));
    let mut broken = original.clone();
    broken.messages[0].tool_calls[0].arguments = r#"{"a":"#.into();
    let error = run(&original, &broken, &RedactionMap::default()).unwrap_err();
    assert_eq!(error.reason, GuardReason::ToolArgsInvalid);
    assert_eq!(error.field, "messages[0].tool_calls[0].arguments");
}

#[test]
fn text_that_does_not_restore_is_a_roundtrip_mismatch() {
    let original = request(&format!("mail {EMAIL}"), None);
    let (mut red, map) = redacted(&original);
    let ContentPart::Text(text) = &mut red.messages[0].content[0] else {
        panic!("expected a text part");
    };
    text.push_str(" tampered");
    let error = run(&original, &red, &map).unwrap_err();
    assert_eq!(error.reason, GuardReason::RoundtripMismatch);
    assert_eq!(error.field, "messages[0].content");
}

#[test]
fn client_keys_in_tool_arguments_are_hidden_from_the_field_path() {
    let original = request("hi", Some(&format!(r#"{{"{EMAIL}":"x"}}"#)));
    let mut tampered = original.clone();
    tampered.messages[0].tool_calls[0].arguments = format!(r#"{{"{EMAIL}":"y"}}"#);
    let error = run(&original, &tampered, &RedactionMap::default()).unwrap_err();
    assert_eq!(error.reason, GuardReason::RoundtripMismatch);
    assert_eq!(error.field, "messages[0].tool_calls[0].arguments.*");
    assert!(!error.summary().contains("planted"));
}

#[test]
fn guard_error_json_has_the_four_keys() {
    let original = request(&format!("mail {EMAIL}"), None);
    let (_, map) = redacted(&original);
    let error = run(&original, &original, &map).unwrap_err();
    assert_eq!(
        error.to_json(),
        serde_json::json!({
            "stage": "guard",
            "reason": "rescan_found_value",
            "field": "messages[0].content",
            "category": "email",
        })
    );
}
