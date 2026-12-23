//! Catalog secrets through the gateway: redact, restore (non-stream and stream), block.

use super::provider_streams::*;
use super::request_fixtures::*;
use super::stream_fixtures::*;
use super::*;

fn answer_with_placeholder() -> String {
    json!({"id":"t","object":"chat.completion","model":"gpt-primary",
        "choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant",
            "content":"key <RTX_SECRET_1> done"}}],
        "usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}})
    .to_string()
}

#[tokio::test]
async fn catalog_secret_is_redacted_and_restored() {
    let f = fixture(
        "privacy-catalog-restore",
        170,
        Some(redact_all()),
        json_wire(&answer_with_placeholder()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("key {CATALOG_SECRET}")).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!upstream_body(&f).contains(CATALOG_SECRET));
    assert!(upstream_body(&f).contains("<RTX_SECRET_1>"));
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(
        body["choices"][0]["message"]["content"],
        format!("key {CATALOG_SECRET} done")
    );
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=1;restored=1;unresolved=0")
    );
    let rows = wait_for_rows(&f).await;
    let findings = rows[0].1["privacy"]["findings"].to_string();
    assert!(findings.contains("catalog-github-pat"), "{findings}");
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn catalog_secret_is_restored_in_a_stream() {
    let chunk = |text: &str| {
        json!({"id":"t","object":"chat.completion.chunk","model":"gpt-primary",
            "choices":[{"index":0,"delta":{"content":text},"finish_reason":null}]})
    };
    // The placeholder is split across two frames.
    let payload = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        chunk("key <RTX_SEC"),
        chunk("RET_1> done")
    );
    let f = fixture(
        "privacy-catalog-stream",
        171,
        Some(redact_all()),
        sse_payload_wire(&payload),
    )
    .await;
    let reply = send_client_stream(
        &f.router,
        "openai",
        "openai/gpt-primary",
        &format!("key {CATALOG_SECRET}"),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!upstream_body(&f).contains(CATALOG_SECRET));
    assert!(!reply.body.contains("RTX_"), "placeholder left");
    let (text, _) = streamed_text_and_args("openai", &reply.body);
    assert_eq!(text, format!("key {CATALOG_SECRET} done"));
    wait_for_rows(&f).await;
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn catalog_block_action_blocks() {
    let policy = json!({"mode": "redact", "categories": {"secret": "block"}});
    let f = fixture(
        "privacy-catalog-block",
        172,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("key {CATALOG_SECRET}")).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(body["code"], "privacy_blocked");
    assert_eq!(body["types"], json!(["secret"]));
    assert!(!reply.body.contains(CATALOG_SECRET));
    assert!(f.hits.lock().unwrap().is_empty());
    let rows = details(&f.db).await;
    assert_eq!(rows[0].1["privacy"]["blocked"], true);
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn upstream_error_echo_masks_catalog_hits() {
    let payload = json!({"error": {"message": format!("bad key {CATALOG_SECRET}")}}).to_string();
    let f = fixture(
        "privacy-catalog-echo",
        173,
        None,
        bad_request_wire(&payload),
    )
    .await;
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let rows = details(&f.db).await;
    let preview = rows[0].1["provider"]["response"]["body"].to_string();
    assert!(preview.contains("[REDACTED:"), "{preview}");
    assert!(!preview.contains(CATALOG_SECRET));
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}
