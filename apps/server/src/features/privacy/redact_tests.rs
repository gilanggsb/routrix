use proptest::prelude::*;
use serde_json::{Value, json};

use super::policy::{Mode, PrivacyPolicy};
use super::redact::{SYSTEM_HINT, redact_request};
use super::{Category, Detectors, FieldPath, Finding, scan_request};
use crate::translate::{
    NormalizedChatRequest, NormalizedMessage, NormalizedTool, NormalizedToolCall,
};

fn message(content: &str) -> NormalizedMessage {
    NormalizedMessage {
        role: "user".into(),
        content: content.into(),
        reasoning_content: None,
        tool_calls: Vec::new(),
        tool_call_id: None,
    }
}

fn request(contents: &[&str]) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: contents.iter().map(|c| message(c)).collect(),
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

/// Every category is redacted: a category missing from the map follows the mode.
fn redact_policy() -> PrivacyPolicy {
    let mut policy = PrivacyPolicy::default();
    policy.mode = Mode::Redact;
    policy.categories.clear();
    policy
}

fn content_path(index: usize) -> FieldPath {
    FieldPath::new().key("messages").index(index).key("content")
}

/// A finding for the first `needle` in `text`.
fn finding(field: FieldPath, text: &str, needle: &str, category: Category) -> Finding {
    let start = text.find(needle).expect("needle in text");
    finding_at(field, start..start + needle.len(), category)
}

fn finding_at(field: FieldPath, range: std::ops::Range<usize>, category: Category) -> Finding {
    Finding {
        category,
        rule_id: "test".into(),
        field,
        range,
    }
}

fn content(req: &NormalizedChatRequest, index: usize) -> &str {
    &req.messages[index].content
}

#[test]
fn same_value_same_placeholder() {
    let text = "a@corp.co.id then b@corp.co.id then a@corp.co.id";
    let mut req = request(&[text]);
    let findings = scan_request(&req, &Detectors::new());
    assert_eq!(findings.len(), 3);
    let map = redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(
        content(&req, 0),
        "<RTX_EMAIL_1> then <RTX_EMAIL_2> then <RTX_EMAIL_1>"
    );
    assert_eq!(map.redacted_count(), 3);
    assert_eq!(map.restore_text(content(&req, 0)).text, text);
}

#[test]
fn numbering_follows_first_appearance() {
    let first = "x b@corp.co.id";
    let second = "y a@corp.co.id";
    let mut req = request(&[first, second]);
    req.system = Some("sys c@corp.co.id".into());
    let findings = vec![
        // Findings are given out of request order on purpose.
        finding(content_path(1), second, "a@corp.co.id", Category::Email),
        finding(content_path(0), first, "b@corp.co.id", Category::Email),
        finding(
            FieldPath::new().key("system"),
            "sys c@corp.co.id",
            "c@corp.co.id",
            Category::Email,
        ),
    ];
    redact_request(&mut req, &findings, &redact_policy());
    assert!(
        req.system
            .as_deref()
            .unwrap()
            .starts_with("sys <RTX_EMAIL_1>")
    );
    assert_eq!(content(&req, 0), "x <RTX_EMAIL_2>");
    assert_eq!(content(&req, 1), "y <RTX_EMAIL_3>");
}

#[test]
fn literal_placeholder_in_input_is_skipped() {
    let text = "keep <RTX_EMAIL_1> and <RTX_EMAIL_2_1234> but redact a@corp.co.id";
    let mut req = request(&[text]);
    let findings = vec![finding(
        content_path(0),
        text,
        "a@corp.co.id",
        Category::Email,
    )];
    let map = redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(
        content(&req, 0),
        "keep <RTX_EMAIL_1> and <RTX_EMAIL_2_1234> but redact <RTX_EMAIL_3>"
    );
    // The literal text is not in the map, so it is reported as unresolved and kept.
    let restored = map.restore_text(content(&req, 0));
    assert_eq!(restored.text, text);
    assert_eq!((restored.restored, restored.unresolved), (1, 2));
}

