use serde_json::{Value, json};

use super::policy::{Mode, PrivacyPolicy};
use super::redact::redact_request;
use super::restore::{RestoreStats, restore_client_json};
use super::{Category, FieldPath, Finding, RedactionMap};
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

/// A value with a quote, a backslash, and a newline: the worst case for JSON text.
const NASTY: &str = "a\"b\\c\nd@corp.co.id";

/// Builds a map holding one EMAIL value (`<RTX_EMAIL_1>`).
fn map_with(value: &str) -> RedactionMap {
    let mut req = NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "user".into(),
            content: ContentPart::from_text(value.into()),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
        }],
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    };
    let findings = [Finding {
        category: Category::Email,
        rule_id: "test".into(),
        field: FieldPath::new().key("messages").index(0).key("content"),
        range: 0..value.len(),
    }];
    let policy = PrivacyPolicy {
        mode: Mode::Redact,
        categories: Default::default(),
        ..Default::default()
    };
    let map = redact_request(&mut req, &findings, &policy);
    assert_eq!(map.redacted_count(), 1);
    map
}

fn restore(body: &mut Value, map: &RedactionMap) -> RestoreStats {
    restore_client_json(body, map)
}

fn contains(body: &Value, needle: &str) -> bool {
    body.to_string().contains(needle)
}

#[test]
fn restores_plain_text_fields_of_every_client_format() {
    let map = map_with("ann@corp.co.id");
    let mut bodies = [
        json!({"choices":[{"message":{"content":"hi <RTX_EMAIL_1>","reasoning_content":"r <RTX_EMAIL_1>","refusal":"no <RTX_EMAIL_1>"}}]}),
        json!({"content":[{"type":"text","text":"hi <RTX_EMAIL_1>"},{"type":"thinking","thinking":"t <RTX_EMAIL_1>"}]}),
        json!({"output":[{"type":"message","content":[{"type":"output_text","text":"hi <RTX_EMAIL_1>"}]}]}),
    ];
    for body in &mut bodies {
        let stats = restore(body, &map);
        assert!(stats.restored >= 1);
        assert!(!contains(body, "RTX_"));
        assert!(contains(body, "ann@corp.co.id"));
    }
}

#[test]
fn json_text_arguments_get_the_escaped_value() {
    let map = map_with(NASTY);
    for mut body in [
        json!({"choices":[{"message":{"tool_calls":[{"function":{"name":"f","arguments":"{\"to\":\"<RTX_EMAIL_1>\"}"}}]}}]}),
        json!({"output":[{"type":"function_call","name":"f","arguments":"{\"to\":\"<RTX_EMAIL_1>\"}"}]}),
    ] {
        let stats = restore(&mut body, &map);
        assert_eq!((stats.restored, stats.restore_invalid), (1, 0));
        let text = body.to_string();
        let arguments = find_arguments(&body).expect("arguments string");
        let parsed: Value = serde_json::from_str(&arguments).expect("arguments stay valid JSON");
        assert_eq!(parsed["to"], NASTY);
        assert!(!text.contains("RTX_"));
    }
}

fn find_arguments(value: &Value) -> Option<String> {
    match value {
        Value::Object(fields) => fields.iter().find_map(|(key, item)| match item {
            Value::String(text) if key == "arguments" => Some(text.clone()),
            _ => find_arguments(item),
        }),
        Value::Array(items) => items.iter().find_map(find_arguments),
        _ => None,
    }
}

#[test]
fn anthropic_tool_input_leaves_get_the_raw_value() {
    let map = map_with(NASTY);
    let mut body = json!({"content":[{"type":"tool_use","id":"t","name":"f",
        "input":{"to":"<RTX_EMAIL_1>","nested":{"list":["<RTX_EMAIL_1>"]},"arguments":"<RTX_EMAIL_1>"}}]});
    let stats = restore(&mut body, &map);
    assert_eq!(stats.restored, 3);
    let input = &body["content"][0]["input"];
    assert_eq!(input["to"], NASTY);
    assert_eq!(input["nested"]["list"][0], NASTY);
    // A leaf named `arguments` inside `input` is plain text, not JSON text.
    assert_eq!(input["arguments"], NASTY);
}

