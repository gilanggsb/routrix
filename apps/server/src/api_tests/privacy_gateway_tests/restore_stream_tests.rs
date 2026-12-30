//! Streaming restore matrix, held tail, tiny TCP chunks.

use super::provider_streams::*;
use super::request_fixtures::*;
use super::stream_fixtures::*;
use super::*;

#[tokio::test]
async fn stream_restore_matrix() {
    let formats = ["openai", "claude", "openai-responses"];
    let mut key_byte = 130u8;
    for client in formats {
        for provider in formats {
            key_byte += 1;
            let case = format!("{client} client, {provider} provider");
            let f = provider_fixture(
                &format!("privacy-stream-{client}-{provider}"),
                key_byte,
                provider,
                provider_stream(provider, true),
            )
            .await;
            let model = format!("{provider}/gpt-primary");
            let reply =
                send_client_stream(&f.router, client, &model, &format!("mail {EMAIL}")).await;
            assert_eq!(reply.status, StatusCode::OK, "{case}");
            assert!(!upstream_body(&f).contains(EMAIL), "{case}");
            assert!(!reply.body.contains("RTX_"), "{case}: placeholder left");

            let (text, args) = streamed_text_and_args(client, &reply.body);
            assert!(text == format!("mail {EMAIL} done"), "{case}: text differs");
            let args: Value = serde_json::from_str(&args)
                .unwrap_or_else(|_| panic!("{case}: tool arguments are not valid JSON"));
            assert!(args["to"].as_str() == Some(EMAIL), "{case}: tool arguments");
            if client == "openai-responses" {
                assert_responses_full_text_events(&case, &reply.body, provider != client);
            }

            assert_privacy_comment(&case, client, &reply.body);

            // Headers went out before the first frame: only `redacted` is known there.
            let header = reply.header.as_deref().unwrap_or_default();
            assert!(header.starts_with("redacted=1;"), "{case}");
            let rows = wait_for_rows(&f).await;
            let restore = &rows[0].1["privacy"]["restore"];
            assert!(
                restore["restored"].as_u64().unwrap() >= 2,
                "{case}: restored"
            );
            assert_eq!(restore["unresolved"], 0, "{case}");
            assert_eq!(restore["unparsedFrames"], 0, "{case}");
            assert_eq!(usage_tokens(&f.db).await, (3, 7), "{case}: usage");
            assert!(!db_contains_planted(&f.db).await, "{case}");
            assert!(!console_contains_planted(), "{case}");
            finish(f).await;
        }
    }
}

#[tokio::test]
async fn usage_counts_unchanged_with_restore() {
    let mut tokens = Vec::new();
    for (name, key_byte, policy) in [
        ("privacy-stream-usage-redact", 150u8, Some(redact_all())),
        ("privacy-stream-usage-off", 151u8, None),
    ] {
        let f = fixture(name, key_byte, policy, provider_stream("openai", true)).await;
        let reply =
            send_client_stream(&f.router, "openai", "openai/gpt-primary", &user_text()).await;
        assert_eq!(reply.status, StatusCode::OK);
        wait_for_rows(&f).await;
        tokens.push(usage_tokens(&f.db).await);
        finish(f).await;
    }
    assert_eq!(tokens[0], (3, 7));
    assert_eq!(tokens[0], tokens[1]);
}

#[tokio::test]
async fn stream_without_done_releases_the_held_tail() {
    // The upstream cuts off in the middle of a possible placeholder and sends no `[DONE]`.
    let payload = "data: {\"id\":\"t\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"mail <RTX_EMAIL_1> and <RTX_EM\"}}]}\n\n";
    let f = fixture(
        "privacy-stream-no-done",
        152,
        Some(redact_all()),
        sse_payload_wire(payload),
    )
    .await;
    let reply = send_client_stream(
        &f.router,
        "openai",
        "openai/gpt-primary",
        &format!("mail {EMAIL}"),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    let (text, _) = streamed_text_and_args("openai", &reply.body);
    assert!(text == format!("mail {EMAIL} and <RTX_EM"), "text differs");
    finish(f).await;
}

#[tokio::test]
async fn escaped_angle_brackets_in_tool_args_are_restored() {
    // Some providers write `\u003c` for `<` inside the JSON text of tool arguments.
    let chunk = |args: &str| {
        json!({"id":"t","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function",
            "function":{"name":"send","arguments":args}}]}}]})
    };
    let payload = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        chunk("{\"to\":\"\\u003cRTX_EM"),
        chunk("AIL_1\\u003e\"}")
    );
    let f = fixture(
        "privacy-stream-escape",
        153,
        Some(redact_all()),
        sse_payload_wire(&payload),
    )
    .await;
    let reply = send_client_stream(
        &f.router,
        "openai",
        "openai/gpt-primary",
        &format!("mail {EMAIL}"),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!reply.body.contains("RTX_"));
    let (_, args) = streamed_text_and_args("openai", &reply.body);
    let args: Value = serde_json::from_str(&args).expect("tool arguments are valid JSON");
    assert!(args["to"].as_str() == Some(EMAIL));
    finish(f).await;
}

