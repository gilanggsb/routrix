use super::*;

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
fn person_and_address_placeholders_round_trip_without_last_four() {
    let text = "Name Example 1234 at Sample Street 5678";
    let mut req = request(&[text]);
    let findings = vec![
        finding(content_path(0), text, "Name Example 1234", Category::Person),
        finding(
            content_path(0),
            text,
            "Sample Street 5678",
            Category::Address,
        ),
    ];
    let map = redact_request(&mut req, &findings, &redact_policy());
    assert_eq!(content(&req, 0), "<RTX_PERSON_1> at <RTX_ADDRESS_1>");
    assert_eq!(map.restore_text(content(&req, 0)).text, text);
    assert_eq!(map.restore_json_text(content(&req, 0)).text, text);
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
