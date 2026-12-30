use super::*;

// ---- escaping ----------------------------------------------------------------------------

#[test]
fn escape_in_partial_json() {
    // The nasty value has a quote, a backslash, and a newline. Whatever the chunking, the
    // arguments the client joins must stay valid JSON and hold the exact value.
    let args = format!("{{\"k\":\"pre {SECRET_PH} post\",\"e\":\"{EMAIL_PH}\"}}");
    for format in FORMATS {
        for cut in boundaries(&args) {
            let (head, tail) = args.split_at(cut);
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    delta(format, Kind::Tool, 0, head),
                    delta(format, Kind::Tool, 0, tail),
                    stream_end(format),
                ],
            );
            let joined = only_channel(format, &out);
            let parsed: Value = serde_json::from_str(&joined).expect("valid JSON arguments");
            assert!(
                parsed["k"] == format!("pre {NASTY} post") && parsed["e"] == EMAIL,
                "{format:?} cut {cut}: values"
            );
        }
    }
}

#[test]
fn text_lanes_get_the_raw_value_not_the_escaped_one() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(
            &mut restorer,
            vec![delta(format, Kind::Text, 0, SECRET_PH), stream_end(format)],
        );
        same(only_channel(format, &out), NASTY.to_owned(), "raw value");
    }
}
// ---- escaped placeholders in JSON text ---------------------------------------------------

/// Tool arguments as a Go-style provider writes them: `<` and `>` as `\u003c` and `\u003e`
/// (either hex case, and mixed with the plain character).
const ESCAPED_ARGS: &str = r#"{"k":"pre \u003cRTX_SECRET_1\u003e post","e":"\u003cRTX_EMAIL_1>","c":"<RTX_CARD_1_4321\u003E"}"#;

fn assert_escaped_args_restored(joined: &str, label: &str) {
    let Ok(parsed) = serde_json::from_str::<Value>(joined) else {
        panic!("{label}: arguments are not valid JSON");
    };
    assert!(
        parsed["k"] == format!("pre {NASTY} post") && parsed["e"] == EMAIL && parsed["c"] == CARD,
        "{label}: values"
    );
}

#[test]
fn escaped_placeholder_split_at_every_byte_position() {
    for format in FORMATS {
        for cut in boundaries(ESCAPED_ARGS) {
            let (head, tail) = ESCAPED_ARGS.split_at(cut);
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    delta(format, Kind::Tool, 0, head),
                    delta(format, Kind::Tool, 0, tail),
                    group_end(format, 0),
                    stream_end(format),
                ],
            );
            assert_escaped_args_restored(
                &only_channel(format, &out),
                &format!("{format:?} cut {cut}"),
            );
            assert_no_text_after_end(format, &out);
            same(restorer.stats(), stats_of(3, 0, 0), "stats");
        }
    }
}

#[test]
fn escaped_placeholder_split_in_three_and_one_byte_at_a_time() {
    let short = r"x \u003cRTX_CARD_1_4321\u003e y";
    let points = boundaries(short);
    for format in FORMATS {
        let want = test_map().restore_json_text(short).text;
        for (n, &first) in points.iter().enumerate() {
            for &second in &points[n..] {
                let mut restorer = restorer(format);
                let out = run(
                    &mut restorer,
                    vec![
                        delta(format, Kind::Tool, 0, &short[..first]),
                        delta(format, Kind::Tool, 0, &short[first..second]),
                        delta(format, Kind::Tool, 0, &short[second..]),
                        stream_end(format),
                    ],
                );
                assert!(
                    only_channel(format, &out) == want,
                    "{format:?} cuts {first},{second}"
                );
            }
        }
        let frames: Vec<SseFrame> = ESCAPED_ARGS
            .chars()
            .map(|c| delta(format, Kind::Tool, 0, &c.to_string()))
            .chain([stream_end(format)])
            .collect();
        let mut restorer = restorer(format);
        let out = run(&mut restorer, frames);
        assert_escaped_args_restored(&only_channel(format, &out), "one char per delta");
    }
}

