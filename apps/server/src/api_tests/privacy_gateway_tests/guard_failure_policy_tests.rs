//! `onGuardFailure`: `fail_closed` rejects, `fail_open` sends the original request.

use super::request_fixtures::*;
use super::*;
use crate::features::privacy::policy::{GuardFailure, PrivacyPolicy};

fn policy(on_guard_failure: Option<&str>) -> Value {
    match on_guard_failure {
        Some(value) => json!({"mode": "redact", "onGuardFailure": value}),
        None => json!({"mode": "redact"}),
    }
}

fn warning_lines(needle: &str) -> Vec<String> {
    console_log()
        .snapshot()
        .iter()
        .filter_map(|entry| serde_json::to_string(entry).ok())
        .filter(|line| line.contains(needle))
        .collect()
}

#[test]
fn old_configs_load_as_fail_closed_and_values_round_trip() {
    let old = PrivacyPolicy::from_value(&json!({"mode": "redact"})).unwrap();
    assert_eq!(old.on_guard_failure, GuardFailure::FailClosed);
    assert_eq!(
        PrivacyPolicy::default().on_guard_failure,
        GuardFailure::FailClosed
    );
    for value in ["fail_closed", "fail_open"] {
        let parsed = PrivacyPolicy::from_value(&policy(Some(value))).unwrap();
        assert_eq!(parsed.to_value()["onGuardFailure"], value);
    }
    assert!(PrivacyPolicy::from_value(&policy(Some("maybe"))).is_err());
}

#[tokio::test]
async fn fail_closed_is_the_default_and_rejects() {
    for (name, key_byte, value) in [
        ("privacy-gf-default", 90u8, None),
        ("privacy-gf-closed", 91u8, Some("fail_closed")),
    ] {
        let f = fixture(name, key_byte, Some(policy(value)), json_wire(&ok_json())).await;
        let reply = send_text(&f.router, false, &format!("{GUARD_MARKER} {}", user_text())).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(f.hits.lock().unwrap().is_empty());
        finish(f).await;
    }
}

#[tokio::test]
async fn fail_open_sends_the_original_for_stream_and_non_stream() {
    for (name, key_byte, stream, wire) in [
        ("privacy-gf-open-json", 92u8, false, json_wire(&ok_json())),
        ("privacy-gf-open-sse", 93u8, true, ok_sse()),
    ] {
        let f = fixture(name, key_byte, Some(policy(Some("fail_open"))), wire).await;
        let text = format!("{GUARD_MARKER} {}", user_text());
        let reply = send_text(&f.router, stream, &text).await;
        assert_eq!(reply.status, StatusCode::OK);
        let upstream = upstream_body(&f);
        assert!(upstream.contains(EMAIL) && upstream.contains(NIK) && upstream.contains(CARD));
        assert!(!upstream.contains("RTX_"));
        assert_eq!(
            reply.header.as_deref(),
            Some("redacted=0;restored=0;unresolved=0")
        );
        let rows = wait_for_rows(&f).await;
        assert_eq!(rows[0].0, 200);
        assert_eq!(
            rows[0].1["privacy"]["guardError"]["reason"],
            "roundtrip_mismatch"
        );
        assert!(rows[0].1["privacy"].get("redacted").is_none());
        let lines = warning_lines("original sent (fail_open)");
        assert!(!lines.is_empty());
        assert!(
            lines
                .iter()
                .all(|line| line.contains("reason=roundtrip_mismatch"))
        );
        assert!(!db_contains_planted(&f.db).await);
        assert!(!console_contains_planted());
        finish(f).await;
    }
    a_scan_panic_sends_the_original_under_fail_open().await;
}

#[tokio::test]
async fn fail_open_still_redacts_when_no_guard_fails() {
    let f = fixture(
        "privacy-gf-open-ok",
        94,
        Some(policy(Some("fail_open"))),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(
        !planted()
            .iter()
            .any(|value| upstream_body(&f).contains(value))
    );
    finish(f).await;
}

#[tokio::test]
async fn invalid_on_guard_failure_is_a_400_field_error() {
    let f = fixture("privacy-gf-400", 95, None, json_wire(&ok_json())).await;
    let login_res = login(&f.router, PASSWORD).await;
    let cookie = cookie_from(&login_res);
    let csrf = csrf_for(&f.router, &cookie).await;
    for body in [
        r#"{"privacyFirewall":{"mode":"redact","onGuardFailure":"maybe"}}"#,
        r#"{"privacyFirewall":{"mode":"redact","onGuardFailure":7}}"#,
    ] {
        let res = f
            .router
            .clone()
            .oneshot(authed_request(
                Method::PATCH,
                "/api/settings",
                &cookie,
                &csrf,
                body,
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        let parsed: Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap();
        assert_eq!(parsed["error"], "invalid privacy policy");
        assert_eq!(parsed["field"], "onGuardFailure");
        assert!(parsed["ruleId"].is_null());
    }
    // A valid value is stored and returned by GET.
    let ok = f
        .router
        .clone()
        .oneshot(authed_request(
            Method::PATCH,
            "/api/settings",
            &cookie,
            &csrf,
            r#"{"privacyFirewall":{"mode":"redact","onGuardFailure":"fail_open"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let got = f
        .router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/settings",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    let parsed: Value =
        serde_json::from_slice(&to_bytes(got.into_body(), 1 << 20).await.unwrap()).unwrap();
    assert_eq!(parsed["privacyFirewall"]["onGuardFailure"], "fail_open");
    finish(f).await;
}

/// Called from the test above: its console line has another reason, so a parallel test would
/// break the line check there.
async fn a_scan_panic_sends_the_original_under_fail_open() {
    let policy = json!({"mode": "redact", "onGuardFailure": "fail_open"});
    let f = fixture(
        "privacy-panic-open",
        106,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let text = format!("__force_privacy_scan_panic__ {}", user_text());
    let reply = send_text(&f.router, false, &text).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(upstream.contains(EMAIL) && !upstream.contains("RTX_"));
    let rows = wait_for_rows(&f).await;
    assert_eq!(rows[0].1["privacy"]["guardError"]["reason"], "scan_panic");
    finish(f).await;
}
