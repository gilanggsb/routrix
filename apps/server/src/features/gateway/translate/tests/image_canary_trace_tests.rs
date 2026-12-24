use serde_json::{Value, json};

use super::super::{tool_schema_debug::format_request_trace, *};

const CANARY: &str = "CANARYb64TRACEq7Zx93KdPw";

/// A request with a tool, so the debug trace has something to print, and an image.
fn request_with_image() -> Value {
    json!({
        "model": "gpt-4o",
        "messages": [{ "role": "user", "content": [
            { "type": "text", "text": "look" },
            { "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{CANARY}") } }
        ] }],
        "tools": [{ "type": "function", "function": {
            "name": "subagent",
            "parameters": { "type": "object", "properties": { "path": { "type": "string" } } }
        } }]
    })
}

#[test]
fn image_base64_canary_not_in_debug_trace() {
    let inbound = request_with_image();
    let normalized = parse_request(FormatLabel::OpenAi, &inbound).unwrap();
    for to in [
        FormatLabel::OpenAi,
        FormatLabel::Claude,
        FormatLabel::OpenAiResponses,
    ] {
        let outbound = render_request(to, &normalized);
        assert!(
            outbound.to_string().contains(CANARY),
            "{to:?} lost the image"
        );
        let line = format_request_trace(
            true,
            FormatLabel::OpenAi,
            to,
            &inbound,
            &normalized,
            &outbound,
        )
        .expect("a request with tools is traced");
        assert!(!line.contains(CANARY), "{to:?}: {line}");
    }
}