#[test]
fn value_with_quote_keeps_tool_args_valid() {
    let map = map_with(NASTY);
    let mut body = json!({"choices":[{"message":{"tool_calls":[{"function":{"arguments":"{\"q\":\"x <RTX_EMAIL_1> y\"}"}}]}}]});
    let stats = restore(&mut body, &map);
    assert_eq!((stats.restored, stats.restore_invalid), (1, 0));
    let arguments = find_arguments(&body).unwrap();
    let parsed: Value = serde_json::from_str(&arguments).unwrap();
    assert_eq!(parsed["q"], format!("x {NASTY} y"));
}

#[test]
fn arguments_that_were_not_json_before_restore_still_get_the_value() {
    // The model wrote a bare placeholder, so the text was never valid JSON. The validity
    // rule only protects arguments that were valid before: here the value is inserted.
    let map = map_with("ann@corp.co.id");
    let mut body =
        json!({"output":[{"type":"function_call","arguments":"{\"k\": <RTX_EMAIL_1>}"}]});
    let stats = restore(&mut body, &map);
    assert_eq!((stats.restored, stats.restore_invalid), (1, 0));
    assert_eq!(body["output"][0]["arguments"], "{\"k\": ann@corp.co.id}");
}

#[test]
fn invented_placeholder_left_as_is() {
    let map = map_with("ann@corp.co.id");
    let mut body = json!({"choices":[{"message":{"content":"<RTX_EMAIL_9> and <RTX_EMAIL_1>"}}]});
    let stats = restore(&mut body, &map);
    assert_eq!((stats.restored, stats.unresolved), (1, 1));
    assert_eq!(
        body["choices"][0]["message"]["content"],
        "<RTX_EMAIL_9> and ann@corp.co.id"
    );
}

#[test]
fn lowercase_placeholder_counts_near_miss_and_is_restored() {
    let map = map_with("ann@corp.co.id");
    let mut body =
        json!({"content":[{"type":"text","text":"<rtx_email_1> <Rtx_Email_1> <RTX_EMAIL_1>"}]});
    let stats = restore(&mut body, &map);
    assert_eq!(stats.near_miss, 2);
    assert_eq!(stats.restored, 3);
    assert_eq!(
        body["content"][0]["text"],
        "ann@corp.co.id ann@corp.co.id ann@corp.co.id"
    );
}

#[test]
fn response_without_placeholders_is_unchanged() {
    let map = map_with("ann@corp.co.id");
    let original = json!({"id":"x","choices":[{"message":{"content":"plain","tool_calls":[{"function":{"arguments":"{\"a\":1}"}}]}}],"usage":{"prompt_tokens":3}});
    let mut body = original.clone();
    let stats = restore(&mut body, &map);
    assert_eq!(stats, RestoreStats::default());
    assert_eq!(
        serde_json::to_vec(&body).unwrap(),
        serde_json::to_vec(&original).unwrap()
    );
}

#[test]
fn empty_map_touches_nothing() {
    let map = RedactionMap::default();
    let original = json!({"content":"<RTX_EMAIL_1> <rtx_email_1>"});
    let mut body = original.clone();
    assert_eq!(restore(&mut body, &map), RestoreStats::default());
    assert_eq!(body, original);
}

#[test]
fn inserted_value_is_never_scanned_again() {
    // The original value looks like a placeholder itself: it must stay as inserted.
    let map = map_with("<RTX_EMAIL_7>");
    let mut body = json!({"choices":[{"message":{"content":"x <RTX_EMAIL_1>"}}]});
    let stats = restore(&mut body, &map);
    assert_eq!(stats.restored, 1);
    assert_eq!(body["choices"][0]["message"]["content"], "x <RTX_EMAIL_7>");
}

#[test]
fn forced_invalid_arguments_keep_placeholders_and_the_rest_is_restored() {
    let map = map_with("ann@corp.co.id");
    let mut body = json!({"choices":[{"message":{
        "content":"mail <RTX_EMAIL_1>",
        "tool_calls":[{"function":{"arguments":"{\"to\":\"<RTX_EMAIL_1>\",\"m\":\"__force_restore_invalid__\"}"}}]}}]});
    let stats = restore(&mut body, &map);
    assert_eq!((stats.restored, stats.restore_invalid), (1, 1));
    let message = &body["choices"][0]["message"];
    assert_eq!(message["content"], "mail ann@corp.co.id");
    let arguments = find_arguments(&body).unwrap();
    assert!(arguments.contains("<RTX_EMAIL_1>"));
    assert!(!arguments.contains("ann@corp.co.id"));
}

