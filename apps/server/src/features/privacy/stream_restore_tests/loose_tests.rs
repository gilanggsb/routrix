use super::*;

// Loose placeholders: lowercase, bracket-less and spaced forms are restored, but only when
// the exact id is in this request's map. The map has EMAIL_1, SECRET_1 and CARD_1_4321.

/// `(input, restored)` for plain text.
fn variants() -> Vec<(String, String)> {
    let nasty = NASTY.to_owned();
    vec![
        ("<rtx_email_1>".into(), EMAIL.into()),
        ("<Rtx_Email_1>".into(), EMAIL.into()),
        ("RTX_EMAIL_1".into(), EMAIL.into()),
        ("rtx_email_1".into(), EMAIL.into()),
        ("< RTX_EMAIL_1 >".into(), EMAIL.into()),
        ("<RTX_EMAIL_1 >".into(), EMAIL.into()),
        ("<  rtx_email_1  >".into(), EMAIL.into()),
        ("<\tRTX_EMAIL_1>".into(), EMAIL.into()),
        ("(RTX_EMAIL_1)".into(), format!("({EMAIL})")),
        ("RTX_EMAIL_1.".into(), format!("{EMAIL}.")),
        ("RTX_SECRET_1".into(), nasty.clone()),
        ("< rtx_secret_1 >".into(), nasty),
        ("RTX_CARD_1_4321".into(), CARD.into()),
        ("<rtx_card_1_4321>".into(), CARD.into()),
        ("< RTX_CARD_1_4321 >".into(), CARD.into()),
        // Unchanged forms from before.
        ("<RTX_EMAIL_1>".into(), EMAIL.into()),
        ("<RTX_CARD_1_4321>".into(), CARD.into()),
    ]
}

/// Text that must come back as it went in.
fn untouched() -> Vec<&'static str> {
    vec![
        "RTX_EMAIL_9",
        "<rtx_email_9>",
        "< RTX_EMAIL_9 >",
        "rtx_card_1_9999",
        "RTX_CARD_1",
        "RTX_FOO_1",
        "XRTX_EMAIL_1",
        "my_RTX_EMAIL_1",
        "RTX_EMAIL_10",
        "RTX_EMAIL_1x",
        "RTX_EMAIL_1_",
        "RTX_EMAIL_1_12345",
        "éRTX_EMAIL_1",
        "<   RTX_EMAIL_9>",
        "RTX_ EMAIL_1",
        "RTX EMAIL 1",
        "a < RTX > b",
    ]
}

#[test]
fn loose_forms_restore_when_the_id_is_in_the_map() {
    let map = test_map();
    for (input, want) in variants() {
        let got = map.restore_text(&format!("a {input} b"));
        same(got.text, format!("a {want} b"), &format!("variant {input}"));
        same(
            (got.restored, got.unresolved),
            (1, 0),
            "counted as restored",
        );
    }
}

#[test]
fn unknown_or_glued_ids_are_left_alone_and_not_counted_unresolved() {
    let map = test_map();
    for input in untouched() {
        let got = map.restore_text(input);
        same(got.text, input.to_owned(), &format!("untouched {input}"));
        same((got.restored, got.unresolved), (0, 0), "no counts");
    }
}

#[test]
fn exact_unknown_id_still_counts_unresolved() {
    let got = test_map().restore_text("<RTX_EMAIL_9> RTX_EMAIL_9");
    same(got.text, "<RTX_EMAIL_9> RTX_EMAIL_9".to_owned(), "left");
    same((got.restored, got.unresolved), (0, 1), "exact form counted");
}

#[test]
fn brackets_come_in_pairs() {
    let map = test_map();
    let got = map.restore_text("a > RTX_EMAIL_1 > b");
    same(got.text, format!("a > {EMAIL} > b"), "stray > is kept");
    let got = map.restore_text("x <RTX_EMAIL_1 y");
    same(got.text, format!("x <{EMAIL} y"), "stray < is kept");
}

#[test]
fn loose_forms_in_json_text_are_escaped() {
    let map = test_map();
    let escaped = json_escape_for_test(NASTY);
    for input in [
        "RTX_SECRET_1",
        "<rtx_secret_1>",
        r"\u003crtx_secret_1\u003e",
        r"\u003C RTX_SECRET_1 \u003E",
        r"<RTX_SECRET_1\u003e",
    ] {
        let got = map.restore_json_text(&format!("k {input} v"));
        same(got.text, format!("k {escaped} v"), &format!("json {input}"));
        same(got.restored, 1, "restored");
    }
    for input in [
        r"\\u003crtx_secret_1\u003e",
        r"\u003crtx_secret_9\u003e",
        "XRTX_SECRET_1",
    ] {
        let got = map.restore_json_text(input);
        same(
            got.text,
            input.to_owned(),
            &format!("json untouched {input}"),
        );
    }
}

pub(super) fn json_escape_for_test(value: &str) -> String {
    let quoted = serde_json::to_string(value).unwrap();
    quoted[1..quoted.len() - 1].to_owned()
}

#[test]
fn full_response_counts_loose_restores_as_restored() {
    let map = test_map();
    let mut body = json!({"choices":[{"message":{"content":"rtx_email_1 and < RTX_EMAIL_1 >"}}]});
    let stats = restore_client_json(&mut body, &map);
    same((stats.restored, stats.unresolved), (2, 0), "counts");
    same(
        body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap()
            .to_owned(),
        format!("{EMAIL} and {EMAIL}"),
        "text",
    );
}

