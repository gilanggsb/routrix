use super::*;

// ---- lanes do not share a buffer ---------------------------------------------------------

#[test]
fn content_reasoning_and_tool_calls_of_one_choice_have_separate_buffers() {
    let format = FormatLabel::OpenAi;
    let frame = |delta: Value| sse(None, json!({ "choices": [{ "index": 0, "delta": delta }] }));
    let tool = |j: u64, args: &str| json!({ "tool_calls": [{ "index": j, "function": { "arguments": args } }] });
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            // Each lane starts a placeholder; no lane may complete another one's.
            frame(json!({ "content": "see <RTX_EM", "reasoning_content": "think <RTX_CARD_1" })),
            frame(tool(0, "{\"a\":\"<RTX_SECR")),
            frame(tool(1, "{\"b\":\"<RTX_EM")),
            frame(
                json!({ "content": "AIL_1> ok", "tool_calls": [{ "index": 0, "function": { "arguments": "ET_1>\"}" } }] }),
            ),
            frame(json!({ "reasoning_content": "_4321> done" })),
            frame(tool(1, "AIL_1>\"}")),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let get = |lane| {
        channels
            .get(&ChannelKey { group: 0, lane })
            .cloned()
            .unwrap_or_default()
    };
    same(get(Lane::Text(0)), format!("see {EMAIL} ok"), "content");
    same(
        get(Lane::Reasoning(0)),
        format!("think {CARD} done"),
        "reasoning",
    );
    let a: Value = serde_json::from_str(&get(Lane::ToolArgs(0))).expect("tool 0 JSON");
    let b: Value = serde_json::from_str(&get(Lane::ToolArgs(1))).expect("tool 1 JSON");
    assert!(a["a"] == NASTY && b["b"] == EMAIL, "tool values");
    same(restorer.stats(), stats_of(4, 0, 0), "stats");
}

#[test]
fn parallel_tool_calls_interleaved_with_a_cut_at_every_position() {
    let format = FormatLabel::OpenAi;
    let call = |j: u64, args: &str| {
        sse(
            None,
            json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [
                { "index": j, "function": { "arguments": args } }] } }] }),
        )
    };
    let first = format!(r#"{{"a":"{SECRET_PH}","n":1}}"#);
    let second = format!(r#"{{"b":"{EMAIL_PH}","c":"{CARD_PH}"}}"#);
    for cut_first in boundaries(&first) {
        for cut_second in boundaries(&second) {
            let mut restorer = restorer(format);
            let out = run(
                &mut restorer,
                vec![
                    call(0, &first[..cut_first]),
                    call(1, &second[..cut_second]),
                    call(0, &first[cut_first..]),
                    call(1, &second[cut_second..]),
                    stream_end(format),
                ],
            );
            let channels = channels_of(format, &out);
            let get = |j| {
                channels
                    .get(&ChannelKey {
                        group: 0,
                        lane: Lane::ToolArgs(j),
                    })
                    .cloned()
                    .unwrap_or_default()
            };
            let a: Value = serde_json::from_str(&get(0)).expect("tool 0 JSON");
            let b: Value = serde_json::from_str(&get(1)).expect("tool 1 JSON");
            assert!(
                a["a"] == NASTY && b["b"] == EMAIL && b["c"] == CARD,
                "cuts {cut_first},{cut_second}"
            );
        }
    }
}

#[test]
fn anthropic_blocks_have_separate_buffers() {
    let format = FormatLabel::Claude;
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            delta(format, Kind::Reasoning, 0, "r <RTX_EM"),
            delta(format, Kind::Text, 1, "t <RTX_CARD_1"),
            delta(format, Kind::Tool, 2, "{\"k\":\"<RTX_SECR"),
            delta(format, Kind::Text, 1, "_4321> t"),
            delta(format, Kind::Tool, 2, "ET_1>\"}"),
            delta(format, Kind::Reasoning, 0, "AIL_1> r"),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let get = |group, lane| {
        channels
            .get(&ChannelKey { group, lane })
            .cloned()
            .unwrap_or_default()
    };
    same(
        get(0, Lane::Reasoning(0)),
        format!("r {EMAIL} r"),
        "thinking block",
    );
    same(get(1, Lane::Text(0)), format!("t {CARD} t"), "text block");
    let args: Value = serde_json::from_str(&get(2, Lane::ToolArgs(0))).expect("tool JSON");
    assert!(args["k"] == NASTY, "tool block");
}

#[test]
fn responses_lanes_of_one_output_have_separate_buffers() {
    let format = FormatLabel::OpenAiResponses;
    let event = |kind: &str, extra: Value, text: &str| {
        let mut value = json!({ "type": kind, "output_index": 0, "delta": text });
        value
            .as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("object").clone());
        sse(Some(kind), value)
    };
    let mut restorer = restorer(format);
    let out = run(
        &mut restorer,
        vec![
            event(
                "response.reasoning_summary_text.delta",
                json!({ "summary_index": 0 }),
                "s <RTX_EM",
            ),
            event(
                "response.reasoning_text.delta",
                json!({ "content_index": 0 }),
                "r <RTX_CARD_1",
            ),
            event(
                "response.output_text.delta",
                json!({ "content_index": 0 }),
                "t <RTX_SECR",
            ),
            event(
                "response.refusal.delta",
                json!({ "content_index": 0 }),
                "f <RTX_EMAIL",
            ),
            event(
                "response.reasoning_summary_text.delta",
                json!({ "summary_index": 0 }),
                "AIL_1>",
            ),
            event(
                "response.reasoning_text.delta",
                json!({ "content_index": 0 }),
                "_4321>",
            ),
            event(
                "response.output_text.delta",
                json!({ "content_index": 0 }),
                "ET_1>",
            ),
            event(
                "response.refusal.delta",
                json!({ "content_index": 0 }),
                "_1>",
            ),
            stream_end(format),
        ],
    );
    let channels = channels_of(format, &out);
    let get = |lane| {
        channels
            .get(&ChannelKey { group: 0, lane })
            .cloned()
            .unwrap_or_default()
    };
    same(
        get(Lane::ReasoningSummary(0)),
        format!("s {EMAIL}"),
        "summary",
    );
    same(
        get(Lane::Reasoning(0)),
        format!("r {CARD}"),
        "reasoning text",
    );
    same(get(Lane::Text(0)), format!("t {NASTY}"), "output text");
    same(get(Lane::Refusal(0)), format!("f {EMAIL}"), "refusal");
}