#[test]
fn card_and_nik_keep_last_four() {
    let text = "card 4111 1111 1111 4321 nik 3171234567890001 short 12";
    let mut req = request(&[text]);
    let findings = vec![
        finding(content_path(0), text, "4111 1111 1111 4321", Category::Card),
        finding(content_path(0), text, "3171234567890001", Category::Nik),
        // The last "12" in the text, the short one at the end.
        finding_at(content_path(0), text.len() - 2..text.len(), Category::Nik),
    ];
    let map = redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(
        content(&req, 0),
        "card <RTX_CARD_1_4321> nik <RTX_NIK_1_0001> short <RTX_NIK_2>"
    );
    assert_eq!(map.restore_text(content(&req, 0)).text, text);
}

#[test]
fn tool_arguments_stay_valid_json() {
    // A value with a quote, a backslash and a newline, found in the decoded argument.
    let secret = "pa\"ss\\word\nline2";
    let args = json!({ "key": format!("use {secret} now"), "n": 3 }).to_string();
    let mut req = request(&["hi"]);
    req.messages[0].tool_calls.push(NormalizedToolCall {
        id: "call_1".into(),
        name: "run".into(),
        arguments: args,
    });
    let field = FieldPath::new()
        .key("messages")
        .index(0)
        .key("tool_calls")
        .index(0)
        .key("arguments")
        .key("key");
    let decoded = format!("use {secret} now");
    let findings = vec![finding(field, &decoded, secret, Category::Credential)];
    let map = redact_request(&mut req, &findings, &redact_policy());

    let redacted_args = &req.messages[0].tool_calls[0].arguments;
    let parsed: Value = serde_json::from_str(redacted_args).expect("still valid JSON");
    assert_eq!(parsed["key"], "use <RTX_SECRET_1> now");
    assert_eq!(parsed["n"], 3);
    assert!(!redacted_args.contains("word"));

    // Restoring into the JSON text yields valid JSON with the exact original value.
    let back = map.restore_json_text(redacted_args);
    assert_eq!(back.restored, 1);
    let parsed: Value = serde_json::from_str(&back.text).expect("restored JSON is valid");
    assert_eq!(parsed["key"], decoded);
}

#[test]
fn tool_arguments_without_findings_are_not_reserialized() {
    let args = "{ \"a\" :   \"x\" }";
    let mut req = request(&["a@corp.co.id"]);
    req.messages[0].tool_calls.push(NormalizedToolCall {
        id: "c".into(),
        name: "n".into(),
        arguments: args.into(),
    });
    let findings = vec![finding(
        content_path(0),
        "a@corp.co.id",
        "a@corp.co.id",
        Category::Email,
    )];
    redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(req.messages[0].tool_calls[0].arguments, args);
}

#[test]
fn invalid_json_arguments_are_redacted_as_raw_text() {
    let args = "not json a@corp.co.id";
    let mut req = request(&["hi"]);
    req.messages[0].tool_calls.push(NormalizedToolCall {
        id: "c".into(),
        name: "n".into(),
        arguments: args.into(),
    });
    let field = FieldPath::new()
        .key("messages")
        .index(0)
        .key("tool_calls")
        .index(0)
        .key("arguments");
    let findings = vec![finding(field, args, "a@corp.co.id", Category::Email)];
    redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(
        req.messages[0].tool_calls[0].arguments,
        "not json <RTX_EMAIL_1>"
    );
}

