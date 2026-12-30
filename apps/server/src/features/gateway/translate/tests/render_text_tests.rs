use serde_json::{Value, json};

use super::super::*;

const ALL_FORMATS: [FormatLabel; 3] = [
    FormatLabel::OpenAi,
    FormatLabel::Claude,
    FormatLabel::OpenAiResponses,
];

fn message(role: &str, content: &str, call: Option<&str>) -> NormalizedMessage {
    NormalizedMessage {
        role: role.to_owned(),
        content: ContentPart::from_text(content.to_owned()),
        reasoning_content: None,
        tool_calls: Vec::new(),
        tool_call_id: call.map(str::to_owned),
    }
}

fn request(messages: Vec<NormalizedMessage>) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".to_owned(),
        system: None,
        messages,
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

fn first_message(rendered: &Value, to: FormatLabel) -> Value {
    let key = if to == FormatLabel::OpenAiResponses {
        "input"
    } else {
        "messages"
    };
    rendered[key][0].clone()
}

#[test]
fn text_only_message_renders_identical_string() {
    let req = request(vec![message("user", "hello there", None)]);
    for to in ALL_FORMATS {
        let rendered = render_request(to, &req);
        assert_eq!(
            first_message(&rendered, to),
            json!({ "role": "user", "content": "hello there" }),
            "{to:?}"
        );
    }
}

#[test]
fn text_only_tool_message_renders_identical_string() {
    let req = request(vec![message("tool", "sunny", Some("call_1"))]);
    let openai = render_request(FormatLabel::OpenAi, &req);
    assert_eq!(
        openai["messages"][0],
        json!({ "role": "tool", "content": "sunny", "tool_call_id": "call_1" })
    );
    let claude = render_request(FormatLabel::Claude, &req);
    assert_eq!(
        claude["messages"][0],
        json!({
            "role": "user",
            "content": [{ "type": "tool_result", "tool_use_id": "call_1", "content": "sunny" }]
        })
    );
    let responses = render_request(FormatLabel::OpenAiResponses, &req);
    assert_eq!(
        responses["input"][0],
        json!({ "type": "function_call_output", "call_id": "call_1", "output": "sunny" })
    );
}

#[test]
fn empty_content_renders_empty_string() {
    let req = request(vec![message("user", "", None)]);
    assert!(req.messages[0].content.is_empty());
    for to in ALL_FORMATS {
        let rendered = render_request(to, &req);
        assert_eq!(
            first_message(&rendered, to),
            json!({ "role": "user", "content": "" }),
            "{to:?}"
        );
    }
}

#[test]
fn message_text_joins_text_parts_and_has_no_images() {
    let mut msg = message("user", "", None);
    msg.content = vec![
        ContentPart::Text("a".to_owned()),
        ContentPart::Text("b".to_owned()),
    ];
    assert_eq!(msg.text(), "ab");
    assert!(!msg.has_images());
}