#[tokio::test]
async fn non_sse_upstream_is_restored_when_the_client_streams() {
    let f = provider_fixture(
        "privacy-stream-fake",
        154,
        "openai",
        json_wire(&provider_answer("openai").to_string()),
    )
    .await;
    let reply = send_client_stream(
        &f.router,
        "openai",
        "openai/gpt-primary",
        &format!("mail {EMAIL}"),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!reply.body.contains("RTX_"));
    let (text, args) = streamed_text_and_args("openai", &reply.body);
    assert!(text == format!("mail {EMAIL} done"), "text differs");
    let args: Value = serde_json::from_str(&args).expect("tool arguments are valid JSON");
    assert!(args["to"].as_str() == Some(EMAIL));
    finish(f).await;
}

/// Every table and the console, after streams of all formats, hold no planted value. The
/// matrix test scans after each case; this one adds the text-heavy planted set.
#[tokio::test]
async fn db_and_logs_hold_no_planted_value() {
    let f = fixture(
        "privacy-stream-scan",
        155,
        Some(redact_all()),
        provider_stream("openai", true),
    )
    .await;
    let reply = send_client_stream(&f.router, "openai", "openai/gpt-primary", &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!upstream_body(&f).contains(NIK));
    wait_for_rows(&f).await;
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

/// Like `spawn_http_script_server`, but writes the answer in tiny TCP chunks so the SSE
/// parser sees `data:` lines and placeholders cut at arbitrary bytes.
async fn spawn_chunked_server(
    response: String,
    chunk: usize,
) -> (
    u16,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    tokio::task::JoinHandle<()>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&captured);
    let handle = tokio::spawn(async move {
        let Ok((mut socket, _)) = listener.accept().await else {
            return;
        };
        let mut buf = [0u8; 4096];
        let n = socket.read(&mut buf).await.unwrap_or(0);
        seen.lock()
            .unwrap()
            .push(String::from_utf8_lossy(&buf[..n]).to_string());
        let _ = socket.set_nodelay(true);
        for part in response.as_bytes().chunks(chunk) {
            if socket.write_all(part).await.is_err() {
                return;
            }
            let _ = socket.flush().await;
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        let _ = socket.shutdown().await;
    });
    (port, captured, handle)
}

#[tokio::test]
async fn stream_restore_survives_tiny_tcp_chunks() {
    for (key_byte, chunk) in [(160u8, 1usize), (161, 3), (162, 7)] {
        let (port, hits, server) =
            spawn_chunked_server(provider_stream("openai", true), chunk).await;
        let (root, db, keys, router) = setup_outbound_db_router(
            &format!("privacy-stream-tcp-{chunk}"),
            key_byte,
            1_765_325_000,
            "127.0.0.1:4315",
            vec![localhost_entry("rl.example")],
            vec![port],
        )
        .await;
        seed_provider(&db, keys.as_ref(), port, "openai").await;
        set_policy(&db, redact_all()).await;
        let f = Fixture {
            root,
            db,
            router,
            hits,
            server,
        };
        let reply = send_client_stream(
            &f.router,
            "openai",
            "openai/gpt-primary",
            &format!("mail {EMAIL}"),
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "chunk {chunk}");
        assert!(
            !reply.body.contains("RTX_"),
            "chunk {chunk}: placeholder left"
        );
        let (text, args) = streamed_text_and_args("openai", &reply.body);
        assert!(
            text == format!("mail {EMAIL} done"),
            "chunk {chunk}: text differs"
        );
        let args: Value = serde_json::from_str(&args)
            .unwrap_or_else(|_| panic!("chunk {chunk}: tool arguments are not valid JSON"));
        assert!(
            args["to"].as_str() == Some(EMAIL),
            "chunk {chunk}: tool arguments"
        );
        wait_for_rows(&f).await;
        assert_eq!(usage_tokens(&f.db).await, (3, 7), "chunk {chunk}: usage");
        assert!(!db_contains_planted(&f.db).await, "chunk {chunk}");
        finish(f).await;
    }
}