#[test]
fn tool_schema_and_reasoning_are_redacted() {
    let mut req = request(&["hi"]);
    req.messages[0].reasoning_content = Some("think a@corp.co.id".into());
    req.tools.push(NormalizedTool {
        name: "t".into(),
        description: Some("mail a@corp.co.id".into()),
        parameters: json!({ "default": "a@corp.co.id" }),
        strict: None,
    });
    let findings = scan_request(&req, &Detectors::new());
    assert_eq!(findings.len(), 3);
    redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(
        req.messages[0].reasoning_content.as_deref(),
        Some("think <RTX_EMAIL_1>")
    );
    assert_eq!(
        req.tools[0].description.as_deref(),
        Some("mail <RTX_EMAIL_1>")
    );
    assert_eq!(req.tools[0].parameters["default"], "<RTX_EMAIL_1>");
    assert!(scan_request(&req, &Detectors::new()).is_empty());
}

#[test]
fn overlapping_findings_take_longest() {
    let text = "id 1234567890123456 end";
    let mut req = request(&[text]);
    let findings = vec![
        // Same span twice, a shorter one inside, and one that sticks out on the right.
        finding_at(content_path(0), 3..19, Category::Phone),
        finding_at(content_path(0), 3..19, Category::Nik),
        finding_at(content_path(0), 5..9, Category::Phone),
        finding_at(content_path(0), 15..21, Category::Card),
    ];
    let map = redact_request(&mut req, &findings, &redact_policy());
    // One merged region 3..21: one placeholder, no fragment of the value left.
    assert_eq!(content(&req, 0), "id <RTX_PHONE_1>nd");
    assert_eq!(map.redacted_count(), 1);
    assert_eq!(map.restore_text(content(&req, 0)).text, text);
}

#[test]
fn touching_findings_stay_separate() {
    let text = "aaaabbbb";
    let mut req = request(&[text]);
    let findings = vec![
        finding_at(content_path(0), 0..4, Category::Email),
        finding_at(content_path(0), 4..8, Category::Email),
    ];
    redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(content(&req, 0), "<RTX_EMAIL_1><RTX_EMAIL_2>");
}

#[test]
fn hint_added_once_and_creates_system() {
    let text = "a@corp.co.id";
    let findings_for = |req: &NormalizedChatRequest| scan_request(req, &Detectors::new());

    let mut without = request(&[text]);
    let findings = findings_for(&without);
    redact_request(&mut without, &findings, &redact_policy());
    assert_eq!(without.system.as_deref(), Some(SYSTEM_HINT));

    let mut with = request(&[text]);
    with.system = Some("Be brief.".into());
    let findings = findings_for(&with);
    redact_request(&mut with, &findings, &redact_policy());
    assert_eq!(with.system, Some(format!("Be brief.\n\n{SYSTEM_HINT}")));
    assert_eq!(
        with.system.as_deref().unwrap().matches(SYSTEM_HINT).count(),
        1
    );

    // A system that already holds the hint is left as is.
    let mut again = request(&[text]);
    again.system = with.system.clone();
    let findings = findings_for(&again);
    redact_request(&mut again, &findings, &redact_policy());
    assert_eq!(again.system, with.system);
}

#[test]
fn nothing_to_redact_leaves_request_untouched() {
    let mut req = request(&["a@corp.co.id"]);
    let before = req.clone();
    let findings = scan_request(&req, &Detectors::new());

    // Policy only logs.
    let mut log_only = PrivacyPolicy::default();
    log_only.mode = Mode::LogOnly;
    let map = redact_request(&mut req, &findings, &log_only);
    assert!(map.is_empty());
    assert_eq!(req, before);

    // No findings at all.
    let map = redact_request(&mut req, &[], &redact_policy());
    assert!(map.is_empty());
    assert_eq!(req, before);
}

#[test]
fn per_category_action_is_respected() {
    let text = "a@corp.co.id 10.0.0.1";
    let mut req = request(&[text]);
    let mut policy = redact_policy();
    policy
        .categories
        .insert(Category::Ip, super::policy::Action::LogOnly);
    let findings = vec![
        finding(content_path(0), text, "a@corp.co.id", Category::Email),
        finding(content_path(0), text, "10.0.0.1", Category::Ip),
    ];
    redact_request(&mut req, &findings, &policy);
    assert_eq!(content(&req, 0), "<RTX_EMAIL_1> 10.0.0.1");
}

