use super::*;

// ---- full-text frames --------------------------------------------------------------------

#[test]
fn full_text_events_are_restored() {
    let mut restorer = restorer(FormatLabel::Claude);
    let start = sse(
        Some("message_start"),
        json!({ "type": "message_start",
                "message": { "content": [{ "type": "text", "text": format!("hi {EMAIL_PH}") }] } }),
    );
    let out = restorer.on_frame(start);
    let json = parse(&out[0]).expect("json");
    same(
        json.pointer("/message/content/0/text"),
        Some(&json!(format!("hi {EMAIL}"))),
        "message_start restored",
    );

    let mut restorer = self::restorer(FormatLabel::OpenAiResponses);
    let args = format!("{{\"k\":\"{SECRET_PH}\"}}");
    let item_done = sse(
        Some("response.output_item.done"),
        json!({ "type": "response.output_item.done", "output_index": 0,
                "item": { "type": "function_call", "arguments": args } }),
    );
    let text_done = sse(
        Some("response.output_text.done"),
        json!({ "type": "response.output_text.done", "output_index": 1, "text": format!("a {CARD_PH}") }),
    );
    let out: Vec<SseFrame> = [item_done, text_done]
        .into_iter()
        .flat_map(|f| restorer.on_frame(f))
        .collect();
    let item = parse(&out[0]).expect("json");
    let arguments = item
        .pointer("/item/arguments")
        .and_then(Value::as_str)
        .expect("arguments");
    let parsed: Value = serde_json::from_str(arguments).expect("arguments stay valid JSON");
    assert!(
        parsed["k"] == NASTY,
        "tool arguments restored with escaping"
    );
    let text = parse(&out[1]).expect("json");
    same(
        text.pointer("/text"),
        Some(&json!(format!("a {CARD}"))),
        "text done restored",
    );
}

#[test]
fn completed_response_after_deltas_is_not_counted_twice() {
    let format = FormatLabel::OpenAiResponses;
    let mut restorer = restorer(format);
    let completed = sse(
        Some("response.completed"),
        json!({ "type": "response.completed", "response": { "output": [{ "type": "message",
            "content": [{ "type": "output_text", "text": format!("see {EMAIL_PH}") }] }] } }),
    );
    let out = run(
        &mut restorer,
        vec![
            delta(format, Kind::Text, 0, "see <RTX_EMA"),
            delta(format, Kind::Text, 0, "IL_1>"),
            completed,
        ],
    );
    let last = parse(out.last().expect("frames")).expect("json");
    same(
        last.pointer("/response/output/0/content/0/text"),
        Some(&json!(format!("see {EMAIL}"))),
        "full response restored",
    );
    same(
        restorer.stats().restored,
        1,
        "one placeholder, counted once",
    );
}

#[test]
fn full_text_only_stream_is_counted() {
    // Cross-format output may carry text only in the full-text event.
    let format = FormatLabel::OpenAiResponses;
    let mut restorer = restorer(format);
    let completed = sse(
        Some("response.completed"),
        json!({ "type": "response.completed", "response": { "output_text": format!("{EMAIL_PH} {EMAIL_PH}") } }),
    );
    let _ = run(&mut restorer, vec![completed]);
    same(
        restorer.stats(),
        stats_of(2, 0, 0),
        "counted from the full-text event",
    );
}

#[test]
fn plain_reasoning_field_is_restored_next_to_content() {
    let chunk = |content: &str, reasoning: &str| {
        sse(
            None,
            json!({ "choices": [{ "index": 0,
                "delta": { "content": content, "reasoning": reasoning } }] }),
        )
    };
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = run(
        &mut restorer,
        vec![
            chunk("a <RTX_EMA", "r <RTX_CARD_1"),
            chunk("IL_1> b", "_4321> s"),
            stream_end(FormatLabel::OpenAi),
        ],
    );
    let mut content = String::new();
    let mut reasoning = String::new();
    for json in out.iter().filter_map(parse) {
        content.push_str(
            json.pointer("/choices/0/delta/content")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        reasoning.push_str(
            json.pointer("/choices/0/delta/reasoning")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
    }
    same(content, format!("a {EMAIL} b"), "content restored");
    same(reasoning, format!("r {CARD} s"), "reasoning restored");
    same(restorer.stats(), stats_of(2, 0, 0), "both counted");
}

#[test]
fn tool_name_split_over_deltas_is_restored() {
    let name_chunk = |name: &str| {
        sse(
            None,
            json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [{
                "index": 0, "function": { "name": name } }] } }] }),
        )
    };
    let mut restorer = restorer(FormatLabel::OpenAi);
    let out = run(
        &mut restorer,
        vec![
            name_chunk("get_<RTX_EMA"),
            name_chunk("IL_1>_now"),
            name_chunk("tail_<RTX_"),
            group_end(FormatLabel::OpenAi, 0),
        ],
    );
    let names: String = out
        .iter()
        .filter_map(parse)
        .filter_map(|json| {
            json.pointer("/choices/0/delta/tool_calls/0/function/name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    same(
        names,
        format!("get_{EMAIL}_nowtail_<RTX_"),
        "name restored, tail flushed",
    );
    same(restorer.stats(), stats_of(1, 0, 0), "name counted");
}

#[test]
fn responses_done_and_completed_frames_do_not_inflate_counts() {
    let format = FormatLabel::OpenAiResponses;
    let mut restorer = restorer(format);
    let text = format!("{EMAIL_PH} and {CARD_PH}");
    let args = format!("{{\"k\":\"{SECRET_PH}\"}}");
    let item_done = sse(
        Some("response.output_item.done"),
        json!({ "type": "response.output_item.done", "output_index": 1,
                "item": { "type": "function_call", "arguments": args } }),
    );
    let text_done = sse(
        Some("response.output_text.done"),
        json!({ "type": "response.output_text.done", "output_index": 0, "text": text }),
    );
    let part_done = sse(
        Some("response.content_part.done"),
        json!({ "type": "response.content_part.done", "output_index": 0,
                "part": { "type": "output_text", "text": text } }),
    );
    let args_done = sse(
        Some("response.function_call_arguments.done"),
        json!({ "type": "response.function_call_arguments.done", "output_index": 1,
                "arguments": args }),
    );
    let completed = sse(
        Some("response.completed"),
        json!({ "type": "response.completed", "response": { "output": [
            { "type": "message", "content": [{ "type": "output_text", "text": text }] },
            { "type": "function_call", "arguments": args }] } }),
    );
    let out = run(
        &mut restorer,
        vec![
            delta(format, Kind::Text, 0, "<RTX_EMAIL_1> and <RTX_CA"),
            delta(format, Kind::Text, 0, "RD_1_4321>"),
            delta(format, Kind::Tool, 1, &args),
            text_done,
            part_done,
            args_done,
            item_done,
            completed,
        ],
    );
    let last = parse(out.last().expect("frames")).expect("json");
    same(
        last.pointer("/response/output/0/content/0/text"),
        Some(&json!(format!("{EMAIL} and {CARD}"))),
        "payload still restored",
    );
    same(
        restorer.stats(),
        stats_of(3, 0, 0),
        "each value counted once",
    );
}
