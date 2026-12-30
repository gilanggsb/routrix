use super::*;

// ---- pass-through ------------------------------------------------------------------------

#[test]
fn frames_without_placeholders_are_forwarded_byte_for_byte() {
    for format in FORMATS {
        let mut frames: Vec<SseFrame> = KINDS
            .iter()
            .map(|kind| delta(format, *kind, 0, "no placeholder here"))
            .collect();
        // Odd spacing and key order must survive: the frame is not re-serialized.
        frames.push(SseFrame {
            event: Some("ping".into()),
            data: "{ \"type\" :  \"ping\",\"z\":1,   \"a\":2 }".into(),
            id: Some("7".into()),
            retry: Some(100),
        });
        frames.push(group_end(format, 0));
        frames.push(stream_end(format));
        let mut restorer = restorer(format);
        let out = run(&mut restorer, frames.clone());
        assert!(out == frames, "{format:?}: frames changed");
        same(restorer.stats(), RestoreStats::default(), "no stats");
    }
}

#[test]
fn empty_map_forwards_everything() {
    let mut restorer = StreamRestorer::new(Arc::new(RedactionMap::default()), FormatLabel::OpenAi);
    let frames = vec![
        delta(FormatLabel::OpenAi, Kind::Text, 0, "<RTX_EMAIL_1> <RTX_"),
        stream_end(FormatLabel::OpenAi),
    ];
    let out = run(&mut restorer, frames.clone());
    assert!(out == frames, "frames must not change");
}

#[test]
fn frame_that_fails_to_parse_is_forwarded_and_counted() {
    let format = FormatLabel::OpenAi;
    let mut restorer = restorer(format);
    let mut out = restorer.on_frame(delta(format, Kind::Text, 0, "a <RTX_EM"));
    let broken = SseFrame {
        event: None,
        data: "{not json <RTX_EMAIL_1>".into(),
        id: None,
        retry: None,
    };
    let keepalive = SseFrame {
        event: None,
        data: String::new(),
        id: None,
        retry: None,
    };
    assert!(
        restorer.on_frame(broken.clone()) == vec![broken],
        "forwarded unchanged"
    );
    assert!(
        restorer.on_frame(keepalive.clone()) == vec![keepalive],
        "empty data forwarded"
    );
    same(
        restorer.unparsed_frames(),
        1,
        "only the broken frame is counted",
    );
    // The held tail is not lost, and later text still restores.
    out.extend(restorer.on_frame(delta(format, Kind::Text, 0, "AIL_1> b")));
    out.extend(restorer.finish());
    same(
        only_channel(format, &out),
        format!("a {EMAIL} b"),
        "stream goes on",
    );
}

#[test]
fn non_object_json_frame_is_forwarded() {
    for data in ["null", "[1,2]", "\"text\"", "42"] {
        let frame = SseFrame {
            event: None,
            data: data.into(),
            id: None,
            retry: None,
        };
        for format in FORMATS {
            let mut restorer = restorer(format);
            assert!(
                restorer.on_frame(frame.clone()) == vec![frame.clone()],
                "{data}"
            );
        }
    }
}

#[test]
fn delta_with_unexpected_shape_is_forwarded() {
    let odd = [
        json!({ "choices": "nope" }),
        json!({ "choices": [{ "delta": { "content": 5 } }] }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "signature_delta", "signature": "abc" } }),
        json!({ "type": "response.output_text.delta", "output_index": 0, "delta": null }),
    ];
    for value in odd {
        for format in FORMATS {
            let frame = sse(None, value.clone());
            let mut restorer = restorer(format);
            assert!(
                restorer.on_frame(frame.clone()) == vec![frame],
                "unexpected shape changed"
            );
        }
    }
}

#[test]
fn multiple_choices_in_one_frame() {
    let format = FormatLabel::OpenAi;
    let frame = |a: &str, b: &str| {
        sse(
            None,
            json!({ "choices": [
                { "index": 0, "delta": { "content": a } },
                { "index": 1, "delta": { "content": b } } ] }),
        )
    };
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            frame("x <RTX_EMA", "y <RTX_CARD"),
            frame("IL_1>", "_1_4321>"),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let first = ChannelKey {
        group: 0,
        lane: Lane::Text(0),
    };
    let second = ChannelKey {
        group: 1,
        lane: Lane::Text(0),
    };
    assert!(
        channels.get(&first) == Some(&format!("x {EMAIL}")),
        "choice 0"
    );
    assert!(
        channels.get(&second) == Some(&format!("y {CARD}")),
        "choice 1"
    );
}

#[test]
fn parallel_tool_calls_are_separate_channels() {
    let format = FormatLabel::OpenAi;
    let frame = |j: u64, args: &str| {
        sse(
            None,
            json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [
                { "index": j, "function": { "arguments": args } }] } }] }),
        )
    };
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            frame(0, "{\"a\":\"<RTX_EM"),
            frame(1, "{\"b\":\"<RTX_SECR"),
            frame(0, "AIL_1>\"}"),
            frame(1, "ET_1>\"}"),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let first = ChannelKey {
        group: 0,
        lane: Lane::ToolArgs(0),
    };
    let second = ChannelKey {
        group: 0,
        lane: Lane::ToolArgs(1),
    };
    let a: Value = serde_json::from_str(&channels[&first]).expect("valid JSON");
    let b: Value = serde_json::from_str(&channels[&second]).expect("valid JSON");
    assert!(
        a["a"] == EMAIL && b["b"] == NASTY,
        "each call restored on its own"
    );
}
