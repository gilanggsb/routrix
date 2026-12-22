//! Streaming client senders and assertions for the restore tests.

use super::request_fixtures::*;
use super::*;

/// Sends a streaming request to the endpoint of `client` format and reads the whole body.
pub(super) async fn send_client_stream(
    router: &Router,
    client: &str,
    model: &str,
    text: &str,
) -> Reply {
    let (uri, mut body) = match client {
        "claude" => (
            "/v1/messages",
            json!({"model": model, "max_tokens": 64, "messages": [{"role": "user", "content": text}]}),
        ),
        "openai-responses" => ("/v1/responses", json!({"model": model, "input": text})),
        _ => (
            "/v1/chat/completions",
            json!({"model": model, "messages": [{"role": "user", "content": text}]}),
        ),
    };
    body["stream"] = json!(true);
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(uri)
                .header(AUTHORIZATION, "Bearer sk-live-wire")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let header = response
        .headers()
        .get("x-routrix-privacy")
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    Reply {
        status,
        header,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

pub(super) fn sse_data_frames(body: &str) -> Vec<Value> {
    body.split("\n\n")
        .flat_map(|block| block.lines())
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|data| serde_json::from_str(data).ok())
        .collect()
}

/// Joins the text deltas and the tool argument deltas of a client format stream.
pub(super) fn streamed_text_and_args(client: &str, body: &str) -> (String, String) {
    let (mut text, mut args) = (String::new(), String::new());
    for frame in sse_data_frames(body) {
        let push = |target: &mut String, value: &Value| {
            if let Some(part) = value.as_str() {
                target.push_str(part);
            }
        };
        match client {
            "claude" => {
                push(&mut text, &frame["delta"]["text"]);
                push(&mut args, &frame["delta"]["partial_json"]);
            }
            "openai-responses" => match frame["type"].as_str() {
                Some("response.output_text.delta") => push(&mut text, &frame["delta"]),
                Some("response.function_call_arguments.delta") => push(&mut args, &frame["delta"]),
                _ => {}
            },
            _ => {
                let delta = &frame["choices"][0]["delta"];
                push(&mut text, &delta["content"]);
                push(&mut args, &delta["tool_calls"][0]["function"]["arguments"]);
            }
        }
    }
    (text, args)
}

/// A fixture whose provider has the given format and answers with `wire`.
pub(super) async fn provider_fixture(
    name: &str,
    key_byte: u8,
    provider: &str,
    wire: String,
) -> Fixture {
    let (port, hits, server) = spawn_http_script_server(vec![wire]).await;
    let (root, db, keys, router) = setup_outbound_db_router(
        name,
        key_byte,
        1_765_325_000,
        "127.0.0.1:4315",
        vec![localhost_entry("rl.example")],
        vec![port],
    )
    .await;
    seed_provider(&db, keys.as_ref(), port, provider).await;
    set_policy(&db, redact_all()).await;
    Fixture {
        root,
        db,
        router,
        hits,
        server,
    }
}

pub(super) async fn usage_tokens(db: &Database) -> (i64, i64) {
    let row = sqlx::query("SELECT promptTokens, completionTokens FROM usageHistory")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    (row.get("promptTokens"), row.get("completionTokens"))
}

/// The full-text events of a Responses stream carry the restored message and arguments,
/// because clients read the message from `output_item.done` or `response.completed`.
/// A Responses provider passes its own events through, so only a translated stream must have
/// all of them (`translated`).
pub(super) fn assert_responses_full_text_events(case: &str, body: &str, translated: bool) {
    let want = format!("mail {EMAIL} done");
    let mut seen = Vec::new();
    for frame in sse_data_frames(body) {
        let kind = frame["type"].as_str().unwrap_or_default().to_owned();
        let message_text = |item: &Value| {
            (item["type"] == "message")
                .then(|| item["content"][0]["text"].as_str().map(str::to_owned))
        };
        match kind.as_str() {
            "response.output_text.done" => {
                assert!(
                    frame["text"].as_str() == Some(want.as_str()),
                    "{case}: {kind}"
                );
            }
            "response.content_part.done" => {
                assert!(
                    frame["part"]["text"].as_str() == Some(want.as_str()),
                    "{case}: {kind}"
                );
            }
            "response.output_item.done" => {
                if let Some(text) = message_text(&frame["item"]) {
                    assert!(text.as_deref() == Some(want.as_str()), "{case}: {kind}");
                } else {
                    let args: Value =
                        serde_json::from_str(frame["item"]["arguments"].as_str().unwrap_or(""))
                            .unwrap_or_else(|_| panic!("{case}: item arguments are not JSON"));
                    assert!(
                        args["to"].as_str() == Some(EMAIL),
                        "{case}: {kind} arguments"
                    );
                }
            }
            "response.completed" => {
                let output = frame["response"]["output"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let texts: Vec<_> = output.iter().filter_map(message_text).collect();
                assert_eq!(texts.len(), 1, "{case}: completed message");
                assert!(
                    texts[0].as_deref() == Some(want.as_str()),
                    "{case}: completed text"
                );
                let calls: Vec<_> = output
                    .iter()
                    .filter(|i| i["type"] == "function_call")
                    .collect();
                assert_eq!(calls.len(), 1, "{case}: completed calls");
                let args: Value =
                    serde_json::from_str(calls[0]["arguments"].as_str().unwrap_or("")).unwrap();
                assert!(
                    args["to"].as_str() == Some(EMAIL),
                    "{case}: completed arguments"
                );
            }
            _ => {}
        }
        seen.push(kind);
    }
    if translated {
        for kind in [
            "response.output_text.done",
            "response.content_part.done",
            "response.output_item.done",
            "response.completed",
        ] {
            assert!(seen.iter().any(|k| k == kind), "{case}: no {kind}");
        }
    }
}

/// One `: x-routrix-privacy` comment, with the final counts, right before the final frame.
pub(super) fn assert_privacy_comment(case: &str, client: &str, body: &str) {
    const PREFIX: &str = ": x-routrix-privacy redacted=1;restored=";
    assert_eq!(body.matches(": x-routrix-privacy").count(), 1, "{case}");
    let start = body
        .find(PREFIX)
        .unwrap_or_else(|| panic!("{case}: no comment"));
    let end = start + body[start..].find("\n\n").expect("comment ends") + 2;
    assert!(
        body[start..end].ends_with(";unresolved=0\n\n"),
        "{case}: counts"
    );
    let restored: u64 = body[start + PREFIX.len()..end]
        .split(';')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{case}: restored count"));
    assert!(restored >= 2, "{case}: restored count too low");
    let final_frame = match client {
        "claude" => "event: message_stop\n",
        "openai-responses" => "event: response.completed\n",
        _ => "data: [DONE]\n",
    };
    assert!(
        body[end..].starts_with(final_frame),
        "{case}: comment is not right before the final frame"
    );
}
