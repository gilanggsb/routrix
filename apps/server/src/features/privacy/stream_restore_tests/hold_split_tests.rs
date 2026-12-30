use super::*;

#[test]
fn hold_buffer_releases_text_that_cannot_be_a_placeholder() {
    let map = test_map();
    let mut buffer = HoldBuffer::default();
    same(
        push(&mut buffer, &map, "plain text"),
        "plain text".into(),
        "plain",
    );
    same(
        push(&mut buffer, &map, "a < b"),
        "a < b".into(),
        "lone angle bracket",
    );
    same(
        push(&mut buffer, &map, "<b>bold</b>"),
        "<b>bold</b>".into(),
        "html tag",
    );
    same(
        push(&mut buffer, &map, "<RTX x"),
        "<RTX x".into(),
        "space ends the candidate",
    );
    assert!(buffer.is_empty(), "nothing may stay held");
}

#[test]
fn hold_buffer_holds_only_the_possible_placeholder_tail() {
    let map = test_map();
    let mut buffer = HoldBuffer::default();
    same(
        push(&mut buffer, &map, "hi <RTX_EM"),
        "hi ".into(),
        "tail held",
    );
    same(
        push(&mut buffer, &map, "AIL_1> bye"),
        format!("{EMAIL} bye"),
        "completed",
    );
    assert!(buffer.is_empty(), "nothing may stay held");
    // `<` is held, then a second `<` shows the first one was not a placeholder.
    same(
        push(&mut buffer, &map, "<"),
        String::new(),
        "single bracket held",
    );
    same(
        push(&mut buffer, &map, "<RTX_"),
        "<".into(),
        "first bracket released",
    );
    same(
        buffer.take_held(&map, false, &mut RestoreStats::default()),
        "<RTX_".into(),
        "second candidate still held",
    );
}

#[test]
fn tail_released_at_limit() {
    let map = test_map();
    let at_limit = format!("<RTX_{}", "A".repeat(MAX_HELD_BYTES - 5));
    assert_eq!(at_limit.len(), MAX_HELD_BYTES);
    let mut buffer = HoldBuffer::default();
    same(
        push(&mut buffer, &map, &at_limit),
        String::new(),
        "limit is still held",
    );
    // Two more bytes: past the limit, everything is released as is.
    same(
        push(&mut buffer, &map, "AA"),
        format!("{at_limit}AA"),
        "released past limit",
    );
    assert!(buffer.is_empty(), "nothing may stay held");

    // Same through the restorer: the client gets the long text, and no frame is lost.
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = run(
        &mut restorer,
        vec![
            delta(FormatLabel::OpenAi, Kind::Text, 0, &at_limit),
            delta(FormatLabel::OpenAi, Kind::Text, 0, "AA"),
            stream_end(FormatLabel::OpenAi),
        ],
    );
    same(
        only_channel(FormatLabel::OpenAi, &out),
        format!("{at_limit}AA"),
        "long tail released",
    );
}

#[test]
fn lowercase_lookalike_split_is_counted_as_near_miss_and_restored() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(
            &mut restorer,
            vec![
                delta(format, Kind::Text, 0, "x <rtx_em"),
                delta(format, Kind::Text, 0, "ail_1> y"),
                stream_end(format),
            ],
        );
        same(
            only_channel(format, &out),
            format!("x {EMAIL} y"),
            "text restored",
        );
        same(restorer.stats(), stats_of(1, 0, 1), "one near miss");
    }
}

#[test]
fn unknown_placeholder_is_left_and_counted_unresolved() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(
            &mut restorer,
            vec![
                delta(format, Kind::Text, 0, "a <RTX_EMAIL_"),
                delta(format, Kind::Text, 0, "7> b"),
                stream_end(format),
            ],
        );
        same(
            only_channel(format, &out),
            "a <RTX_EMAIL_7> b".into(),
            "left as is",
        );
        same(restorer.stats(), stats_of(0, 1, 0), "one unresolved");
    }
}

// ---- split at every position -------------------------------------------------------------

/// Text with every kind of placeholder, multibyte text, emoji, and stray brackets.
fn mixed_text() -> String {
    format!("日本 see {EMAIL_PH} é and {CARD_PH}🙂 <b> {SECRET_PH}ü <")
}

#[test]
fn split_at_every_byte_position() {
    let map = test_map();
    let text = mixed_text();
    for format in FORMATS {
        for kind in KINDS {
            let want = expected(&map, kind, &text);
            for cut in boundaries(&text) {
                let (head, tail) = text.split_at(cut);
                let mut restorer = restorer(format);
                let out = run(
                    &mut restorer,
                    vec![
                        delta(format, kind, 0, head),
                        delta(format, kind, 0, tail),
                        group_end(format, 0),
                        stream_end(format),
                    ],
                );
                assert!(
                    only_channel(format, &out) == want,
                    "{format:?} {kind:?} cut {cut}"
                );
                assert_no_text_after_end(format, &out);
                same(restorer.stats(), stats_of(3, 0, 0), "stats");
            }
        }
    }
}

#[test]
fn split_in_three_at_every_position() {
    let map = test_map();
    let text = format!("<RTX_CARD_1_4321> {EMAIL_PH}");
    let points = boundaries(&text);
    for format in FORMATS {
        let want = expected(&map, Kind::Text, &text);
        for (n, &first) in points.iter().enumerate() {
            for &second in &points[n..] {
                let mut restorer = restorer(format);
                let out = run(
                    &mut restorer,
                    vec![
                        delta(format, Kind::Text, 0, &text[..first]),
                        delta(format, Kind::Text, 0, &text[first..second]),
                        delta(format, Kind::Text, 0, &text[second..]),
                        group_end(format, 0),
                    ],
                );
                assert!(
                    only_channel(format, &out) == want,
                    "{format:?} cuts {first},{second}"
                );
            }
        }
    }
}

#[test]
fn one_character_per_delta() {
    let map = test_map();
    let text = mixed_text();
    for format in FORMATS {
        for kind in KINDS {
            let mut frames: Vec<SseFrame> = text
                .chars()
                .map(|c| delta(format, kind, 0, &c.to_string()))
                .collect();
            frames.push(stream_end(format));
            let mut restorer = restorer(format);
            let out = run(&mut restorer, frames);
            assert!(
                only_channel(format, &out) == expected(&map, kind, &text),
                "{format:?} {kind:?}"
            );
            same(restorer.stats(), stats_of(3, 0, 0), "stats");
        }
    }
}

#[test]
fn text_is_real_time_when_nothing_looks_like_a_placeholder() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = restorer.on_frame(delta(format, Kind::Text, 0, "hello there"));
        same(out.len(), 1, "one frame out per frame in");
        same(only_channel(format, &out), "hello there".into(), "sent now");
    }
}

#[test]
fn text_before_a_held_tail_is_sent_without_waiting() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = restorer.on_frame(delta(format, Kind::Text, 0, "hello <RTX_EM"));
        same(
            only_channel(format, &out),
            "hello ".into(),
            "head sent, tail held",
        );
    }
}
