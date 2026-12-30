use super::*;

#[test]
fn responses_failed_and_incomplete_are_final() {
    let restorer = restorer(FormatLabel::OpenAiResponses);
    for kind in ["response.failed", "response.incomplete"] {
        let frame = sse(Some(kind), json!({ "type": kind, "response": {} }));
        assert!(restorer.is_final_frame(&frame), "{kind}");
    }
    let created = sse(
        Some("response.created"),
        json!({ "type": "response.created", "response": {} }),
    );
    assert!(!restorer.is_final_frame(&created));
}

#[test]
fn only_the_final_frame_is_final() {
    for format in FORMATS {
        let restorer = restorer(format);
        assert!(restorer.is_final_frame(&stream_end(format)), "{format:?}");
        assert!(
            !restorer.is_final_frame(&group_end(format, 0)),
            "{format:?}"
        );
        let text = delta(format, Kind::Text, 0, "hi");
        assert!(!restorer.is_final_frame(&text), "{format:?}");
    }
    // Anthropic's `message_delta` also closes the channels but is not the last frame.
    let claude = restorer(FormatLabel::Claude);
    let message_delta = sse(
        Some("message_delta"),
        json!({ "type": "message_delta", "delta": {}, "usage": {} }),
    );
    assert!(!claude.is_final_frame(&message_delta));
}

#[test]
fn privacy_comment_has_the_final_counts() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        // Before anything is restored, the counts are zero.
        same(
            restorer.privacy_comment(),
            Some("x-routrix-privacy redacted=3;restored=0;unresolved=0".to_owned()),
            "start",
        );
        run(
            &mut restorer,
            vec![
                delta(
                    format,
                    Kind::Text,
                    0,
                    &format!("a {EMAIL_PH} b <RTX_EMAIL_9>"),
                ),
                stream_end(format),
            ],
        );
        same(
            restorer.privacy_comment(),
            Some("x-routrix-privacy redacted=3;restored=1;unresolved=1".to_owned()),
            "after the stream",
        );
    }
}

#[test]
fn no_privacy_comment_for_an_empty_map() {
    for format in FORMATS {
        let restorer = StreamRestorer::new(Arc::new(RedactionMap::default()), format);
        same(restorer.privacy_comment(), None, "empty map");
    }
}

#[test]
fn trailing_backslashes_are_held_in_json_text_only() {
    let map = test_map();
    let mut stats = RestoreStats::default();
    let mut buffer = HoldBuffer::default();
    // A lone backslash may start `\u003c`: held. After `u003c...` the placeholder is whole.
    same(
        buffer.push("a\\", &map, true, &mut stats),
        "a".into(),
        "backslash held",
    );
    same(
        buffer.push(r"u003cRTX_EMAIL_1\u00", &map, true, &mut stats),
        String::new(),
        "unfinished placeholder held",
    );
    same(
        buffer.push("3e!", &map, true, &mut stats),
        format!("{EMAIL}!"),
        "closing completed",
    );
    same(stats.restored, 1, "one restored");
    // An unfinished escape that turns out to be something else is released.
    same(
        buffer.push(r"\u00", &map, true, &mut stats),
        String::new(),
        "held",
    );
    // A complete `\uXXXX` is held one more push: a bare placeholder may follow it.
    same(
        buffer.push("41", &map, true, &mut stats),
        String::new(),
        "letter escape held",
    );
    same(
        buffer.push(" x", &map, true, &mut stats),
        r"\u0041 x".into(),
        "not a placeholder",
    );
    // In plain text a backslash is just text.
    same(
        push(&mut buffer, &map, "a\\"),
        "a\\".into(),
        "plain text lane",
    );
    same(
        push(&mut buffer, &map, r"\u003cRTX_EMAIL_1\u003e"),
        r"\u003cRTX_EMAIL_1\u003e".into(),
        "not decoded",
    );
}
