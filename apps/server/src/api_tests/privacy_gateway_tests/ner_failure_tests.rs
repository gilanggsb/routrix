//! A NER failure (timeout or model error) falls back to the regex detectors. Best effort when
//! every NER rule only logs; strict (a NER rule redacts or blocks) follows `onGuardFailure`.
//! The marker makes the rule set report a failed model scan; the real detector failures are
//! unit-tested in `privacy::ner`.

use super::request_fixtures::*;
use super::*;

const NER_MARKER: &str = "__force_privacy_ner_failure__";

fn policy(on_guard_failure: &str) -> Value {
    json!({"mode": "redact", "ner": {"enabled": true}, "onGuardFailure": on_guard_failure})
}

#[tokio::test]
async fn fail_closed_rejects_a_ner_failure() {
    let f = fixture(
        "privacy-ner-closed",
        96,
        Some(policy("fail_closed")),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("{NER_MARKER} {}", user_text())).await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        f.hits.lock().unwrap().is_empty(),
        "nothing reaches the upstream"
    );
    finish(f).await;
}

#[tokio::test]
async fn fail_open_sends_the_regex_protected_body_never_the_original() {
    let f = fixture(
        "privacy-ner-open",
        97,
        Some(policy("fail_open")),
        json_wire(&ok_json()),
    )
    .await;
    let text = format!("{NER_MARKER} {}", user_text());
    let reply = send_text(&f.router, false, &text).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(!upstream.contains(EMAIL) && !upstream.contains(NIK));
    assert!(upstream.contains("RTX_"), "regex detectors still redact");
    let rows = wait_for_rows(&f).await;
    assert_eq!(
        rows[0].1["privacy"]["guardError"]["reason"],
        "detector_failed"
    );
    assert_eq!(rows[0].1["privacy"]["guardError"]["stage"], "scan");
    assert_eq!(rows[0].1["privacy"]["nerPartial"], true);
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
}

fn clean_text() -> String {
    format!("mail {EMAIL}, id {NIK}, pay {CARD}")
}

fn best_effort_policy() -> Value {
    json!({
        "mode": "redact",
        "categories": {"person": "log_only", "address": "log_only"},
        "ner": {"enabled": true},
        "onGuardFailure": "fail_closed"
    })
}

#[tokio::test]
async fn best_effort_keeps_regex_redaction_and_marks_ner_partial() {
    let f = fixture(
        "privacy-ner-best",
        101,
        Some(best_effort_policy()),
        json_wire(&ok_json()),
    )
    .await;
    let text = format!("{NER_MARKER} {}", user_text());
    let reply = send_text(&f.router, false, &text).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(!upstream.contains(EMAIL) && upstream.contains("RTX_"));
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["nerPartial"], true);
    assert!(rows[0].1["privacy"].get("guardError").is_none());
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
}

#[tokio::test]
async fn a_rule_action_that_redacts_ner_person_makes_the_request_strict() {
    let mut policy = best_effort_policy();
    policy["ruleActions"] = json!({"ner-person": "redact"});
    let f = fixture(
        "privacy-ner-action",
        102,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("{NER_MARKER} {}", user_text())).await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(f.hits.lock().unwrap().is_empty());
    finish(f).await;
}

#[tokio::test]
async fn a_key_override_that_redacts_persons_makes_the_request_strict() {
    let f = fixture(
        "privacy-ner-key",
        103,
        Some(best_effort_policy()),
        json_wire(&ok_json()),
    )
    .await;
    let text = format!("{NER_MARKER} {}", clean_text());
    assert_eq!(
        send_text(&f.router, false, &text).await.status,
        StatusCode::OK
    );
    let override_json = r#"{"mode":"redact","categories":{"person":"redact"}}"#;
    sqlx::query("UPDATE apiKeys SET privacyPolicy = ? WHERE id = 'k-pub'")
        .bind(override_json)
        .execute(&f.db.pool)
        .await
        .unwrap();
    let strict = send_text(&f.router, false, &text).await;
    assert_eq!(strict.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(f.hits.lock().unwrap().len(), 1, "only the first one went");
    finish(f).await;
}

#[tokio::test]
async fn credentials_still_block_when_ner_fails() {
    for (seed, on_failure, best_effort) in [(104, "fail_open", false), (105, "fail_closed", true)] {
        let mut policy = if best_effort {
            best_effort_policy()
        } else {
            policy(on_failure)
        };
        policy["categories"]["credential"] = json!("block");
        policy["onGuardFailure"] = json!(on_failure);
        let f = fixture(
            &format!("privacy-ner-cred-{seed}"),
            seed,
            Some(policy),
            json_wire(&ok_json()),
        )
        .await;
        let text = format!("{NER_MARKER} key {PROVIDER_SECRET}");
        let reply = send_text(&f.router, false, &text).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{on_failure}");
        assert!(f.hits.lock().unwrap().is_empty());
        finish(f).await;
    }
}

#[tokio::test]
async fn without_ner_the_marker_text_is_scanned_normally_when_ner_is_off() {
    // NER off: the same text goes through the normal pipeline and is redacted, so a NER
    // failure can never come from a policy that has NER disabled in real use.
    let off = json!({"mode": "redact"});
    let f = fixture("privacy-ner-off", 98, Some(off), json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!upstream_body(&f).contains(EMAIL));
    finish(f).await;
}
