//! Per-key privacy override: the key's mode, categories, rule controls and `onGuardFailure`
//! replace the global ones. The allowlist and the custom rules stay global.

use super::request_fixtures::*;
use super::*;

/// The planted text without the provider secret: credentials always block under a key.
fn clean_text() -> String {
    format!("mail {EMAIL}, id {NIK}, pay {CARD}")
}

fn global_block() -> Value {
    json!({"mode": "block"})
}

async fn set_key_policy(db: &Database, policy: Option<&str>) {
    sqlx::query("UPDATE apiKeys SET privacyPolicy = ? WHERE id = 'k-pub'")
        .bind(policy)
        .execute(&db.pool)
        .await
        .unwrap();
}

fn upstream_has_planted(f: &Fixture) -> bool {
    let body = upstream_body(f);
    planted().iter().any(|value| body.contains(value))
}

#[tokio::test]
async fn override_edits_apply_on_the_next_request_without_restart() {
    let f = fixture(
        "privacy-key-edit",
        100,
        Some(global_block()),
        json_wire(&ok_json()),
    )
    .await;
    // No override: the global block applies.
    let first = send_text(&f.router, false, &user_text()).await;
    assert_eq!(first.status, StatusCode::BAD_REQUEST);
    assert!(f.hits.lock().unwrap().is_empty());
    // The key redacts where the global policy blocks.
    set_key_policy(&f.db, Some(r#"{"mode":"redact"}"#)).await;
    let second = send_text(&f.router, false, &clean_text()).await;
    assert_eq!(second.status, StatusCode::OK);
    assert!(!upstream_has_planted(&f));
    // Clearing the override goes back to the global block.
    set_key_policy(&f.db, None).await;
    let third = send_text(&f.router, false, &user_text()).await;
    assert_eq!(third.status, StatusCode::BAD_REQUEST);
    finish(f).await;
}

async fn put_key_policy(f: &Fixture, cookie: &str, csrf: &str, policy: Value) {
    let body = json!({ "privacyPolicy": policy });
    let response = f
        .router
        .clone()
        .oneshot(authed_request(
            Method::PUT,
            "/api/keys/k-pub",
            cookie,
            csrf,
            &body.to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn put_api_override_changes_the_gateway_outcome_without_restart() {
    let f = fixture(
        "privacy-key-put",
        106,
        Some(global_block()),
        json_wire(&ok_json()),
    )
    .await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let csrf = csrf_for(&f.router, &cookie).await;
    // Global block applies first.
    let first = send_text(&f.router, false, &clean_text()).await;
    assert_eq!(first.status, StatusCode::BAD_REQUEST);
    assert!(f.hits.lock().unwrap().is_empty());
    // PUT an override that redacts: the next request goes upstream, cleaned.
    put_key_policy(&f, &cookie, &csrf, json!({"mode": "redact"})).await;
    let second = send_text(&f.router, false, &clean_text()).await;
    assert_eq!(second.status, StatusCode::OK);
    assert!(!upstream_has_planted(&f));
    // PUT null: the global block is back.
    put_key_policy(&f, &cookie, &csrf, Value::Null).await;
    let third = send_text(&f.router, false, &clean_text()).await;
    assert_eq!(third.status, StatusCode::BAD_REQUEST);
    assert_eq!(f.hits.lock().unwrap().len(), 1);
    finish(f).await;
}

#[tokio::test]
async fn key_mode_off_is_a_kill_switch_for_that_key() {
    let f = fixture(
        "privacy-key-off",
        101,
        Some(global_block()),
        json_wire(&ok_json()),
    )
    .await;
    set_key_policy(&f.db, Some(r#"{"mode":"off"}"#)).await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(upstream.contains(EMAIL) && upstream.contains(NIK));
    assert!(reply.header.is_none());
    finish(f).await;
}

#[tokio::test]
async fn invalid_stored_override_is_a_500_and_is_not_cached() {
    let f = fixture(
        "privacy-key-invalid",
        102,
        Some(global_block()),
        json_wire(&ok_json()),
    )
    .await;
    for bad in ["garbage", r#"{"mode":"loud"}"#, r#"[1]"#, r#"{"x":1}"#] {
        set_key_policy(&f.db, Some(bad)).await;
        let reply = send_text(&f.router, false, &user_text()).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(f.hits.lock().unwrap().is_empty());
    }
    // Same key, fixed text: it is read again, so the fix applies at once.
    set_key_policy(&f.db, Some(r#"{"mode":"redact"}"#)).await;
    let ok = send_text(&f.router, false, &clean_text()).await;
    assert_eq!(ok.status, StatusCode::OK);
    finish(f).await;
}

#[tokio::test]
async fn allowlist_and_custom_rules_come_from_the_global_policy() {
    let global = json!({
        "mode": "block",
        "allowlist": {"literals": [EMAIL]},
        "customRules": [{
            "id": "acme", "keywords": ["acme"], "regex": "ACME-[0-9]{4}",
            "category": "secret", "enabled": true
        }]
    });
    let f = fixture(
        "privacy-key-global",
        103,
        Some(global),
        json_wire(&ok_json()),
    )
    .await;
    // A key cannot bring its own allowlist or custom rules.
    for bad in [
        r#"{"mode":"redact","allowlist":{"literals":["x"]}}"#,
        r#"{"mode":"redact","customRules":[]}"#,
    ] {
        set_key_policy(&f.db, Some(bad)).await;
        let reply = send_text(&f.router, false, &user_text()).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    }
    set_key_policy(&f.db, Some(r#"{"mode":"redact"}"#)).await;
    let text = format!("{} and ACME-1234", clean_text());
    let reply = send_text(&f.router, false, &text).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    // The global allowlist still lets the email through; the global custom rule still redacts.
    assert!(upstream.contains(EMAIL));
    assert!(!upstream.contains(NIK) && !upstream.contains("ACME-1234"));
    finish(f).await;
}

#[tokio::test]
async fn credentials_still_block_and_cannot_be_disabled_by_an_override() {
    let f = fixture("privacy-key-cred", 104, None, json_wire(&ok_json())).await;
    let blocking = r#"{"mode":"redact","categories":{"credential":"block"},"ruleActions":{"github-pat":"log_only"},"disabledRules":["generic-api-key"]}"#;
    set_key_policy(&f.db, Some(blocking)).await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    for bad in [
        r#"{"mode":"redact","disabledRules":["routrix-known-credential"]}"#,
        r#"{"mode":"redact","ruleActions":{"routrix-known-credential":"log_only"}}"#,
    ] {
        set_key_policy(&f.db, Some(bad)).await;
        let reply = send_text(&f.router, false, &user_text()).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    }
    assert!(f.hits.lock().unwrap().is_empty());
    finish(f).await;
}

#[tokio::test]
async fn credentials_block_even_when_a_stored_override_relaxes_them() {
    let f = fixture("privacy-key-force", 105, None, json_wire(&ok_json())).await;
    // These texts cannot be written through the API; apply must still force the block.
    for stored in [
        r#"{"mode":"log_only"}"#,
        r#"{"mode":"redact","categories":{"credential":"redact"}}"#,
        r#"{"categories":{"credential":"log_only"}}"#,
    ] {
        set_key_policy(&f.db, Some(stored)).await;
        let reply = send_text(&f.router, false, &user_text()).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    }
    assert!(f.hits.lock().unwrap().is_empty());
    finish(f).await;
}

#[test]
fn write_check_rejects_a_relaxed_credential_category() {
    use crate::features::privacy::key_override::validate_key_override;
    for bad in ["log_only", "redact"] {
        let value = json!({"categories": {"credential": bad}});
        assert!(validate_key_override(&value).is_err());
    }
    let ok = json!({"mode": "log_only", "categories": {"credential": "block", "email": "redact"}});
    assert!(validate_key_override(&ok).is_ok());
}
