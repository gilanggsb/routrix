use super::*;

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
    let log_only = PrivacyPolicy {
        mode: Mode::LogOnly,
        ..Default::default()
    };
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
        .insert(Category::Ip, super::super::policy::Action::LogOnly);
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
        "a@corp.co.id <RTX_EMAIL_9> <a@corp.co.id a@corp.co.id"
    );
    assert_eq!((restored.restored, restored.unresolved), (3, 1));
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
