use super::*;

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
