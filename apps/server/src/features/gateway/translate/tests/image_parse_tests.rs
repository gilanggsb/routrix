use serde_json::{Value, json};

use super::super::*;

const PNG: &str = "iVBORw0KGgo=";

fn parse(from: FormatLabel, body: Value) -> Result<NormalizedChatRequest, TranslationError> {
    parse_request(from, &body)
}

fn chat(messages: Value) -> Value {
    json!({ "model": "m", "messages": messages })
}

fn responses(input: Value) -> Value {
    json!({ "model": "m", "input": input })
}

fn png_part(detail: Option<&str>) -> ContentPart {
    ContentPart::Image(ImagePart {
        source: ImageSource::Base64 {
            media_type: "image/png".to_owned(),
            data: PNG.to_owned(),
        },
        detail: detail.map(str::to_owned),
    })
}

fn url_part(url: &str) -> ContentPart {
    ContentPart::Image(ImagePart {
        source: ImageSource::Url(url.to_owned()),
        detail: None,
    })
}

fn text(value: &str) -> ContentPart {
    ContentPart::Text(value.to_owned())
}

#[test]
fn chat_data_uri_image_parsed() {
    let body = chat(json!([{ "role": "user", "content": [
        { "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{PNG}"), "detail": "high" } }
    ] }]));
    let req = parse(FormatLabel::OpenAi, body).unwrap();
    assert_eq!(req.messages[0].content, vec![png_part(Some("high"))]);
}

#[test]
fn chat_https_url_image_parsed() {
    let body = chat(json!([{ "role": "user", "content": [
        { "type": "image_url", "image_url": { "url": "https://example.com/a.png" } }
    ] }]));
    let req = parse(FormatLabel::OpenAi, body).unwrap();
    assert_eq!(
        req.messages[0].content,
        vec![url_part("https://example.com/a.png")]
    );
}

#[test]
fn responses_input_image_parsed() {
    let body = responses(json!([{ "role": "user", "content": [
        { "type": "input_text", "text": "what is this" },
        { "type": "input_image", "image_url": format!("data:image/png;base64,{PNG}"), "detail": "low" }
    ] }]));
    let req = parse(FormatLabel::OpenAiResponses, body).unwrap();
    assert_eq!(
        req.messages[0].content,
        vec![text("what is this"), png_part(Some("low"))]
    );
}

#[test]
fn mixed_text_image_order_kept() {
    let body = chat(json!([{ "role": "user", "content": [
        { "type": "text", "text": "a" },
        { "type": "image_url", "image_url": { "url": "https://x/1.png" } },
        { "type": "text", "text": "b" },
        { "type": "image_url", "image_url": { "url": "https://x/2.png" } }
    ] }]));
    let req = parse(FormatLabel::OpenAi, body).unwrap();
    assert_eq!(
        req.messages[0].content,
        vec![
            text("a"),
            url_part("https://x/1.png"),
            text("b"),
            url_part("https://x/2.png")
        ]
    );
}

#[test]
fn image_only_message_kept() {
    let body = chat(json!([{ "role": "user", "content": [
        { "type": "image_url", "image_url": { "url": "https://x/1.png" } }
    ] }]));
    let req = parse(FormatLabel::OpenAi, body).unwrap();
    assert_eq!(req.messages.len(), 1);
    assert!(req.messages[0].has_images());
    assert_eq!(req.messages[0].text(), "");
}

#[test]
fn tool_message_image_kept() {
    let body = chat(json!([
        { "role": "user", "content": "go" },
        { "role": "tool", "tool_call_id": "call_1", "content": [
            { "type": "text", "text": "shot" },
            { "type": "image_url", "image_url": { "url": "https://x/1.png" } }
        ] }
    ]));
    let req = parse(FormatLabel::OpenAi, body).unwrap();
    let tool = &req.messages[1];
    assert_eq!(tool.role, "tool");
    assert_eq!(tool.tool_call_id.as_deref(), Some("call_1"));
    assert_eq!(
        tool.content,
        vec![text("shot"), url_part("https://x/1.png")]
    );
}

#[test]
fn assistant_message_image_kept() {
    let body = chat(json!([{ "role": "assistant", "content": [
        { "type": "image_url", "image_url": { "url": "https://x/1.png" } }
    ] }]));
    let req = parse(FormatLabel::OpenAi, body).unwrap();
    assert_eq!(req.messages[0].content, vec![url_part("https://x/1.png")]);
}

#[test]
fn function_call_output_image_kept() {
    let body = responses(json!([
        { "type": "function_call_output", "call_id": "call_9", "output": [
            { "type": "input_text", "text": "shot" },
            { "type": "input_image", "image_url": "https://x/1.png" }
        ] }
    ]));
    let req = parse(FormatLabel::OpenAiResponses, body).unwrap();
    let tool = &req.messages[0];
    assert_eq!(tool.role, "tool");
    assert_eq!(tool.tool_call_id.as_deref(), Some("call_9"));
    assert_eq!(
        tool.content,
        vec![text("shot"), url_part("https://x/1.png")]
    );
}

#[test]
fn detail_absent_is_none() {
    let body = chat(json!([{ "role": "user", "content": [
        { "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{PNG}") } }
    ] }]));
    let req = parse(FormatLabel::OpenAi, body).unwrap();
    assert_eq!(req.messages[0].content, vec![png_part(None)]);
}

#[test]
fn text_only_array_still_joins_into_one_text_part() {
    let body = chat(json!([{ "role": "user", "content": [
        { "type": "text", "text": "a" }, "b", { "type": "text", "text": "c" }
    ] }]));
    let req = parse(FormatLabel::OpenAi, body).unwrap();
    assert_eq!(req.messages[0].content, vec![text("abc")]);
}

#[test]
fn malformed_data_uri_rejected() {
    for url in [
        "data:image/png,rawbytes",
        "data:;base64,AAAA",
        "data:image/png;base64,",
    ] {
        let chat_body = chat(json!([{ "role": "user", "content": [
            { "type": "image_url", "image_url": { "url": url } }
        ] }]));
        assert_eq!(
            parse(FormatLabel::OpenAi, chat_body),
            Err(TranslationError::InvalidPayload),
            "{url}"
        );
        let responses_body = responses(json!([{ "role": "user", "content": [
            { "type": "input_image", "image_url": url }
        ] }]));
        assert_eq!(
            parse(FormatLabel::OpenAiResponses, responses_body),
            Err(TranslationError::InvalidPayload),
            "{url}"
        );
    }
}

#[test]
fn missing_image_url_rejected() {
    let chat_body = chat(json!([{ "role": "user", "content": [
        { "type": "image_url", "image_url": {} }
    ] }]));
    assert_eq!(
        parse(FormatLabel::OpenAi, chat_body),
        Err(TranslationError::InvalidPayload)
    );
    let responses_body = responses(
        json!([{ "type": "function_call_output", "call_id": "c", "output": [
        { "type": "input_image", "file_id": "file_1" }
    ] }]),
    );
    assert_eq!(
        parse(FormatLabel::OpenAiResponses, responses_body),
        Err(TranslationError::InvalidPayload)
    );
}

#[test]
fn unknown_part_type_is_dropped_and_known_parts_stay() {
    let body = chat(json!([{ "role": "user", "content": [
        { "type": "text", "text": "a" },
        { "type": "input_audio", "input_audio": { "data": "SECRETAUDIO" } }
    ] }]));
    let req = parse(FormatLabel::OpenAi, body).unwrap();
    assert_eq!(req.messages[0].content, vec![text("a")]);
}
