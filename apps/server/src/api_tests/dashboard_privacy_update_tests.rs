//! Dashboard chat `privacy_update`: a proposal never writes, and Allow writes only what the
//! user saw, once, while the settings are still the ones it was based on.

use axum::{
    body::to_bytes,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::routes;

use super::{
    dashboard_usage_tool_tests::{
        Fixture, approval_fixture, final_wire, finish, fixture, hits, pause, tool_call_wire,
        tool_calls_wire,
    },
    helpers::{PASSWORD, authed_request, cookie_from, csrf_for, login},
};

const EMAIL: &str = "someone@acme.co.id";
const REDACT_EMAIL: &str = r#"{"categories":{"email":{"action":"redact"}}}"#;
const ERROR_STATUS: &str = r#"\"error\":"#;

async fn patch_settings(f: &Fixture, patch: Value) {
    f.db.patch_settings(patch.as_object().unwrap())
        .await
        .unwrap();
}

async fn firewall(f: &Fixture) -> Value {
    f.db.get_settings_projected().await.unwrap()["privacyFirewall"].clone()
}

async fn update_fixture(name: &str, key_byte: u8, answers: Vec<String>) -> (Fixture, String) {
    let f = fixture(name, key_byte, answers, false).await;
    patch_settings(&f, json!({"chatPrivacyAccess": true})).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    (f, cookie)
}

fn update_call(args: &str) -> String {
    tool_call_wire("privacy_update", args)
}

/// Sends one dashboard turn. `extra` is merged into the request body.
async fn post(f: &Fixture, cookie: &str, extra: Value, stream: bool) -> (StatusCode, String) {
    let csrf = csrf_for(&f.router, cookie).await;
    let mut body = json!({"model": "openai/m", "stream": stream, "attachPrivacy": true,
        "messages": [{"role": "user", "content": format!("protect {EMAIL}")}]});
    for (key, value) in extra.as_object().unwrap() {
        body[key] = value.clone();
    }
    let request = authed_request(
        Method::POST,
        routes::DASHBOARD_CHAT_COMPLETIONS,
        cookie,
        &csrf,
        &body.to_string(),
    );
    let response = f.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn approval_of(text: &str) -> Option<Value> {
    let reply: Value = serde_json::from_str(text).unwrap();
    let approval = &reply["routrix"]["approval"];
    (!approval.is_null()).then(|| approval.clone())
}

/// The first pass of an update: returns the approval frame.
async fn propose(f: &Fixture, cookie: &str) -> Value {
    let (status, text) = post(f, cookie, json!({}), false).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    approval_of(&text).expect("an approval frame")
}

async fn answer(f: &Fixture, cookie: &str, token: &Value, allow: bool) -> (StatusCode, String) {
    let extra = json!({"approvePrivacy": {"token": token, "allow": allow}});
    post(f, cookie, extra, false).await
}

#[tokio::test]
async fn proposal_frame_has_the_diff_and_writes_nothing() {
    let (f, cookie) =
        update_fixture("privacy-update-frame", 140, vec![update_call(REDACT_EMAIL)]).await;
    let before = firewall(&f).await;
    let (status, text) = post(&f, &cookie, json!({}), true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.trim_end().ends_with("data: [DONE]"), "{text}");
    let frame = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line.strip_prefix("data: ")?).ok())
        .find(|v| v["routrix"]["type"] == "approval")
        .expect("an approval frame")["routrix"]
        .clone();
    let token = frame["token"].clone();
    assert!(token.is_string());
    assert_eq!(
        frame,
        json!({"type": "approval", "kind": "privacy", "token": token, "weakens": false,
            "changes": [{"field": "categories.email.action", "before": "log_only",
                "after": "redact", "weakens": false}]})
    );
    assert_eq!(firewall(&f).await, before);
    assert_eq!(hits(&f).len(), 1);
    finish(f).await;
}

#[tokio::test]
async fn one_weakening_change_flags_the_whole_frame() {
    let args = r#"{"onGuardFailure":"fail_open","categories":{"email":{"action":"redact"}}}"#;
    let (f, cookie) = update_fixture("privacy-update-weakens", 155, vec![update_call(args)]).await;
    let frame = propose(&f, &cookie).await;
    assert_eq!(frame["weakens"], true, "{frame}");
    finish(f).await;
}