#[test]
fn escaped_backslash_before_u003c_stays_literal_whatever_the_chunking() {
    // `\\u003c` is an escaped backslash and the text `u003c`: not a `<`.
    let literal = r#"{"k":"\\u003cRTX_EMAIL_1\u003e"}"#.to_string();
    for format in FORMATS {
        for cut in boundaries(&literal) {
            let (head, tail) = literal.split_at(cut);
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    delta(format, Kind::Tool, 0, head),
                    delta(format, Kind::Tool, 0, tail),
                    stream_end(format),
                ],
            );
            assert!(
                only_channel(format, &out) == literal,
                "{format:?} cut {cut}: changed"
            );
            same(
                restorer.stats(),
                stats_of(0, 0, 0),
                "nothing restored or unresolved",
            );
        }
    }
}

#[test]
fn three_backslashes_are_an_escaped_backslash_then_an_escape() {
    // `\\\u003c` is one escaped backslash, then the escape for `<`: a real placeholder.
    let args = r#"{"k":"\\\u003cRTX_EMAIL_1\u003e"}"#.to_string();
    for format in FORMATS {
        for cut in boundaries(&args) {
            let (head, tail) = args.split_at(cut);
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    delta(format, Kind::Tool, 0, head),
                    delta(format, Kind::Tool, 0, tail),
                    stream_end(format),
                ],
            );
            let parsed: Value =
                serde_json::from_str(&only_channel(format, &out)).expect("valid JSON");
            assert!(
                parsed["k"] == format!("\\{EMAIL}"),
                "{format:?} cut {cut}: value"
            );
        }
    }
}

/// Tool arguments with `run` backslashes before `u003cRTX_EMAIL_1\u003e`. An odd run ends
/// with the escape for `<`, so the placeholder is real. An even run is escaped backslashes
/// and a literal `u003c`: nothing to restore.
fn long_run_args(run: usize) -> String {
    format!(r#"{}u003cRTX_EMAIL_1\u003e"#, "\\".repeat(run))
}

#[test]
fn backslash_run_longer_than_window_keeps_parity() {
    let map = test_map();
    // Runs just under, at, and over the window, odd and even.
    for backslashes in [
        MAX_HELD_BYTES - 1,
        MAX_HELD_BYTES,
        MAX_HELD_BYTES + 1,
        MAX_HELD_BYTES + 2,
        2 * MAX_HELD_BYTES + 1,
        2 * MAX_HELD_BYTES + 2,
    ] {
        let args = long_run_args(backslashes);
        let want = map.restore_json_text(&args);
        // Odd run: the placeholder is restored. Even run: it is not. The test must see both.
        same(
            want.restored,
            (backslashes % 2) as u32,
            "parity of the plain restore",
        );
        for format in FORMATS {
            // Cut in two at every byte.
            for cut in boundaries(&args) {
                let (head, tail) = args.split_at(cut);
                let mut restorer = restorer(format);
                let out = run(
                    &mut restorer,
                    vec![
                        delta(format, Kind::Tool, 0, head),
                        delta(format, Kind::Tool, 0, tail),
                        stream_end(format),
                    ],
                );
                assert!(
                    only_channel(format, &out) == want.text,
                    "{format:?} run {backslashes} cut {cut}: text differs"
                );
                same(restorer.stats().restored, want.restored, "restored count");
            }
            // One byte per delta.
            let mut frames: Vec<SseFrame> = args
                .chars()
                .map(|ch| delta(format, Kind::Tool, 0, &ch.to_string()))
                .collect();
            frames.push(stream_end(format));
            let mut restorer = restorer(format);
            let out = run(&mut restorer, frames);
            assert!(
                only_channel(format, &out) == want.text,
                "{format:?} run {backslashes} byte by byte: text differs"
            );
        }
    }
}

#[test]
fn long_backslash_run_with_partial_escape_at_the_end_is_held() {
    // 45 backslashes (odd) then `u00` is cut: the last backslash must stay held.
    let map = test_map();
    let mut stats = RestoreStats::default();
    let mut buffer = HoldBuffer::default();
    let released = buffer.push(&"\\".repeat(45), &map, true, &mut stats);
    same(released.len(), 44, "all but the last backslash released");
    same(
        buffer.take_held(&map, true, &mut stats),
        "\\".to_owned(),
        "last backslash held",
    );
    // An even run of the same length holds nothing.
    let released = buffer.push(&"\\".repeat(44), &map, true, &mut stats);
    same(released.len(), 44, "even run released whole");
    same(buffer.is_empty(), true, "nothing held");
}