#[test]
fn multibyte_text_around_values_stays_valid() {
    let text = "héllo 世界 a@corp.co.id ñ 🙂 b@corp.co.id 終";
    let mut req = request(&[text]);
    let findings = scan_request(&req, &Detectors::new());
    assert_eq!(findings.len(), 2);
    let map = redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(
        content(&req, 0),
        "héllo 世界 <RTX_EMAIL_1> ñ 🙂 <RTX_EMAIL_2> 終"
    );
    assert_eq!(map.restore_text(content(&req, 0)).text, text);
}

#[test]
fn bad_ranges_are_ignored_not_panicking() {
    let text = "é@x";
    let mut req = request(&[text]);
    let findings = vec![
        finding_at(content_path(0), 1..2, Category::Email), // inside the 2-byte char
        finding_at(content_path(0), 0..99, Category::Email), // past the end
    ];
    let map = redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(content(&req, 0), text);
    assert!(map.is_empty());
}

#[test]
fn value_inside_escaped_pem_key_is_replaced_in_decoded_form() {
    let pem = "-----BEGIN KEY-----\nabc\"def\n-----END KEY-----";
    // The wire form is JSON-escaped, the scanner sees the decoded string.
    let args = json!({ "pem": format!("key: {pem}") }).to_string();
    assert!(args.contains("\\n"));
    let mut req = request(&["hi"]);
    req.messages[0].tool_calls.push(NormalizedToolCall {
        id: "c".into(),
        name: "n".into(),
        arguments: args,
    });
    let field = FieldPath::new()
        .key("messages")
        .index(0)
        .key("tool_calls")
        .index(0)
        .key("arguments")
        .key("pem");
    let findings = vec![finding(
        field,
        &format!("key: {pem}"),
        pem,
        Category::Credential,
    )];
    let map = redact_request(&mut req, &findings, &redact_policy());
    let redacted = &req.messages[0].tool_calls[0].arguments;
    assert!(!redacted.contains("BEGIN") && !redacted.contains("abc"));
    let back: Value = serde_json::from_str(&map.restore_json_text(redacted).text).unwrap();
    assert_eq!(back["pem"], format!("key: {pem}"));
}

#[test]
fn restore_leaves_invented_and_broken_placeholders() {
    let mut req = request(&["a@corp.co.id"]);
    let findings = scan_request(&req, &Detectors::new());
    let map = redact_request(&mut req, &findings, &redact_policy());
    let restored = map.restore_text("<RTX_EMAIL_1> <RTX_EMAIL_9> <RTX_EMAIL_1 <rtx_email_1>");
    assert_eq!(
        restored.text,
        "a@corp.co.id <RTX_EMAIL_9> <RTX_EMAIL_1 <rtx_email_1>"
    );
    assert_eq!((restored.restored, restored.unresolved), (1, 1));
}

#[test]
fn restore_does_not_expand_placeholders_inside_values() {
    // A value that looks like another placeholder must come back as written.
    let text = "x <RTX_SECRET_2> y";
    let mut req = request(&[text, "tok-aaaa"]);
    let findings = vec![
        finding(
            content_path(0),
            text,
            "<RTX_SECRET_2>",
            Category::Credential,
        ),
        finding(
            content_path(1),
            "tok-aaaa",
            "tok-aaaa",
            Category::Credential,
        ),
    ];
    let map = redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(map.restore_text(content(&req, 0)).text, text);
}

fn filler() -> impl Strategy<Value = String> {
    "[a-z é世🙂\"\\\\<>_\n]{0,8}"
}

