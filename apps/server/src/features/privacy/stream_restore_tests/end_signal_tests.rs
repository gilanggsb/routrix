use super::*;

// ---- end signals and cross-format gaps ---------------------------------------------------

#[test]
fn flush_before_each_end_signal() {
    for format in FORMATS {
        for kind in KINDS {
            let mut restorer = restorer(format);
            let mut out = restorer.on_frame(delta(format, kind, 0, "t <RTX_EM"));
            let end = group_end(format, 0);
            out.extend(restorer.on_frame(end.clone()));
            assert!(out.last() == Some(&end), "end frame last and unchanged");
            same(
                only_channel(format, &out),
                "t <RTX_EM".into(),
                "tail flushed",
            );
            assert_no_text_after_end(format, &out);
        }
    }
}

#[test]
fn flush_on_cross_format_gaps() {
    let gaps: [(FormatLabel, SseFrame, &str); 5] = [
        // OpenAI -> Claude output has no content_block_stop: message_delta ends it.
        (
            FormatLabel::Claude,
            sse(
                Some("message_delta"),
                json!({ "type": "message_delta", "usage": { "output_tokens": 3 } }),
            ),
            "message_delta",
        ),
        (
            FormatLabel::Claude,
            stream_end(FormatLabel::Claude),
            "message_stop",
        ),
        // OpenAI -> Responses output has no .done events: response.completed ends it.
        (
            FormatLabel::OpenAiResponses,
            stream_end(FormatLabel::OpenAiResponses),
            "completed",
        ),
        (
            FormatLabel::OpenAi,
            stream_end(FormatLabel::OpenAi),
            "[DONE]",
        ),
        (
            FormatLabel::OpenAi,
            group_end(FormatLabel::OpenAi, 0),
            "finish_reason",
        ),
    ];
    for (format, end, label) in gaps {
        for kind in KINDS {
            let mut restorer = restorer(format);
            let mut out = restorer.on_frame(delta(format, kind, 0, "t <RTX_EM"));
            out.extend(restorer.on_frame(end.clone()));
            assert!(out.last() == Some(&end), "{label}: end frame last");
            assert!(
                only_channel(format, &out) == "t <RTX_EM",
                "{label} {kind:?}: tail flushed"
            );
            assert_no_text_after_end(format, &out);
        }
    }
}

#[test]
fn flush_when_the_stream_just_stops() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let mut out = restorer.on_frame(delta(format, Kind::Text, 0, "t <RTX_EM"));
        same(
            only_channel(format, &out),
            "t ".into(),
            "tail held before finish",
        );
        out.extend(restorer.finish());
        same(
            only_channel(format, &out),
            "t <RTX_EM".into(),
            "finish releases it",
        );
        same(restorer.finish().len(), 0, "second finish has nothing");
    }
}

#[test]
fn lone_bracket_at_the_very_end_is_released_by_finish() {
    for format in FORMATS {
        let mut restorer = restorer(format);
        let out = run(&mut restorer, vec![delta(format, Kind::Text, 0, "a <")]);
        same(only_channel(format, &out), "a <".into(), "bracket kept");
    }
}

#[test]
fn tail_frame_does_not_repeat_tool_identity() {
    let first = sse(
        None,
        json!({ "id": "c1", "model": "m", "usage": { "total_tokens": 9 }, "choices": [{
            "index": 0,
            "delta": { "role": "assistant", "tool_calls": [{
                "index": 0, "id": "call_1", "type": "function",
                "function": { "name": "lookup", "arguments": "{\"a\":\"<RTX_EM" }
            }] } }] }),
    );
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = run(&mut restorer, vec![first, stream_end(FormatLabel::OpenAi)]);
    let tail = &out[out.len() - 2];
    assert!(tail.data.contains("<RTX_EM"), "tail present");
    for repeated in ["call_1", "lookup", "assistant", "usage", "finish_reason"] {
        assert!(
            !tail.data.contains(repeated),
            "tail frame repeats {repeated}"
        );
    }
    assert!(tail.data.contains("\"model\":\"m\""), "envelope kept");
}

#[test]
fn tail_frame_keeps_the_sse_event_name() {
    let mut restorer = restorer(FormatLabel::Claude);
    let out = run(
        &mut restorer,
        vec![delta(FormatLabel::Claude, Kind::Text, 0, "<RTX_")],
    );
    same(
        out[1].event.as_deref(),
        Some("content_block_delta"),
        "event kept",
    );
}

#[test]
fn ending_frame_with_text_takes_the_tail_in_the_same_frame() {
    // The last OpenAI chunk carries both text and finish_reason.
    let last = sse(
        None,
        json!({ "choices": [{ "index": 0, "delta": { "content": "x <" }, "finish_reason": "stop" }],
                "usage": { "total_tokens": 5 } }),
    );
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = restorer.on_frame(last);
    same(out.len(), 1, "one frame");
    let json = parse(&out[0]).expect("json");
    same(
        json.pointer("/choices/0/delta/content"),
        Some(&json!("x <")),
        "text and tail",
    );
    same(
        json.pointer("/choices/0/finish_reason"),
        Some(&json!("stop")),
        "finish kept",
    );
    same(
        json.pointer("/usage/total_tokens"),
        Some(&json!(5)),
        "usage kept",
    );
}

#[test]
fn frame_that_only_held_text_is_still_sent_with_its_other_fields() {
    let format = FormatLabel::OpenAi;
    let mut restorer = restorer(format);
    let held = sse(
        None,
        json!({ "choices": [{ "index": 0, "delta": { "content": "<RTX_" } }],
                "usage": { "total_tokens": 4 } }),
    );
    let out = restorer.on_frame(held);
    same(out.len(), 1, "frame still sent");
    let json = parse(&out[0]).expect("json");
    same(
        json.pointer("/choices/0/delta/content"),
        Some(&json!("")),
        "delta emptied",
    );
    same(
        json.pointer("/usage/total_tokens"),
        Some(&json!(4)),
        "usage kept",
    );
}

#[test]
fn usage_only_frame_and_finish_pass_through_with_held_text() {
    let format = FormatLabel::OpenAi;
    let mut restorer = restorer(format);
    let mut out = restorer.on_frame(delta(format, Kind::Text, 0, "a <RTX_EMAIL_1"));
    let finish = group_end(format, 0);
    let usage = sse(
        None,
        json!({ "choices": [], "usage": { "total_tokens": 7 } }),
    );
    out.extend(restorer.on_frame(finish.clone()));
    out.extend(restorer.on_frame(usage.clone()));
    out.extend(restorer.on_frame(stream_end(format)));
    assert!(out.contains(&finish), "finish frame unchanged");
    assert!(out.contains(&usage), "usage frame unchanged");
    same(
        only_channel(format, &out),
        "a <RTX_EMAIL_1".into(),
        "cut placeholder kept",
    );
}
