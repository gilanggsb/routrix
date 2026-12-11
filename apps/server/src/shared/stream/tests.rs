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
