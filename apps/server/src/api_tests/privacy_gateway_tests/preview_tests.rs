//! Upstream error preview masking and the inline scan guard.

use super::*;

async fn error_preview_body(f: &Fixture) -> String {
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    let body = &rows[0].1["provider"]["response"]["body"];
    match body {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[tokio::test]
async fn upstream_error_echo_is_masked_in_the_stored_preview() {
    for (name, key_byte, policy) in [
        ("privacy-echo-log", 76u8, None),
        ("privacy-echo-off", 77u8, Some(json!({"mode": "off"}))),
    ] {
        let payload =
            json!({"error": {"message": format!("bad input: {EMAIL} {NIK} {PROVIDER_SECRET}")}})
                .to_string();
        let f = fixture(name, key_byte, policy, bad_request_wire(&payload)).await;
        let preview = error_preview_body(&f).await;
        assert!(preview.contains("[REDACTED:"));
        assert!(!planted().iter().any(|value| preview.contains(value)));
        assert!(!db_contains_planted(&f.db).await);
        assert!(!console_contains_planted());
        finish(f).await;
    }
}

async fn preview_for_payload(name: &str, payload: &str) -> String {
    let f = fixture(name, 78, None, bad_request_wire(payload)).await;
    let preview = error_preview_body(&f).await;
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
    preview
}

#[tokio::test]
async fn value_split_by_the_preview_cut_is_not_stored_in_part() {
    // Cut exactly at, one byte into, and just past the email.
    let email_len = EMAIL.len();
    for start in [4095usize, 4096 - email_len, 4096 - email_len / 2, 4096] {
        let payload = format!("{} {EMAIL} {}", "x".repeat(start - 1), "y".repeat(200));
        let preview = preview_for_payload("privacy-echo-cut", &payload).await;
        assert!(preview.contains("…[truncated]"));
        assert!(!preview.contains("planted"));
        assert!(!preview.contains("corp-test"));
    }
}

#[tokio::test]
async fn multibyte_character_at_the_cut_keeps_valid_utf8() {
    let payload = format!("{}{}", "a".repeat(4095), "é".repeat(20));
    let preview = preview_for_payload("privacy-echo-utf8", &payload).await;
    let kept = preview
        .strip_suffix("…[truncated]")
        .expect("truncated marker");
    assert_eq!(kept.len(), 4095);
    assert!(kept.chars().all(|c| c == 'a'));
}

#[tokio::test]
async fn redaction_heavy_body_shows_no_partial_value_at_the_tail() {
    let email = format!("{}@corp-test.id", "planted".repeat(8));
    let payload = vec![email.as_str(); 400].join(" ");
    assert!(payload.len() > 12 * 1024);
    let preview = preview_for_payload("privacy-echo-heavy", &payload).await;
    assert!(preview.contains("…[truncated]"));
    assert!(preview.len() < 4096);
    assert!(preview.contains("[REDACTED:email]"));
    assert!(!preview.contains("planted"));
    assert!(!preview.contains("corp-test"));
    assert!(!preview.contains('@'));
}

#[tokio::test]
async fn read_cut_inside_a_value_stores_no_part_of_it() {
    // The read keeps 4096 + 8192 - 512 bytes. Place that cut inside an email
    // (one byte in, middle, one byte before the end) so the read_cut path decides.
    let email = format!("{}@corp-test.id", "planted".repeat(8));
    let len = email.len();
    let cut = 4096 + 8192 - 512;
    for inside in [1usize, len / 2, len - 1] {
        let k = 160usize;
        let prefix_len = cut - inside - 1 - k * (len + 1);
        let mut payload = format!("{} ", "z".repeat(prefix_len));
        payload.push_str(&vec![email.as_str(); 200].join(" "));
        let start = prefix_len + 1 + k * (len + 1);
        assert!(start < cut && cut < start + len);
        let preview = preview_for_payload("privacy-echo-readcut", &payload).await;
        assert!(preview.ends_with("…[truncated]"));
        assert!(preview.len() < 4096);
        assert!(!preview.contains("planted"));
        assert!(!preview.contains("corp-test"));
        assert!(!preview.contains('@'));
    }
}

#[tokio::test]
async fn inline_scan_panic_returns_500_and_records_no_values() {
    let f = fixture("privacy-panic", 79, None, json_wire(&ok_json())).await;
    let body = json!({
        "model": "openai/gpt-primary",
        "messages": [{"role": "user", "content": format!("__force_privacy_scan_panic__ {}", user_text())}]
    });
    let response = f
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, "Bearer sk-live-wire")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("privacy_internal_error"));
    assert!(!planted().iter().any(|value| text.contains(value)));
    assert!(f.hits.lock().unwrap().is_empty());
    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, 500);
    assert_eq!(rows[0].1["privacy"]["guardError"]["reason"], "scan_panic");
    assert_eq!(rows[0].1["privacy"]["guardError"]["stage"], "scan");
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn local_chat_without_api_key_id_follows_the_global_policy() {
    let policy = json!({"mode": "block", "categories": {"email": "block", "credential": "block", "phone": "log_only", "nik": "log_only", "card": "log_only", "ip": "log_only"}});
    let f = fixture("privacy-local", 80, Some(policy), json_wire(&ok_json())).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let csrf = csrf_for(&f.router, &cookie).await;
    let body = json!({
        "model": "openai/gpt-primary",
        "stream": false,
        "messages": [{"role": "user", "content": user_text()}]
    });
    let response = f
        .router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/dashboard/chat/completions",
            &cookie,
            &csrf,
            &body.to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let parsed: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(parsed["code"], "privacy_blocked");
    assert!(f.hits.lock().unwrap().is_empty());
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}
