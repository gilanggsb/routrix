//! Non-stream restore of placeholders in provider answers.

use super::request_fixtures::*;
use super::*;

#[tokio::test]
async fn restores_text_and_tool_args_for_each_client_format() {
    let formats = ["openai", "claude", "openai-responses"];
    let mut key_byte = 100u8;
    for client in formats {
        for provider in formats {
            key_byte += 1;
            let name = format!("privacy-restore-{client}-{provider}");
            let wire = json_wire(&provider_answer(provider).to_string());
            let (port, hits, server) = spawn_http_script_server(vec![wire]).await;
            let (root, db, keys, router) = setup_outbound_db_router(
                &name,
                key_byte,
                1_765_325_000,
                "127.0.0.1:4315",
                vec![localhost_entry("rl.example")],
                vec![port],
            )
            .await;
            seed_provider(&db, keys.as_ref(), port, provider).await;
            set_policy(&db, redact_all()).await;
            let f = Fixture {
                root,
                db,
                router,
                hits,
                server,
            };

            let model = format!("{provider}/gpt-primary");
            let reply = send_client(&f.router, client, &model, &format!("mail {EMAIL}")).await;
            let case = format!("{client} client, {provider} provider");
            assert_eq!(reply.status, StatusCode::OK, "{case}");
            assert!(!upstream_body(&f).contains(EMAIL), "{case}");

            let body: Value = serde_json::from_str(&reply.body).expect("json body");
            assert!(!reply.body.contains("RTX_"), "{case}: placeholder left");
            assert_eq!(
                answer_text(client, &body),
                format!("mail {EMAIL} done"),
                "{case}"
            );
            assert_eq!(
                tool_arguments(client, &body)["to"].as_str() == Some(EMAIL),
                true,
                "{case}: tool arguments"
            );
            assert_eq!(
                reply.header.as_deref(),
                Some("redacted=1;restored=2;unresolved=0"),
                "{case}"
            );
            let rows = wait_for_rows(&f).await;
            assert_eq!(rows[0].1["privacy"]["restore"]["restored"], 2, "{case}");
            assert_eq!(rows[0].1["privacy"]["restore"]["restoreInvalid"], 0);
            assert!(!db_contains_planted(&f.db).await, "{case}");
            finish(f).await;
        }
    }
}

#[tokio::test]
async fn invented_and_lowercase_placeholders_are_counted_not_restored() {
    let answer = json!({"id":"t","object":"chat.completion","model":"gpt-primary",
        "choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant",
            "content":"<RTX_EMAIL_1> <RTX_EMAIL_9> <rtx_email_1>"}}],
        "usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}});
    let f = fixture(
        "privacy-restore-unresolved",
        120,
        Some(redact_all()),
        json_wire(&answer.to_string()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("mail {EMAIL}")).await;
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(
        body["choices"][0]["message"]["content"],
        format!("{EMAIL} <RTX_EMAIL_9> <rtx_email_1>")
    );
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=1;restored=1;unresolved=1")
    );
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["restore"]["nearMiss"], 1);
    finish(f).await;
}

#[tokio::test]
async fn log_only_response_is_not_touched_by_restore() {
    let f = fixture("privacy-restore-logonly", 121, None, json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=0;restored=0;unresolved=0")
    );
    let rows = details(&f.db).await;
    assert!(rows[0].1["privacy"].get("restore").is_none());
    finish(f).await;
}

#[tokio::test]
async fn restore_invalid_keeps_placeholders_and_is_reported() {
    let answer = json!({"id":"t","object":"chat.completion","model":"gpt-primary",
        "choices":[{"index":0,"finish_reason":"tool_calls","message":{"role":"assistant",
            "content":"mail <RTX_EMAIL_1> done",
            "tool_calls":[{"id":"c1","type":"function","function":{"name":"send",
                "arguments":"{\"to\":\"<RTX_EMAIL_1>\",\"m\":\"__force_restore_invalid__\"}"}}]}}],
        "usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}});
    let f = fixture(
        "privacy-restore-invalid",
        122,
        Some(redact_all()),
        json_wire(&answer.to_string()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("mail {EMAIL}")).await;
    assert_eq!(reply.status, StatusCode::OK);
    // Restored once, in `content`; the invalid tool arguments keep the placeholder.
    assert_eq!(
        reply.body.matches(EMAIL).count(),
        1,
        "value restored only in content"
    );
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    let message = &body["choices"][0]["message"];
    assert_eq!(message["content"], format!("mail {EMAIL} done"));
    let arguments = message["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .unwrap();
    assert!(arguments.contains("<RTX_EMAIL_1>"));
    assert!(!arguments.contains(EMAIL));
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=1;restored=1;unresolved=0;restore_invalid=1")
    );
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["restore"]["restoreInvalid"], 1);
    assert_eq!(rows[0].1["privacy"]["restore"]["restored"], 1);
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}