/// Streams `parts` as delta frames of one channel and returns what the client got.
pub(super) fn stream_parts(
    format: FormatLabel,
    kind: Kind,
    parts: &[&str],
) -> (String, RestoreStats) {
    let mut restorer = restorer(format);
    let mut frames: Vec<SseFrame> = parts.iter().map(|p| delta(format, kind, 0, p)).collect();
    frames.push(stream_end(format));
    let out = run(&mut restorer, frames);
    (only_channel(format, &out), restorer.stats())
}

#[test]
fn stream_restores_every_variant_cut_at_every_byte() {
    for format in FORMATS {
        for (input, want) in variants() {
            let text = format!("a {input} b");
            for cut in boundaries(&text) {
                let (got, stats) = stream_parts(format, Kind::Text, &[&text[..cut], &text[cut..]]);
                same(got, format!("a {want} b"), &format!("{input} cut {cut}"));
                same(stats.restored, 1, "restored once");
            }
        }
    }
}

#[test]
fn stream_restores_variants_in_json_text_cut_at_every_byte() {
    let map = test_map();
    let texts = [
        "x RTX_SECRET_1 y",
        r"x \u003c rtx_secret_1 \u003e y",
        r"x <rtx_secret_1\u003e y",
    ];
    for format in FORMATS {
        for text in texts {
            let want = map.restore_json_text(text).text;
            for cut in boundaries(text) {
                let (got, _) = stream_parts(format, Kind::Tool, &[&text[..cut], &text[cut..]]);
                same(got, want.clone(), &format!("json {text} cut {cut}"));
            }
        }
    }
}

#[test]
fn stream_bare_placeholder_at_the_end_is_restored_on_finish() {
    for format in FORMATS {
        let (got, stats) = stream_parts(format, Kind::Text, &["tail RTX_EM", "AIL_1"]);
        same(got, format!("tail {EMAIL}"), "flushed and restored");
        same(stats.restored, 1, "counted");
        let (got, _) = stream_parts(format, Kind::Text, &["tail rtx_email_1"]);
        same(got, format!("tail {EMAIL}"), "single frame");
    }
}

#[test]
fn stream_respects_word_boundaries_across_frames() {
    let cases: [(&[&str], &str); 6] = [
        (&["X", "RTX_EMAIL_1 z"], "XRTX_EMAIL_1 z"),
        (&["RTX_EMAIL_1", "0 z"], "RTX_EMAIL_10 z"),
        (&["RTX_EMAIL_1", "x"], "RTX_EMAIL_1x"),
        (&["é", "RTX_EMAIL_1 z"], "éRTX_EMAIL_1 z"),
        (&["a RTX_EMAIL_", "9 z"], "a RTX_EMAIL_9 z"),
        (&["a rtx_card_1_", "9999 z"], "a rtx_card_1_9999 z"),
    ];
    for format in FORMATS {
        for (parts, want) in cases {
            let (got, stats) = stream_parts(format, Kind::Text, parts);
            same(got, want.to_owned(), &format!("boundary {parts:?}"));
            same(stats.restored, 0, "nothing restored");
        }
    }
}

#[test]
fn bare_candidates_are_held_only_while_they_can_still_match() {
    let map = test_map();
    let mut buffer = HoldBuffer::default();
    // Ordinary words that start with r are released at once, or held for a few bytes.
    same(
        push(&mut buffer, &map, "run fast, rtx "),
        "run fast, rtx ".into(),
        "prose",
    );
    assert!(buffer.is_empty(), "nothing held after a space");
    // A long look-alike run is never held past the limit.
    let long = format!("RTX_{}", "A".repeat(MAX_HELD_BYTES * 2));
    let released = push(&mut buffer, &map, &long);
    assert!(
        long.len() - released.len() <= MAX_HELD_BYTES,
        "hold is bounded"
    );
    let mut stats = RestoreStats::default();
    let rest = buffer.take_held(&map, false, &mut stats);
    same(format!("{released}{rest}"), long, "nothing lost");
    // Exactly the shape of a placeholder is held.
    same(
        push(&mut buffer, &map, "go RTX_EMAIL_1"),
        "go ".into(),
        "shape held",
    );
    same(
        push(&mut buffer, &map, " x"),
        format!("{EMAIL} x"),
        "decided by the space",
    );
}

proptest! {
    /// Text without `_`, `<` and `>` cannot hold a loose form, so exact placeholders must
    /// restore exactly as a plain replace of the three known ids does.
    #[test]
    fn exact_placeholders_restore_as_before(
        parts in proptest::collection::vec(
            ("[a-zA-Z0-9 .,é世\\n]{0,6}", 0usize..5), 0..8),
    ) {
        let map = test_map();
        let ids = ["<RTX_EMAIL_1>", "<RTX_SECRET_1>", "<RTX_CARD_1_4321>", "<RTX_EMAIL_9>", "<RTX_FOO_1_1234>"];
        let values = [EMAIL, NASTY, CARD, ids[3], ids[4]];
        let (mut input, mut want) = (String::new(), String::new());
        for (filler, which) in &parts {
            input.push_str(filler);
            want.push_str(filler);
            input.push_str(ids[*which]);
            want.push_str(values[*which]);
        }
        let got = map.restore_text(&input);
        prop_assert!(got.text == want, "plain text restore differs");
        let unknown = parts.iter().filter(|(_, w)| *w >= 3).count() as u32;
        prop_assert!(got.unresolved == unknown, "unresolved count differs");
    }
}
