use proptest::prelude::*;
use serde_json::json;

use super::walk::walk_request;
use super::{Category, Detectors, FieldPath, scan_request};
use crate::translate::{
    ContentPart, NormalizedChatRequest, NormalizedMessage, NormalizedTool, NormalizedToolCall,
};

fn request(content: &str) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "user".into(),
            content: ContentPart::from_text(content.into()),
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

fn categories(text: &str) -> Vec<Category> {
    Detectors::new()
        .scan_text(text)
        .into_iter()
        .map(|hit| hit.category)
        .collect()
}

fn found(text: &str, category: Category) -> bool {
    categories(text) == vec![category]
}

#[test]
fn empty_request_has_no_findings() {
    let mut req = request("");
    req.messages.clear();
    assert!(scan_request(&req, &Detectors::new()).is_empty());
}

#[test]
fn email_table() {
    assert!(found("mail budi.santoso+x@corp.co.id now", Category::Email));
    assert!(categories("a@example.com b@mail.example.org c@x.test").is_empty());
    assert!(categories("not an email: a@b").is_empty());
}

#[test]
fn phone_table() {
    for ok in [
        "0812-3456-7890",
        "0812 3456 7890",
        "0812.3456.7890",
        "081234567890",
        "+62 812 3456 7890",
        "6281234567890",
    ] {
        assert!(found(&format!("call {ok} please"), Category::Phone), "{ok}");
    }
    for bad in ["0812345", "08123456789012345", "0712-3456-7890"] {
        assert!(!categories(bad).contains(&Category::Phone), "{bad}");
    }
}

#[test]
fn nik_table() {
    assert!(found("id 3201011501900001 ok", Category::Nik));
    // Woman: day plus 40.
    assert!(found("id 3201015501900001 ok", Category::Nik));
    for bad in [
        "1001011501900001",  // province 10
        "9501011501900001",  // province 95
        "3201011513900001",  // month 13
        "3201013201900001",  // day 32
        "3201010001900001",  // day 0
        "3201011501900000",  // sequence 0000
        "320101150190000",   // 15 digits
        "32010115019000011", // 17 digits
    ] {
        assert!(!categories(bad).contains(&Category::Nik), "{bad}");
    }
}

#[test]
fn nik_wins_over_card_with_keyword() {
    // 4-prefixed values are valid provinces (41); with "NIK" nearby it is a NIK.
    let digits = (0..10_000u32)
        .map(|n| format!("41010115019{n:05}"))
        .find(|d| d.len() == 16 && super::pii::luhn_valid(d) && !d.ends_with("0000"))
        .expect("a Luhn-valid candidate exists");
    assert!(found(&format!("NIK: {digits}"), Category::Nik));
    assert!(found(&format!("number {digits}"), Category::Card));
}

#[test]
fn card_table() {
    assert!(found("4111111111111111", Category::Card));
    assert!(found("pay 4111 1111 1111 1111 now", Category::Card));
    assert!(found("pay 4111-1111-1111-1111 now", Category::Card));
    assert!(found("378282246310005", Category::Card));
    assert!(categories("4000000000000001").is_empty(), "Luhn fails");
    assert!(categories("7992739871300").is_empty(), "no known prefix");
}

#[test]
fn ip_table() {
    assert!(found("host 192.168.1.10 up", Category::Ip));
    assert!(found("host 8.8.8.8", Category::Ip));
    for skip in [
        "127.0.0.1",
        "0.0.0.0",
        "version 1.2.3.4",
        "v1.2.3.4",
        "1.2.3.4.5",
        "256.1.1.1",
        "1.2.3",
    ] {
        assert!(categories(skip).is_empty(), "{skip}");
    }
}

#[test]
fn same_value_twice_gives_two_findings() {
    let req = request("a@corp.id and a@corp.id");
    let findings = scan_request(&req, &Detectors::new());
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].range, 0..9);
    assert_eq!(findings[1].range, 14..23);
}

#[test]
fn multibyte_neighbours_keep_char_boundaries() {
    let text = "日本語 é a@corp.id 世界";
    let req = request(text);
    let findings = scan_request(&req, &Detectors::new());
    assert_eq!(findings.len(), 1);
    assert_eq!(&text[findings[0].range.clone()], "a@corp.id");
}

#[test]
fn field_path_renders() {
    let path = FieldPath::new().key("messages").index(4).key("content");
    assert_eq!(path.to_string(), "messages[4].content");
}