/// Tool arguments as a Go-style provider writes them: `<` and `>` as `\u003c` and `\u003e`.
fn escaped_arguments_body(arguments: &str) -> Value {
    json!({"choices":[{"message":{"tool_calls":[{"function":{"arguments": arguments}}]}}]})
}

#[test]
fn escaped_placeholder_in_tool_arguments_is_restored() {
    let map = map_with(NASTY);
    // Escaped on both sides, either hex case, and mixed with the plain character.
    for placeholder in [
        r"\u003cRTX_EMAIL_1\u003e",
        r"\u003CRTX_EMAIL_1\u003E",
        r"\u003cRTX_EMAIL_1>",
        r"<RTX_EMAIL_1\u003e",
    ] {
        let mut body = escaped_arguments_body(&format!(r#"{{"q":"x {placeholder} y"}}"#));
        let stats = restore(&mut body, &map);
        assert_eq!(
            (stats.restored, stats.unresolved, stats.restore_invalid),
            (1, 0, 0),
            "{placeholder}"
        );
        let arguments = find_arguments(&body).unwrap();
        let parsed: Value = serde_json::from_str(&arguments).expect("arguments stay valid JSON");
        assert!(
            parsed["q"] == format!("x {NASTY} y"),
            "{placeholder}: value"
        );
    }
}

#[test]
fn escaped_placeholder_works_in_responses_arguments_too() {
    let map = map_with("ann@corp.co.id");
    let mut body = json!({"output":[{"type":"function_call","arguments":r#"{"k":"\u003cRTX_EMAIL_1\u003e"}"#}]});
    let stats = restore(&mut body, &map);
    assert_eq!((stats.restored, stats.unresolved), (1, 0));
    assert_eq!(body["output"][0]["arguments"], r#"{"k":"ann@corp.co.id"}"#);
}

#[test]
fn unknown_escaped_placeholder_is_left_and_counted() {
    let map = map_with("ann@corp.co.id");
    let arguments = r#"{"k":"\u003cRTX_EMAIL_7\u003e"}"#;
    let mut body = escaped_arguments_body(arguments);
    let stats = restore(&mut body, &map);
    assert_eq!((stats.restored, stats.unresolved), (0, 1));
    assert_eq!(find_arguments(&body).unwrap(), arguments);
}

#[test]
fn escaped_backslash_before_u003c_is_literal_text() {
    let map = map_with("ann@corp.co.id");
    // `\\u003c` is an escaped backslash followed by the text `u003c`.
    let arguments = r#"{"k":"\\u003cRTX_EMAIL_1\u003e"}"#;
    let mut body = escaped_arguments_body(arguments);
    let stats = restore(&mut body, &map);
    assert_eq!((stats.restored, stats.unresolved), (0, 0));
    assert_eq!(find_arguments(&body).unwrap(), arguments);

    // Three backslashes: an escaped backslash, then a real `\u003c`.
    let mut body = escaped_arguments_body(r#"{"k":"\\\u003cRTX_EMAIL_1\u003e"}"#);
    let stats = restore(&mut body, &map);
    assert_eq!(stats.restored, 1);
    let parsed: Value = serde_json::from_str(&find_arguments(&body).unwrap()).unwrap();
    assert_eq!(parsed["k"], "\\ann@corp.co.id");
}

#[test]
fn escaped_placeholder_in_plain_text_is_not_decoded() {
    let map = map_with("ann@corp.co.id");
    // JSON has already decoded plain text: a literal `\u003c` there is just characters.
    let mut body = json!({"choices":[{"message":{"content": r"\u003cRTX_EMAIL_1\u003e"}}]});
    let stats = restore(&mut body, &map);
    assert_eq!((stats.restored, stats.unresolved), (0, 0));
    assert_eq!(
        body["choices"][0]["message"]["content"],
        r"\u003cRTX_EMAIL_1\u003e"
    );
}
