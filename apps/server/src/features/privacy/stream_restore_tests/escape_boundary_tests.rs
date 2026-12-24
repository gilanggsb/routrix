use super::*;

// Plain JSON escapes (`\\`, `\"`, `\u00XX`) around real and look-alike placeholders, cut at
// every byte offset. The oracle is the restore of the whole text in one piece.

fn cases() -> Vec<String> {
    let long = "\\".repeat(2 * MAX_HELD_BYTES + 1);
    vec![
        r#"a\\b\"c\u0041\u00e9 \u003cRTX_EMAIL_1\u003e \\ \" \u0022 z"#.to_owned(),
        r#"\\\\<RTX_EMAIL_1>\\\"\u0041"#.to_owned(),
        r#"\"<RTX_CARD_1_4321>\"\u00XX \u00"#.replace("XX", "7f"),
        format!(r#"{long}\"\u003cRTX_EMAIL_1\u003e{long}\u0041"#),
        format!(r#"{long}\u0041 {long}\\"#),
        r#"\u003cRTX_EMAIL_1\u0022"#.to_owned(),
    ]
}

#[test]
fn json_escapes_split_at_every_pair_of_bytes() {
    let map = test_map();
    for args in cases() {
        let want = map.restore_json_text(&args).text;
        let points = boundaries(&args);
        // Every single cut for long inputs, every pair of cuts for short ones.
        let pairs = args.len() < 80;
        for format in FORMATS {
            for (n, &first) in points.iter().enumerate() {
                let seconds: &[usize] = if pairs { &points[n..] } else { &points[n..=n] };
                for &second in seconds {
                    let mut restorer = restorer(format);
                    let out = run(
                        &mut restorer,
                        vec![
                            delta(format, Kind::Tool, 0, &args[..first]),
                            delta(format, Kind::Tool, 0, &args[first..second]),
                            delta(format, Kind::Tool, 0, &args[second..]),
                            stream_end(format),
                        ],
                    );
                    assert!(
                        only_channel(format, &out) == want,
                        "{format:?} cuts {first},{second}: text differs"
                    );
                }
            }
        }
    }
}

#[test]
fn json_escapes_byte_by_byte_match_whole_restore() {
    let map = test_map();
    for args in cases() {
        let want = map.restore_json_text(&args).text;
        for format in FORMATS {
            let mut frames: Vec<SseFrame> = args
                .chars()
                .map(|ch| delta(format, Kind::Tool, 0, &ch.to_string()))
                .collect();
            frames.push(stream_end(format));
            let mut restorer = restorer(format);
            let out = run(&mut restorer, frames);
            assert!(
                only_channel(format, &out) == want,
                "{format:?}: text differs"
            );
        }
    }
}
