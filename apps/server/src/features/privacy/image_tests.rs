//! Images next to text: the firewall reads and rewrites text only. Assertions compare
//! counts and equality, so a failure never prints a planted value.

use std::sync::Arc;

use serde_json::json;

use super::evaluate_request;
use super::known::KnownCredentials;
use super::policy::PrivacyPolicy;
use super::rules::RuleSet;
use super::walk::walk_request;
use crate::translate::{
    ContentPart, ImagePart, ImageSource, NormalizedChatRequest, NormalizedMessage,
};

const EMAIL: &str = "planted.person@corp-test.id";
const PNG_BASE64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk";

fn image() -> ContentPart {
    ContentPart::Image(ImagePart {
        source: ImageSource::Base64 {
            media_type: "image/png".into(),
            data: PNG_BASE64.into(),
        },
        detail: None,
    })
}

fn request(content: Vec<ContentPart>) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "user".into(),
            content,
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

fn policy(value: serde_json::Value) -> PrivacyPolicy {
    PrivacyPolicy::from_value(&value).unwrap()
}

#[test]
fn walk_visits_text_parts_only() {
    let req = request(vec![ContentPart::Text("before".into()), image()]);
    let mut seen = Vec::new();
    walk_request(&req, &mut |_, text| seen.push(text.to_owned()));
    assert_eq!(seen, vec!["before".to_owned()]);
}

#[tokio::test]
async fn secret_next_to_image_is_redacted_image_untouched() {
    let policy = policy(json!({"mode": "redact"}));
    let rules = Arc::new(RuleSet::from_policy(&policy));
    let mut req = request(vec![
        ContentPart::Text(format!("mail {EMAIL}")),
        image(),
        ContentPart::Text("after".into()),
    ]);
    let outcome = evaluate_request(&policy, rules, KnownCredentials::default(), &mut req)
        .await
        .unwrap();
    assert!(outcome.report.guard_error.is_none());
    assert_eq!(outcome.report.redacted, 1);
    let content = &req.messages[0].content;
    assert_eq!(content.len(), 3);
    assert!(matches!(&content[0], ContentPart::Text(t) if !t.contains(EMAIL)));
    assert_eq!(content[1], image());
    assert_eq!(content[2], ContentPart::Text("after".into()));
}

#[tokio::test]
async fn custom_regex_matching_base64_does_not_touch_image() {
    let policy = policy(json!({
        "mode": "redact",
        "categories": {"secret": "redact"},
        "customRules": [{
            "id": "b64",
            "keywords": ["iVBOR"],
            "regex": "iVBOR[A-Za-z0-9+/]+",
            "category": "secret",
            "enabled": true
        }]
    }));
    let rules = Arc::new(RuleSet::from_policy(&policy));
    // Control: the same rule does hit this data when it is text.
    assert_eq!(rules.scan_text(PNG_BASE64).len(), 1);
    let mut req = request(vec![ContentPart::Text("look".into()), image()]);
    let outcome = evaluate_request(&policy, rules, KnownCredentials::default(), &mut req)
        .await
        .unwrap();
    assert!(outcome.report.guard_error.is_none());
    assert!(!outcome.report.has_findings());
    assert_eq!(outcome.report.redacted, 0);
    assert_eq!(req.messages[0].content[1], image());
}

#[tokio::test]
async fn image_only_message_passes_firewall() {
    let policy = policy(json!({"mode": "redact"}));
    let rules = Arc::new(RuleSet::from_policy(&policy));
    let mut req = request(vec![image()]);
    let outcome = evaluate_request(&policy, rules, KnownCredentials::default(), &mut req)
        .await
        .unwrap();
    assert!(!outcome.report.blocked);
    assert!(outcome.report.guard_error.is_none());
    assert!(!outcome.report.has_findings());
    assert_eq!(req.messages[0].content, vec![image()]);
}

#[tokio::test]
async fn images_survive_the_blocking_scan_path() {
    let policy = policy(json!({"mode": "redact"}));
    let rules = Arc::new(RuleSet::from_policy(&policy));
    // Text above the inline limit sends the request through spawn_blocking.
    let filler = "word ".repeat(60 * 1024);
    let mut req = request(vec![
        ContentPart::Text(format!("{filler} mail {EMAIL}")),
        image(),
    ]);
    req.model = "keep-me".into();
    let outcome = evaluate_request(&policy, rules, KnownCredentials::default(), &mut req)
        .await
        .unwrap();
    assert!(outcome.report.guard_error.is_none());
    assert_eq!(outcome.report.redacted, 1);
    assert_eq!(req.model, "keep-me");
    let content = &req.messages[0].content;
    assert!(matches!(&content[0], ContentPart::Text(t) if !t.contains(EMAIL)));
    assert_eq!(content[1], image());
}