// ---- property test -----------------------------------------------------------------------

const PIECES: &[&str] = &[
    "<RTX_EMAIL_1>",
    "<RTX_SECRET_1>",
    "<RTX_CARD_1_4321>",
    "<RTX_EMAIL_9>",
    "<rtx_email_1>",
    "<RTX_",
    "<RTX_EMAIL",
    "<",
    ">",
    "_",
    "é",
    "日本",
    "🙂",
    "abc ",
    "\"",
    "\\",
    "\n",
];

fn text_strategy() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..14).prop_map(|p| p.concat())
}

proptest! {
    #[test]
    fn proptest_random_chunking_equals_non_streaming_restore(
        text in text_strategy(),
        cuts in proptest::collection::vec(any::<usize>(), 0..8),
        format_index in 0usize..3,
        kind_index in 0usize..3,
    ) {
        let format = FORMATS[format_index];
        let kind = KINDS[kind_index];
        let map = test_map();

        let mut points: Vec<usize> = cuts.iter().map(|cut| {
            let mut at = cut % (text.len() + 1);
            while !text.is_char_boundary(at) { at -= 1; }
            at
        }).collect();
        points.push(0);
        points.push(text.len());
        points.sort_unstable();
        points.dedup();

        let mut frames: Vec<SseFrame> = points.windows(2)
            .map(|w| delta(format, kind, 0, &text[w[0]..w[1]]))
            .collect();
        frames.push(stream_end(format));
        let mut restorer = StreamRestorer::new(Arc::new(test_map()), format);
        let out = run(&mut restorer, frames);

        prop_assert!(only_channel(format, &out) == expected(&map, kind, &text), "text differs");
        assert_no_text_after_end(format, &out);

        // The counts match what the non-streaming restore says about the whole text.
        let whole = match kind {
            Kind::Tool => map.restore_json_text(&text),
            _ => map.restore_text(&text),
        };
        let want = stats_of(whole.restored, whole.unresolved, count_near_misses(&text));
        prop_assert!(restorer.stats() == want, "stats differ");

        // And the non-streaming JSON restore of the same text gives the same text.
        if !matches!(kind, Kind::Tool) {
            let mut body = json!({ "content": text });
            restore_client_json(&mut body, &map);
            prop_assert!(body["content"] == whole.text, "non-streaming text differs");
        }
    }
}
