use super::*;

#[tokio::test]
async fn sse_parser_handles_split_chunks_done_sentinel_and_forced_json_aggregation() {
    let mut parser = SseLineParser::new();
    let part1 = b"event: message\r\ndata: {\"id\":\"chat-1\",\"model\":\"gpt-4o\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"hi \xF0\x9F";
    let part2 = b"\x9A\x80\"}}]}\r\n\r\n";
    let part3 = b": keepalive comment\n\ndata: {\"id\":\"chat-1\",\"model\":\"gpt-4o\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"!\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2,\"total_tokens\":7}}\n\ndata: [DONE]\n\n";

    let mut frames = parser.feed(part1).unwrap();
    assert!(frames.is_empty());
    frames.extend(parser.feed(part2).unwrap());
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].event.as_deref(), Some("message"));

    let rest = parser.feed(part3).unwrap();
    frames.extend(rest);
    frames.extend(parser.finish().unwrap());

    assert_eq!(frames.len(), 3);
    assert!(frames[2].is_done());

    let aggregated = aggregate_openai_sse_to_json(&frames).unwrap();
    assert_eq!(aggregated["id"], "chat-1");
    assert_eq!(aggregated["model"], "gpt-4o");
    assert_eq!(aggregated["choices"][0]["message"]["role"], "assistant");
    assert_eq!(aggregated["choices"][0]["message"]["content"], "hi 🚀!");
    assert_eq!(aggregated["choices"][0]["finish_reason"], "stop");
    assert_eq!(aggregated["usage"]["total_tokens"], 7);
}

#[test]
fn sse_parser_rejects_invalid_utf8_and_incomplete_trailing_sequence() {
    let mut bad = SseLineParser::new();
    assert_eq!(bad.feed(b"data: \xFF\n\n"), Err(StreamError::InvalidUtf8));

    let mut incomplete = SseLineParser::new();
    assert!(incomplete.feed(b"data: \xF0\x9F").unwrap().is_empty());
    assert_eq!(incomplete.finish(), Err(StreamError::InvalidUtf8));
}

#[test]
fn sse_parser_rejects_a_line_without_newline_above_the_event_limit() {
    let mut parser = SseLineParser::with_max_event_bytes(64);
    assert!(parser.feed(&[b'a'; 64]).unwrap().is_empty());
    assert_eq!(parser.feed(b"a"), Err(StreamError::EventTooLarge));
}

#[test]
fn sse_parser_counts_all_data_lines_of_one_event_together() {
    let mut parser = SseLineParser::with_max_event_bytes(64);
    let line = b"data: 0123456789012345678\n";
    assert!(parser.feed(line).unwrap().is_empty());
    assert!(parser.feed(line).unwrap().is_empty());
    assert_eq!(parser.feed(line), Err(StreamError::EventTooLarge));
}

#[test]
fn sse_parser_counts_empty_data_lines() {
    let mut parser = SseLineParser::with_max_event_bytes(64);
    assert_eq!(
        parser.feed("data:\n".repeat(65).as_bytes()),
        Err(StreamError::EventTooLarge)
    );
}

#[test]
fn sse_parser_counts_event_and_id_fields_and_pending_utf8() {
    let mut parser = SseLineParser::with_max_event_bytes(32);
    let fields = b"event: 0123456789\nid: 0123456789\n";
    assert!(parser.feed(fields).unwrap().is_empty());
    assert_eq!(
        parser.feed(b"data: 0123456789"),
        Err(StreamError::EventTooLarge)
    );

    let mut split = SseLineParser::with_max_event_bytes(8);
    assert_eq!(
        split.feed(b"data: aa\xF0\x9F"),
        Err(StreamError::EventTooLarge)
    );
}

#[test]
fn sse_parser_accepts_one_large_chunk_of_small_events() {
    let mut parser = SseLineParser::with_max_event_bytes(16);
    let chunk = "data: hi\n\n".repeat(1000);
    let frames = parser.feed(chunk.as_bytes()).unwrap();
    assert_eq!(frames.len(), 1000);
    assert!(frames.iter().all(|frame| frame.data == "hi"));
}

#[test]
fn sse_parser_joins_data_lines_including_empty_ones() {
    let mut parser = SseLineParser::new();
    let frames = parser.feed(b"data:\ndata: a\ndata:\n\ndata:\n\n").unwrap();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].data, "\na\n");
    assert_eq!(frames[1].data, "");
}
