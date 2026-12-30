use serde_json::{Value, json};

use super::super::*;

const PNG: &str = "iVBORw0KGgo=";
const JPG: &str = "/9j/4AAQSkZJRg==";
const URL: &str = "https://example.com/a.webp";

const FORMATS: [FormatLabel; 3] = [
    FormatLabel::OpenAi,
    FormatLabel::Claude,
    FormatLabel::OpenAiResponses,
];

fn data_uri(media_type: &str, data: &str) -> String {
    format!("data:{media_type};base64,{data}")
}

/// One user turn: text, base64 png, text, https url, base64 jpeg.
fn input_body(from: FormatLabel) -> Value {
    match from {
        FormatLabel::OpenAi => json!({ "model": "m", "messages": [{ "role": "user", "content": [
            { "type": "text", "text": "look" },
            { "type": "image_url", "image_url": { "url": data_uri("image/png", PNG) } },
            { "type": "text", "text": "and" },
            { "type": "image_url", "image_url": { "url": URL } },
            { "type": "image_url", "image_url": { "url": data_uri("image/jpeg", JPG) } },
        ] }] }),
        FormatLabel::OpenAiResponses => {
            json!({ "model": "m", "input": [{ "role": "user", "content": [
            { "type": "input_text", "text": "look" },
            { "type": "input_image", "image_url": data_uri("image/png", PNG) },
            { "type": "input_text", "text": "and" },
            { "type": "input_image", "image_url": URL },
            { "type": "input_image", "image_url": data_uri("image/jpeg", JPG) },
        ] }] })
        }
        FormatLabel::Claude => {
            json!({ "model": "m", "max_tokens": 10, "messages": [{ "role": "user", "content": [
            { "type": "text", "text": "look" },
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": PNG } },
            { "type": "text", "text": "and" },
            { "type": "image", "source": { "type": "url", "url": URL } },
            { "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": JPG } },
        ] }] })
        }
    }
}

fn flat(kind: &str, media_type: &str, data: &str) -> String {
    format!("{kind}|{media_type}|{data}")
}

fn from_uri(uri: &str) -> String {
    match uri
        .strip_prefix("data:")
        .and_then(|r| r.split_once(";base64,"))
    {
        Some((media_type, data)) => flat("B", media_type, data),
        None => flat("U", "", uri),
    }
}

/// The first rendered message's content, flattened to `T|..` / `B|mt|data` / `U||url`.
fn first_message_blocks(to: FormatLabel, out: &Value) -> Vec<String> {
    let content = match to {
        FormatLabel::OpenAiResponses => &out["input"][0]["content"],
        _ => &out["messages"][0]["content"],
    };
    content
        .as_array()
        .expect("content is an array")
        .iter()
        .map(|block| match block["type"].as_str().unwrap() {
            "text" | "input_text" => flat("T", "", block["text"].as_str().unwrap()),
            "image_url" => from_uri(block["image_url"]["url"].as_str().unwrap()),
            "input_image" => from_uri(block["image_url"].as_str().unwrap()),
            "image" => match block["source"]["type"].as_str().unwrap() {
                "base64" => flat(
                    "B",
                    block["source"]["media_type"].as_str().unwrap(),
                    block["source"]["data"].as_str().unwrap(),
                ),
                _ => flat("U", "", block["source"]["url"].as_str().unwrap()),
            },
            other => panic!("unexpected block type {other}"),
        })
        .collect()
}

#[test]
fn image_matrix_3x3_keeps_bytes_media_type_order() {
    let expected = vec![
        flat("T", "", "look"),
        flat("B", "image/png", PNG),
        flat("T", "", "and"),
        flat("U", "", URL),
        flat("B", "image/jpeg", JPG),
    ];
    for from in FORMATS {
        for to in FORMATS {
            let out = translate_request(from, to, &input_body(from)).unwrap();
            assert_eq!(
                first_message_blocks(to, &out),
                expected,
                "from {from:?} to {to:?}"
            );
        }
    }
}

#[test]
fn detail_survives_chat_and_responses_targets() {
    let body = json!({ "model": "m", "messages": [{ "role": "user", "content": [
        { "type": "image_url", "image_url": { "url": URL, "detail": "high" } }
    ] }] });
    let chat = translate_request(FormatLabel::OpenAi, FormatLabel::OpenAi, &body).unwrap();
    assert_eq!(
        chat["messages"][0]["content"][0]["image_url"]["detail"],
        "high"
    );
    let resp = translate_request(FormatLabel::OpenAi, FormatLabel::OpenAiResponses, &body).unwrap();
    assert_eq!(resp["input"][0]["content"][0]["detail"], "high");
}

