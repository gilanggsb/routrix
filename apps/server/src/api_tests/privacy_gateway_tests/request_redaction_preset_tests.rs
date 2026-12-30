//! Request-side redaction: recommended preset, mixed policies, Playground.

use super::request_fixtures::*;
use super::*;

const PHONE: &str = "081234567890";
const IP: &str = "10.20.30.40";

fn personal_text() -> String {
    format!("mail {EMAIL}, id {NIK}, pay {CARD}, call {PHONE}, host {IP}")
}

#[tokio::test]
async fn recommended_preset_redacts_personal_data() {
    let f = fixture(
        "privacy-preset-redacts",
        91,
        Some(crate::features::privacy::policy::PrivacyPolicy::recommended().to_value()),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &personal_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    for value in [EMAIL, NIK, CARD, PHONE] {
        assert!(
            !upstream.contains(value),
            "a planted value reached upstream"
        );
    }
    assert!(upstream.contains(IP));
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["mode"], "log_only");
    assert_eq!(rows[0].1["privacy"]["redacted"], 4);
    assert!(rows[0].1["privacy"].get("shadow").is_none());
    finish(f).await;
}

#[tokio::test]
async fn log_only_category_only_runs_shadow() {
    let f = fixture("privacy-logonly-shadow", 92, None, json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &personal_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(upstream.contains(EMAIL) && upstream.contains(IP));
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["shadow"], json!({"ok": true}));
    assert!(rows[0].1["privacy"].get("redacted").is_none());
    finish(f).await;
}

#[tokio::test]
async fn mixed_redact_and_log_only_redacts_only_redact_categories() {
    let policy = json!({"mode": "log_only", "categories": {"email": "redact"}});
    let f = fixture("privacy-mixed", 93, Some(policy), json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &personal_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(!upstream.contains(EMAIL));
    assert!(upstream.contains(NIK) && upstream.contains(CARD) && upstream.contains(IP));
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["redacted"], 1);
    assert!(rows[0].1["privacy"].get("shadow").is_none());
    finish(f).await;
}

#[tokio::test]
async fn off_mode_sets_no_privacy_header() {
    let f = fixture(
        "privacy-off-header",
        88,
        Some(json!({"mode": "off"})),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.header.is_none());
    assert!(upstream_body(&f).contains(EMAIL));
    finish(f).await;
}

#[tokio::test]
async fn block_still_wins_over_redact() {
    let policy =
        json!({"mode": "redact", "categories": {"credential": "block", "email": "redact"}});
    let f = fixture(
        "privacy-block-wins",
        89,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    let parsed: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(parsed["code"], "privacy_blocked");
    assert!(f.hits.lock().unwrap().is_empty());
    let rows = details(&f.db).await;
    assert_eq!(rows[0].1["privacy"]["blocked"], true);
    assert!(rows[0].1["privacy"].get("redacted").is_none());
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
}

#[tokio::test]
async fn local_chat_redacts_with_global_policy() {
    let f = fixture(
        "privacy-local-redact",
        90,
        Some(redact_all()),
        json_wire(&ok_json()),
    )
    .await;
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
    assert_eq!(response.status(), StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(!planted().iter().any(|value| upstream.contains(value)));
    assert!(upstream.contains("<RTX_EMAIL_1>"));
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
}

const ADDRESS: &str = "Jl. Melati No. 5, RT 03/RW 07";

#[tokio::test]
async fn address_is_redacted_without_ner() {
    let policy = json!({"mode": "log_only", "categories": {"address": "redact"}});
    let f = fixture(
        "privacy-address-no-ner",
        94,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let text = format!("Saya lahir di Kota Mekarjaya.\nAntar ke {ADDRESS} segera.");
    let reply = send_text(&f.router, false, &text).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(!upstream.contains(ADDRESS));
    assert!(upstream.contains("<RTX_ADDRESS_1>"));
    assert!(upstream.contains("Kota Mekarjaya"));
    finish(f).await;
}

#[tokio::test]
async fn legacy_ner_policy_still_accepts_requests() {
    let f = fixture(
        "privacy-legacy-ner",
        95,
        Some(crate::features::privacy::policy_tests::legacy_ner_policy()),
        json_wire(&ok_json()),
    )
    .await;
    let text = format!("Budi Santoso tinggal di {ADDRESS} sekarang.");
    let reply = send_text(&f.router, false, &text).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(!upstream.contains("Budi Santoso") && !upstream.contains(ADDRESS));
    finish(f).await;
}