#[tokio::test]
async fn allow_applies_and_the_new_policy_is_used_at_once() {
    let answers = vec![update_call(REDACT_EMAIL), final_wire("Saved.")];
    let (f, cookie) = update_fixture("privacy-update-allow", 141, answers).await;
    let frame = propose(&f, &cookie).await;
    assert!(hits(&f)[0].contains(EMAIL), "log only before the change");
    let (status, text) = answer(&f, &cookie, &frame["token"], true).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("Saved."));
    assert_eq!(firewall(&f).await["categories"]["email"], "redact");
    let sent = hits(&f);
    assert!(sent[1].contains(r#"\"status\":\"applied\""#), "{}", sent[1]);
    assert!(sent[1].contains("categories.email.action"), "{}", sent[1]);
    assert!(sent[1].contains("RTX_EMAIL_1"), "{}", sent[1]);
    assert!(!sent[1].contains(EMAIL), "stale policy: {}", sent[1]);
    assert!(!sent[1].contains("approvePrivacy"));
    finish(f).await;
}

#[tokio::test]
async fn an_allowed_rule_under_block_does_not_block_its_own_reply() {
    const SAMPLE: &str = "NPWP 09.254.294.3-407.000";
    let args = json!({"addRule": {"id": "npwp", "keywords": ["npwp"],
        "regex": r"\d{2}\.\d{3}\.\d{3}\.\d-\d{3}\.\d{3}", "category": "nik",
        "samples": {"match": [SAMPLE], "noMatch": ["NPWP belum ada"]}}});
    let answers = vec![update_call(&args.to_string()), final_wire("Saved.")];
    let (f, cookie) = update_fixture("privacy-update-rule-block", 156, answers).await;
    let block = json!({"mode": "block", "categories": {"email": "log_only"}});
    patch_settings(&f, json!({ "privacyFirewall": block })).await;
    let frame = propose(&f, &cookie).await;
    assert_eq!(frame["changes"][0]["rule"]["samples"][0]["text"], SAMPLE);
    let (status, text) = answer(&f, &cookie, &frame["token"], true).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("Saved."), "{text}");
    assert_eq!(firewall(&f).await["customRules"][0]["id"], "npwp");
    let sent = hits(&f);
    assert!(sent[1].contains(r#"\"status\":\"applied\""#), "{}", sent[1]);
    assert!(!sent[1].contains(SAMPLE), "{}", sent[1]);
    assert!(!sent[1].contains("samples\\"), "{}", sent[1]);
    finish(f).await;
}

#[tokio::test]
async fn deny_writes_nothing_and_spends_the_token() {
    let answers = vec![update_call(REDACT_EMAIL), final_wire("Kept.")];
    let (f, cookie) = update_fixture("privacy-update-deny", 142, answers).await;
    let before = firewall(&f).await;
    let frame = propose(&f, &cookie).await;
    let (status, _) = answer(&f, &cookie, &frame["token"], false).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(firewall(&f).await, before);
    assert!(hits(&f)[1].contains(r#"\"status\":\"denied\""#));
    let (status, _) = answer(&f, &cookie, &frame["token"], true).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(firewall(&f).await, before);
    finish(f).await;
}

#[tokio::test]
async fn a_used_token_is_rejected() {
    let answers = vec![update_call(REDACT_EMAIL), final_wire("Saved.")];
    let (f, cookie) = update_fixture("privacy-update-reuse", 143, answers).await;
    let original = json!({"privacyFirewall": {"mode": "log_only"}});
    patch_settings(&f, original.clone()).await;
    let frame = propose(&f, &cookie).await;
    assert_eq!(
        answer(&f, &cookie, &frame["token"], true).await.0,
        StatusCode::OK
    );
    // The base hash matches again, so only the spent nonce stops a second write.
    patch_settings(&f, original.clone()).await;
    let (status, _) = answer(&f, &cookie, &frame["token"], true).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(firewall(&f).await, original["privacyFirewall"]);
    finish(f).await;
}

#[tokio::test]
async fn a_tampered_token_is_rejected() {
    let (f, cookie) = update_fixture(
        "privacy-update-tamper",
        144,
        vec![update_call(REDACT_EMAIL)],
    )
    .await;
    let before = firewall(&f).await;
    let frame = propose(&f, &cookie).await;
    let hex = |text: &str| crate::features::usage::chat_approval::to_hex(text.as_bytes());
    let token = frame["token"].as_str().unwrap();
    // Still valid JSON, so only the signature can refuse it.
    let edited = token.replacen(&hex(r#""redact""#), &hex(r#""block" "#), 1);
    assert_ne!(edited, token, "the patch is in the token");
    let (status, _) = answer(&f, &cookie, &json!(edited), true).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(firewall(&f).await, before);
    assert_eq!(hits(&f).len(), 1);
    finish(f).await;
}

#[tokio::test]
async fn an_expired_token_writes_nothing() {
    let answers = vec![update_call(REDACT_EMAIL), final_wire("Late.")];
    let (f, cookie) = update_fixture("privacy-update-expired", 145, answers).await;
    let before = firewall(&f).await;
    let frame = propose(&f, &cookie).await;
    f.clock.set(1_765_325_000 + 301);
    let (status, _) = answer(&f, &cookie, &frame["token"], true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(firewall(&f).await, before);
    assert!(hits(&f)[1].contains(r#"\"status\":\"expired\""#));
    finish(f).await;
}

#[tokio::test]
async fn a_change_after_the_proposal_is_a_conflict() {
    let answers = vec![update_call(REDACT_EMAIL), final_wire("Ask again.")];
    let (f, cookie) = update_fixture("privacy-update-conflict", 146, answers).await;
    let frame = propose(&f, &cookie).await;
    let other = json!({"mode": "block", "onGuardFailure": "fail_open"});
    patch_settings(&f, json!({ "privacyFirewall": other })).await;
    let (status, _) = answer(&f, &cookie, &frame["token"], true).await;
    // The new policy blocks the email in the chat, so the follow-up round may fail.
    assert_ne!(status, StatusCode::FORBIDDEN);
    assert_eq!(firewall(&f).await, other);
    finish(f).await;
}

#[tokio::test]
async fn a_conflict_is_reported_to_the_model() {
    let answers = vec![update_call(REDACT_EMAIL), final_wire("Ask again.")];
    let (f, cookie) = update_fixture("privacy-update-conflict-told", 147, answers).await;
    let frame = propose(&f, &cookie).await;
    let other = json!({"mode": "log_only", "onGuardFailure": "fail_open"});
    patch_settings(&f, json!({ "privacyFirewall": other })).await;
    let (status, _) = answer(&f, &cookie, &frame["token"], true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(firewall(&f).await, other);
    let sent = hits(&f);
    assert!(
        sent[1].contains("settings changed, ask again"),
        "{}",
        sent[1]
    );
    finish(f).await;
}

#[tokio::test]
async fn allow_needs_privacy_access() {
    let (f, cookie) = update_fixture(
        "privacy-update-access",
        148,
        vec![update_call(REDACT_EMAIL)],
    )
    .await;
    let before = firewall(&f).await;
    let frame = propose(&f, &cookie).await;
    patch_settings(&f, json!({"chatUsageAccess": true})).await;
    let extra = json!({"attachPrivacy": false, "attachUsage": true,
        "approvePrivacy": {"token": frame["token"], "allow": true}});
    assert_eq!(
        post(&f, &cookie, extra, false).await.0,
        StatusCode::FORBIDDEN
    );
    patch_settings(&f, json!({"chatPrivacyAccess": false})).await;
    let (status, _) = answer(&f, &cookie, &frame["token"], true).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(firewall(&f).await, before);
    assert_eq!(hits(&f).len(), 1);
    finish(f).await;
}

/// The call gets an error result, no card is shown and nothing is written.
async fn assert_refused(name: &str, key_byte: u8, args: &str, why: &str) {
    let answers = vec![update_call(args), final_wire("Sorry.")];
    let (f, cookie) = update_fixture(name, key_byte, answers).await;
    let before = firewall(&f).await;
    let (status, text) = post(&f, &cookie, json!({}), false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(approval_of(&text).is_none(), "{text}");
    let sent = hits(&f);
    assert_eq!(sent.len(), 2);
    assert!(sent[1].contains(ERROR_STATUS), "{}", sent[1]);
    assert!(sent[1].contains(why), "{}", sent[1]);
    assert_eq!(firewall(&f).await, before);
    finish(f).await;
}

#[tokio::test]
async fn a_field_outside_the_whitelist_is_refused() {
    let args = r#"{"mode":"block","customRules":[]}"#;
    let why = "change this on the Privacy page";
    assert_refused("privacy-update-whitelist", 149, args, why).await;
}

#[tokio::test]
async fn mode_off_is_refused() {
    let why = "turning the firewall off";
    assert_refused("privacy-update-off", 150, r#"{"mode":"off"}"#, why).await;
}

#[tokio::test]
async fn an_invalid_value_is_refused() {
    let args = r#"{"categories":{"nope":{"action":"block"}}}"#;
    assert_refused("privacy-update-strict", 151, args, "unknown category").await;
}

#[tokio::test]
async fn only_the_first_update_of_a_round_is_considered() {
    let calls = [
        ("privacy_update", r#"{"mode":"off"}"#),
        ("privacy_update", REDACT_EMAIL),
    ];
    let answers = vec![tool_calls_wire(&calls), final_wire("Sorry.")];
    let (f, cookie) = update_fixture("privacy-update-second", 152, answers).await;
    let before = firewall(&f).await;
    let (status, text) = post(&f, &cookie, json!({}), false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(approval_of(&text).is_none(), "{text}");
    let sent = hits(&f);
    assert!(sent[1].contains("turning the firewall off"), "{}", sent[1]);
    assert!(sent[1].contains("one privacy change"), "{}", sent[1]);
    assert_eq!(firewall(&f).await, before);
    finish(f).await;
}

#[tokio::test]
async fn two_valid_updates_make_one_proposal() {
    let calls = [
        ("privacy_update", REDACT_EMAIL),
        ("privacy_update", r#"{"mode":"block"}"#),
    ];
    let (f, cookie) =
        update_fixture("privacy-update-two", 153, vec![tool_calls_wire(&calls)]).await;
    let frame = propose(&f, &cookie).await;
    let changes = frame["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["field"], "categories.email.action");
    finish(f).await;
}

#[tokio::test]
async fn usage_approval_frames_keep_their_shape() {
    let (f, _) = approval_fixture("privacy-update-usage-frame", 154, true).await;
    patch_settings(&f, json!({"chatPrivacyAccess": true})).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let frame = pause(&f, &cookie).await;
    let keys: Vec<_> = frame.as_object().unwrap().keys().cloned().collect();
    assert_eq!(keys, ["provider", "requestRef", "status", "token", "type"]);
    finish(f).await;
}
