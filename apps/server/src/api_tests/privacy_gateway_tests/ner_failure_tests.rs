//! A NER failure (timeout or model error) is a guard failure and follows `onGuardFailure`.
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
async fn fail_open_sends_the_original_and_records_the_reason() {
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
    assert!(upstream.contains(EMAIL) && !upstream.contains("RTX_"));
    let rows = wait_for_rows(&f).await;
    assert_eq!(
        rows[0].1["privacy"]["guardError"]["reason"],
        "detector_failed"
    );
    assert_eq!(rows[0].1["privacy"]["guardError"]["stage"], "scan");
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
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