fn image(source: ImageSource) -> ContentPart {
    ContentPart::Image(ImagePart {
        source,
        detail: None,
    })
}

fn png() -> ContentPart {
    image(ImageSource::Base64 {
        media_type: "image/png".to_owned(),
        data: PNG.to_owned(),
    })
}

fn url() -> ContentPart {
    image(ImageSource::Url(URL.to_owned()))
}

fn msg(role: &str, content: Vec<ContentPart>) -> NormalizedMessage {
    NormalizedMessage {
        role: role.to_owned(),
        content,
        reasoning_content: None,
        tool_calls: Vec::new(),
        tool_call_id: None,
    }
}

fn tool_msg(id: &str, content: Vec<ContentPart>) -> NormalizedMessage {
    NormalizedMessage {
        tool_call_id: Some(id.to_owned()),
        ..msg("tool", content)
    }
}

fn call(id: &str) -> NormalizedToolCall {
    NormalizedToolCall {
        id: id.to_owned(),
        name: "read".to_owned(),
        arguments: "{}".to_owned(),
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

fn text(value: &str) -> ContentPart {
    ContentPart::Text(value.to_owned())
}

fn chat_png() -> Value {
    json!({ "type": "image_url", "image_url": { "url": data_uri("image/png", PNG) } })
}

fn chat_url() -> Value {
    json!({ "type": "image_url", "image_url": { "url": URL } })
}

#[test]
fn chat_tool_images_move_to_user_after_tool_block() {
    let mut assistant = msg("assistant", vec![text("calling")]);
    assistant.tool_calls = vec![call("a"), call("b")];
    let req = request(vec![
        assistant,
        tool_msg("a", vec![text("ra"), png()]),
        tool_msg("b", vec![text("rb"), url()]),
        msg("user", vec![text("next")]),
    ]);
    let out = render_request(FormatLabel::OpenAi, &req);
    let messages = out["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 5);
    assert_eq!(messages[1]["content"], "ra");
    assert_eq!(messages[1]["tool_call_id"], "a");
    assert_eq!(messages[2]["content"], "rb");
    assert_eq!(
        messages[3],
        json!({ "role": "user", "content": [
            { "type": "text", "text": "[image from tool call a]" },
            chat_png(),
            { "type": "text", "text": "[image from tool call b]" },
            chat_url(),
        ] })
    );
    assert_eq!(messages[4], json!({ "role": "user", "content": "next" }));
}

#[test]
fn chat_tool_images_at_end_of_request_still_flush() {
    let req = request(vec![tool_msg("a", vec![png()])]);
    let out = render_request(FormatLabel::OpenAi, &req);
    let messages = out["messages"].as_array().unwrap();
    assert_eq!(messages[0]["content"], "");
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[1]["content"][1], chat_png());
}

#[test]
fn assistant_image_moved_to_user() {
    let req = request(vec![
        msg("user", vec![text("hi")]),
        msg("assistant", vec![text("here"), png()]),
        msg("user", vec![text("next")]),
    ]);

    let chat = render_request(FormatLabel::OpenAi, &req);
    assert_eq!(
        chat["messages"][1],
        json!({ "role": "assistant", "content": "here" })
    );
    assert_eq!(
        chat["messages"][2],
        json!({ "role": "user", "content": [
            { "type": "text", "text": "[image from assistant turn]" },
            chat_png(),
        ] })
    );
    assert_eq!(chat["messages"][3]["content"], "next");

    let resp = render_request(FormatLabel::OpenAiResponses, &req);
    assert_eq!(
        resp["input"][1],
        json!({ "role": "assistant", "content": "here" })
    );
    assert_eq!(
        resp["input"][2],
        json!({ "role": "user", "content": [
            { "type": "input_text", "text": "[image from assistant turn]" },
            { "type": "input_image", "image_url": data_uri("image/png", PNG) },
        ] })
    );
    assert_eq!(resp["input"][3]["content"], "next");
}

#[test]
fn claude_assistant_image_merges_into_next_user_turn() {
    let req = request(vec![
        msg("user", vec![text("hi")]),
        msg("assistant", vec![text("here"), png()]),
        msg("user", vec![text("next")]),
    ]);
    let out = render_request(FormatLabel::Claude, &req);
    let messages = out["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3, "no extra user turn");
    assert_eq!(
        messages[1],
        json!({ "role": "assistant", "content": "here" })
    );
    assert_eq!(
        messages[2]["content"],
        json!([
            { "type": "text", "text": "[image from assistant turn]" },
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": PNG } },
            { "type": "text", "text": "next" },
        ])
    );
}

#[test]
fn claude_assistant_image_at_end_adds_user_turn() {
    let req = request(vec![msg("assistant", vec![png()])]);
    let out = render_request(FormatLabel::Claude, &req);
    let messages = out["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[1]["content"][1]["type"], "image");
}

#[test]
fn claude_moved_image_stays_after_tool_result() {
    let mut assistant = msg("assistant", vec![png()]);
    assistant.tool_calls = vec![call("a")];
    let req = request(vec![assistant, tool_msg("a", vec![text("done")])]);
    let out = render_request(FormatLabel::Claude, &req);
    let content = out["messages"][1]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "tool_result");
    assert_eq!(content[1]["text"], "[image from assistant turn]");
    assert_eq!(content[2]["type"], "image");
}

#[test]
fn claude_and_responses_keep_tool_images_inline() {
    let req = request(vec![tool_msg("a", vec![text("shot"), png()])]);

    let claude = render_request(FormatLabel::Claude, &req);
    assert_eq!(claude["messages"].as_array().unwrap().len(), 1);
    assert_eq!(
        claude["messages"][0]["content"][0]["content"],
        json!([
            { "type": "text", "text": "shot" },
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": PNG } },
        ])
    );

    let resp = render_request(FormatLabel::OpenAiResponses, &req);
    assert_eq!(resp["input"].as_array().unwrap().len(), 1);
    assert_eq!(
        resp["input"][0]["output"],
        json!([
            { "type": "input_text", "text": "shot" },
            { "type": "input_image", "image_url": data_uri("image/png", PNG) },
        ])
    );
}

#[test]
fn text_only_matrix_unchanged() {
    let mut assistant = msg("assistant", vec![text("calling")]);
    assistant.tool_calls = vec![call("a")];
    let req = request(vec![
        msg("user", vec![text("hi")]),
        assistant,
        tool_msg("a", vec![text("result")]),
        msg("assistant", Vec::new()),
    ]);

    let chat = render_request(FormatLabel::OpenAi, &req);
    assert_eq!(
        chat["messages"],
        json!([
            { "role": "user", "content": "hi" },
            { "role": "assistant", "content": "calling", "tool_calls": [
                { "id": "a", "type": "function", "function": { "name": "read", "arguments": "{}" } }
            ] },
            { "role": "tool", "content": "result", "tool_call_id": "a" },
            { "role": "assistant", "content": "" },
        ])
    );

    let claude = render_request(FormatLabel::Claude, &req);
    assert_eq!(
        claude["messages"],
        json!([
            { "role": "user", "content": "hi" },
            { "role": "assistant", "content": [
                { "type": "text", "text": "calling" },
                { "type": "tool_use", "id": "a", "name": "read", "input": {} },
            ] },
            { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "a", "content": "result" }
            ] },
            { "role": "assistant", "content": "" },
        ])
    );

    let resp = render_request(FormatLabel::OpenAiResponses, &req);
    assert_eq!(
        resp["input"],
        json!([
            { "role": "user", "content": "hi" },
            { "role": "assistant", "content": "calling" },
            { "type": "function_call", "call_id": "a", "name": "read", "arguments": "{}" },
            { "type": "function_call_output", "call_id": "a", "output": "result" },
            { "role": "assistant", "content": "" },
        ])
    );
}

#[test]
fn image_only_assistant_gets_placeholder_text() {
    let req = request(vec![msg("assistant", vec![png()])]);
    let placeholder = "[image moved to next user turn]";

    let chat = render_request(FormatLabel::OpenAi, &req);
    assert_eq!(chat["messages"][0]["content"], placeholder);
    let claude = render_request(FormatLabel::Claude, &req);
    assert_eq!(claude["messages"][0]["content"], placeholder);
    let resp = render_request(FormatLabel::OpenAiResponses, &req);
    assert_eq!(resp["input"][0]["content"], placeholder);
}
