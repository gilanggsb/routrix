//! Block, log-only, off and stream-count cases of the privacy gateway.

use super::*;

#[tokio::test]
async fn log_only_forwards_original_and_records_counts_only() {
    let f = fixture("privacy-log-only", 71, None, json_wire(&ok_json())).await;
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::OK);
    let upstream = f.hits.lock().unwrap().clone();
    assert_eq!(upstream.len(), 1);
    assert!(upstream[0].contains(EMAIL) && upstream[0].contains(NIK));

    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    let privacy = &rows[0].1["privacy"];
    assert_eq!(privacy["mode"], "log_only");
    assert_eq!(privacy["blocked"], false);
    let findings = privacy["findings"].as_object().unwrap();
    assert!(findings.keys().any(|k| k.starts_with("email:")));
    assert!(findings.keys().any(|k| k.starts_with("nik:")));
    assert!(findings.keys().any(|k| k.starts_with("card:")));
    assert!(findings.keys().any(|k| k.starts_with("credential:")));
    assert!(privacy["scanMs"].is_number());
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn block_returns_400_with_types_and_never_calls_upstream() {
    let policy = json!({"mode": "block", "categories": {"email": "block", "credential": "block", "phone": "log_only", "nik": "log_only", "card": "log_only", "ip": "log_only"}});
    let f = fixture("privacy-block", 72, Some(policy), json_wire(&ok_json())).await;
    let (status, body) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed["error"], "sensitive data blocked");
    assert_eq!(parsed["code"], "privacy_blocked");
    assert_eq!(parsed["types"], json!(["credential", "email"]));
    assert!(!planted().iter().any(|value| body.contains(value)));
    assert!(f.hits.lock().unwrap().is_empty());

    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, 400);
    assert_eq!(rows[0].1["privacy"]["blocked"], true);
    assert_eq!(rows[0].1["privacy"]["mode"], "block");
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn findings_only_in_log_only_categories_never_block() {
    let policy = json!({"mode": "block", "categories": {"credential": "block", "email": "log_only", "phone": "log_only", "nik": "log_only", "card": "log_only", "ip": "log_only"}});
    let f = fixture("privacy-partial", 73, Some(policy), json_wire(&ok_json())).await;
    let body = json!({
        "model": "openai/gpt-primary",
        "messages": [{"role": "user", "content": format!("mail {EMAIL} id {NIK}")}]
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
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(f.hits.lock().unwrap().len(), 1);
    let rows = details(&f.db).await;
    assert_eq!(rows[0].1["privacy"]["blocked"], false);
    assert!(!db_contains_planted(&f.db).await);
    finish(f).await;
}

#[tokio::test]
async fn off_mode_has_no_privacy_object() {
    let f = fixture(
        "privacy-off",
        74,
        Some(json!({"mode": "off"})),
        json_wire(&ok_json()),
    )
    .await;
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::OK);
    let rows = details(&f.db).await;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].1.get("privacy").is_none());
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

#[tokio::test]
async fn stream_records_privacy_counts_without_values() {
    let f = fixture("privacy-stream", 75, None, ok_sse()).await;
    let (status, _) = send(&f.router, true).await;
    assert_eq!(status, StatusCode::OK);
    let mut rows = details(&f.db).await;
    for _ in 0..50 {
        if !rows.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        rows = details(&f.db).await;
    }
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1["privacy"]["mode"], "log_only");
    assert!(rows[0].1["privacy"]["findings"].as_object().unwrap().len() >= 3);
    assert!(!db_contains_planted(&f.db).await);
    assert!(!console_contains_planted());
    finish(f).await;
}

/// A policy that cannot be loaded must never act as the default `log_only`.
#[tokio::test]
async fn unreadable_policy_rejects_and_recovers() {
    let policy = json!({"mode": "block", "categories": {"email": "block"}});
    let f = fixture(
        "privacy-unreadable",
        79,
        Some(policy),
        json_wire(&ok_json()),
    )
    .await;
    // The policy is not cached yet, so the first request has to read it.
    sqlx::query("ALTER TABLE settings RENAME TO settings_away")
        .execute(&f.db.pool)
        .await
        .unwrap();
    let (status, body) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!planted().iter().any(|value| body.contains(value)));
    assert!(f.hits.lock().unwrap().is_empty());

    // The failure is not cached: the stored mode is back without a settings save.
    sqlx::query("ALTER TABLE settings_away RENAME TO settings")
        .execute(&f.db.pool)
        .await
        .unwrap();
    let (status, body) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("privacy_blocked"));
    assert!(f.hits.lock().unwrap().is_empty());
    finish(f).await;
}

#[tokio::test]
async fn invalid_stored_policy_rejects_until_a_valid_one_is_saved() {
    let f = fixture("privacy-invalid", 80, None, json_wire(&ok_json())).await;
    set_policy(&f.db, json!({"mode": "off"})).await;
    sqlx::query(
        "UPDATE settings SET data = json_set(data, '$.privacyFirewall', 'garbage') WHERE id = 1",
    )
    .execute(&f.db.pool)
    .await
    .unwrap();
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(f.hits.lock().unwrap().is_empty());

    let login_response = login(&f.router, PASSWORD).await;
    let cookie = cookie_from(&login_response);
    let csrf = csrf_for(&f.router, &cookie).await;
    let saved = f
        .router
        .clone()
        .oneshot(authed_request(
            Method::PATCH,
            "/api/settings",
            &cookie,
            &csrf,
            r#"{"privacyFirewall":{"mode":"off"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let (status, _) = send(&f.router, false).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(f.hits.lock().unwrap().len(), 1);
    finish(f).await;
}