#[test]
fn walker_covers_all_fields() {
    let mut req = request("plain");
    req.system = Some("sys".into());
    req.messages[0].reasoning_content = Some("why".into());
    req.messages[0].tool_calls.push(NormalizedToolCall {
        id: "call_1".into(),
        name: "lookup".into(),
        arguments: r#"{"to":"a\u0040corp.id","list":[{"n":42}]}"#.into(),
    });
    req.messages[0].tool_calls.push(NormalizedToolCall {
        id: "call_2".into(),
        name: "raw".into(),
        arguments: "not json b@corp.id".into(),
    });
    req.tools.push(NormalizedTool {
        name: "tool".into(),
        description: Some("desc".into()),
        parameters: json!({"properties": {"x": {"default": "c@corp.id"}}}),
        strict: None,
    });
    let mut seen = Vec::new();
    walk_request(&req, &mut |path, text| {
        seen.push((path.to_string(), text.to_string()));
    });
    let paths: Vec<&str> = seen.iter().map(|(p, _)| p.as_str()).collect();
    for expected in [
        "system",
        "messages[0].content",
        "messages[0].reasoning_content",
        "messages[0].tool_calls[0].name",
        "messages[0].tool_calls[0].arguments.to",
        "messages[0].tool_calls[0].arguments.list[0].n",
        "messages[0].tool_calls[1].arguments",
        "tools[0].name",
        "tools[0].description",
        "tools[0].parameters.properties.x.default",
    ] {
        assert!(paths.contains(&expected), "missing {expected}");
    }
    // Tool call ids are structure; see tool_id_tests.rs.
    assert!(!paths.contains(&"messages[0].tool_calls[0].id"));
    let findings = scan_request(&req, &Detectors::new());
    let fields: Vec<String> = findings.iter().map(|f| f.field.to_string()).collect();
    assert_eq!(
        fields,
        [
            "messages[0].tool_calls[0].arguments.to",
            "messages[0].tool_calls[1].arguments",
            "tools[0].parameters.properties.x.default",
        ]
    );
}

#[test]
fn pem_like_value_in_tool_json_is_decoded() {
    let mut req = request("x");
    req.messages[0].tool_calls.push(NormalizedToolCall {
        id: "c".into(),
        name: "n".into(),
        arguments: r#"{"key":"-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----"}"#
            .into(),
    });
    let mut texts = Vec::new();
    walk_request(&req, &mut |path, text| {
        if path.to_string().ends_with("arguments.key") {
            texts.push(text.to_string());
        }
    });
    assert_eq!(
        texts,
        ["-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----"]
    );
}

fn planted() -> impl Strategy<Value = (Category, &'static str)> {
    prop_oneof![
        Just((Category::Email, "rina.putri@corp.co.id")),
        Just((Category::Phone, "0812-3456-7890")),
        Just((Category::Phone, "+62 812 3456 7890")),
        Just((Category::Nik, "3201011501900001")),
        Just((Category::Card, "4111 1111 1111 1111")),
        Just((Category::Ip, "192.168.10.20")),
    ]
}

proptest! {
    #[test]
    fn one_planted_value_gives_one_finding(
        prefix in "[a-zA-Z ,!é世]{0,40}",
        suffix in "[a-zA-Z ,!é世]{0,40}",
        (category, value) in planted(),
    ) {
        let text = format!("{prefix} {value} {suffix}");
        let hits = Detectors::new().scan_text(&text);
        prop_assert_eq!(hits.len(), 1);
        prop_assert_eq!(hits[0].category, category);
        let start = prefix.len() + 1;
        prop_assert_eq!(hits[0].range.clone(), start..start + value.len());
        prop_assert!(text.is_char_boundary(hits[0].range.start));
        prop_assert!(text.is_char_boundary(hits[0].range.end));
    }
}

/// A request over the inline limit is scanned on a blocking thread.
async fn scan_big(prefix: &str) -> (super::RedactionOutcome, String) {
    let policy = super::policy::PrivacyPolicy::from_value(&json!({"mode": "redact"})).unwrap();
    let rules = std::sync::Arc::new(super::RuleSet::from_policy(&policy));
    let filler = "word ".repeat(super::pipeline::INLINE_SCAN_MAX_BYTES / 4);
    let mut req = request(&format!("{prefix} mail a.b@corp-test.id {filler}"));
    let known = super::known::KnownCredentials::default();
    let outcome = super::evaluate_request(&policy, rules, known, &mut req)
        .await
        .unwrap();
    let mut text = String::new();
    walk_request(&req, &mut |_, part| text.push_str(part));
    (outcome, text)
}

#[tokio::test]
async fn a_big_request_is_redacted_on_the_blocking_path() {
    let (outcome, text) = scan_big("please").await;
    assert!(outcome.guard_error().is_none());
    assert_eq!(outcome.report.redacted, 1);
    assert!(!text.contains("a.b@corp-test.id"));
}

#[tokio::test]
async fn a_panic_on_the_blocking_path_is_a_guard_error() {
    let (outcome, _) = scan_big("__force_privacy_blocking_panic__").await;
    let error = outcome.guard_error().unwrap();
    assert_eq!(error.reason, super::GuardReason::ScanPanic);
}
