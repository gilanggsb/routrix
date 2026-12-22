//! Request-side redaction: placeholders upstream, guard failure, shadow mode.

use super::request_fixtures::*;
use super::*;

#[tokio::test]
async fn redact_sends_placeholders_upstream() {
    for (name, key_byte, stream, wire) in [
        ("privacy-redact-json", 81u8, false, json_wire(&ok_json())),
        ("privacy-redact-sse", 82u8, true, ok_sse()),
    ] {
        let f = fixture(name, key_byte, Some(redact_all()), wire).await;
        let reply = send_text(&f.router, stream, &user_text()).await;
        assert_eq!(reply.status, StatusCode::OK);
        let upstream = upstream_body(&f);
        assert!(!planted().iter().any(|value| upstream.contains(value)));
        for placeholder in ["<RTX_EMAIL_1>", "<RTX_NIK_1_0001>", "<RTX_CARD_1_1111>"] {
            assert!(upstream.contains(placeholder));
        }
        assert!(upstream.contains("<RTX_SECRET_1>"));
        let header = reply.header.expect("privacy header");
        assert!(header.starts_with("redacted=4;"));
        assert!(header.ends_with("restored=0;unresolved=0"));
        let rows = wait_for_rows(&f).await;
        assert_eq!(rows[0].1["privacy"]["redacted"], 4);
        assert!(rows[0].1["privacy"].get("guardError").is_none());
        assert!(!db_contains_planted(&f.db).await);
        assert!(!console_contains_planted());
        finish(f).await;
    }
}

#[tokio::test]
async fn guard_failure_returns_500_and_sends_nothing() {
    let f = fixture(
        "privacy-guard-500",
        83,
        Some(redact_all()),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("{GUARD_MARKER} {}", user_text())).await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    let parsed: Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(parsed["error"], "privacy check failed");
    assert_eq!(parsed["code"], "privacy_internal_error");
    assert!(
        parsed["requestId"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    );
    assert!(!planted().iter().any(|value| reply.body.contains(value)));
    assert!(f.hits.lock().unwrap().is_empty());

    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, 500);
    let error = &rows[0].1["privacy"]["guardError"];
    assert_eq!(error["stage"], "guard");
    assert_eq!(error["reason"], "roundtrip_mismatch");
    assert_eq!(error["field"], "messages[0].content");
    assert_eq!(rows[0].1["request"]["requestId"], parsed["requestId"]);
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn guard_failure_is_logged_without_values() {
    let f = fixture(
        "privacy-guard-log",
        84,
        Some(redact_all()),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &format!("{GUARD_MARKER} {}", user_text())).await;
    let parsed: Value = serde_json::from_str(&reply.body).unwrap();
    let request_id = parsed["requestId"].as_str().unwrap().to_owned();
    let lines: Vec<String> = console_log()
        .snapshot()
        .iter()
        .filter_map(|entry| serde_json::to_string(entry).ok())
        .filter(|line| line.contains(&request_id) && line.contains("privacy check failed"))
        .collect();
    assert_eq!(lines.len(), 1);
    for part in [
        "\"warn\"",
        "stage=guard",
        "reason=roundtrip_mismatch",
        "field=messages[0].content",
    ] {
        assert!(lines[0].contains(part));
    }
    assert!(!planted().iter().any(|value| lines[0].contains(value)));
    finish(f).await;
}

#[tokio::test]
async fn log_only_shadow_sends_original_and_records_result() {
    let f = fixture("privacy-shadow-ok", 85, None, json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(upstream.contains(EMAIL) && upstream.contains(NIK) && upstream.contains(CARD));
    assert!(!upstream.contains("RTX_"));
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=0;restored=0;unresolved=0")
    );
    let rows = details(&f.db).await;
    assert_eq!(rows[0].1["privacy"]["shadow"], json!({"ok": true}));
    assert!(rows[0].1["privacy"].get("redacted").is_none());
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;

    // A shadow failure never rejects the request: the original is still sent, and the
    // failure is recorded and logged.
    let f = fixture("privacy-shadow-fail", 86, None, json_wire(&ok_json())).await;
    let reply = send_text(&f.router, false, &format!("{GUARD_MARKER} {}", user_text())).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(upstream_body(&f).contains(EMAIL));
    let rows = details(&f.db).await;
    let shadow = &rows[0].1["privacy"]["shadow"];
    assert_eq!(shadow["ok"], false);
    assert_eq!(shadow["reason"], "roundtrip_mismatch");
    assert!(rows[0].1["privacy"].get("guardError").is_none());
    assert!(
        console_log()
            .snapshot()
            .iter()
            .filter_map(|entry| serde_json::to_string(entry).ok())
            .any(|line| line.contains("shadow redaction check failed")
                && line.contains("reason=roundtrip_mismatch"))
    );
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn log_only_categories_are_not_rewritten_and_no_hint_is_added() {
    let policy = json!({"mode": "redact", "categories": {"email": "log_only", "nik": "log_only", "card": "log_only", "credential": "log_only", "phone": "log_only", "ip": "log_only"}});
    let f = fixture(
        "privacy-redact-logonly-cats",
        87,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    let reply = send_text(&f.router, false, &user_text()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let upstream = upstream_body(&f);
    assert!(upstream.contains(EMAIL));
    assert!(!upstream.contains("RTX_"));
    assert_eq!(
        reply.header.as_deref(),
        Some("redacted=0;restored=0;unresolved=0")
    );
    finish(f).await;
}