fn value() -> impl Strategy<Value = (Category, String)> {
    prop_oneof![
        "[a-z]{1,6}@[a-z]{1,6}\\.com".prop_map(|v| (Category::Email, v)),
        "[0-9]{4,16}".prop_map(|v| (Category::Card, v)),
        "[0-9]{16}".prop_map(|v| (Category::Nik, v)),
        "[a-zA-Z0-9\"\\\\\n é]{12,20}".prop_map(|v| (Category::Credential, v)),
    ]
}

proptest! {
    #[test]
    fn proptest_restore_of_redact_is_identity(
        parts in proptest::collection::vec((filler(), value()), 1..6),
        tail in filler(),
        as_tool_args in any::<bool>(),
    ) {
        let mut text = String::new();
        let mut spans = Vec::new();
        for (before, (category, v)) in &parts {
            text.push_str(before);
            spans.push((text.len()..text.len() + v.len(), *category));
            text.push_str(v);
        }
        text.push_str(&tail);

        let (mut req, field) = if as_tool_args {
            // The same text as a decoded string leaf inside tool arguments.
            let mut req = request(&["hi"]);
            req.messages[0].tool_calls.push(NormalizedToolCall {
                id: "c".into(),
                name: "n".into(),
                arguments: json!({ "k": text }).to_string(),
            });
            let field = FieldPath::new().key("messages").index(0).key("tool_calls").index(0)
                .key("arguments").key("k");
            (req, field)
        } else {
            (request(&[&text]), content_path(0))
        };
        let original = req.clone();
        let findings: Vec<Finding> = spans
            .into_iter()
            .map(|(range, category)| finding_at(field.clone(), range, category))
            .collect();

        let map = redact_request(&mut req, &findings, &redact_policy());
        if as_tool_args {
            let args = &req.messages[0].tool_calls[0].arguments;
            let restored = map.restore_json_text(args);
            prop_assert_eq!(restored.unresolved, 0);
            let restored: Value = serde_json::from_str(&restored.text).expect("valid JSON");
            prop_assert_eq!(restored["k"].as_str(), Some(text.as_str()));
        } else {
            let restored = map.restore_text(content(&req, 0));
            prop_assert_eq!(restored.unresolved, 0);
            prop_assert_eq!(restored.text.as_str(), text.as_str());
        }
        // The system hint is the only other change.
        prop_assert_eq!(req.messages.len(), original.messages.len());
        prop_assert!(req.system.is_some());
    }
}

#[test]
fn invalid_spans_in_tool_arguments_leave_them_byte_identical() {
    // Odd spacing proves the JSON was not parsed and written again.
    let args = "{ \"k\" :  \"é@x\" }";
    let mut req = request(&["hi"]);
    req.messages[0].tool_calls.push(NormalizedToolCall {
        id: "c".into(),
        name: "n".into(),
        arguments: args.into(),
    });
    let field = FieldPath::new()
        .key("messages")
        .index(0)
        .key("tool_calls")
        .index(0)
        .key("arguments")
        .key("k");
    let findings = vec![
        finding_at(field.clone(), 1..2, Category::Email), // inside the 2-byte char
        finding_at(field, 0..99, Category::Email),        // past the end
    ];
    let map = redact_request(&mut req, &findings, &redact_policy());
    assert!(map.is_empty());
    assert_eq!(req.messages[0].tool_calls[0].arguments, args);
}

#[test]
fn equal_length_tie_goes_to_lowest_category_whatever_the_input_order() {
    let text = "1234567890";
    // Phone is before Nik in the Category order, so it wins on the same span.
    for categories in [
        [Category::Nik, Category::Phone],
        [Category::Phone, Category::Nik],
    ] {
        let mut req = request(&[text]);
        let findings: Vec<Finding> = categories
            .into_iter()
            .map(|category| finding_at(content_path(0), 0..10, category))
            .collect();
        redact_request(&mut req, &findings, &redact_policy());
        assert_eq!(content(&req, 0), "<RTX_PHONE_1>");
    }
}
