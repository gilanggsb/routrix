use std::sync::Arc;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{
    api::{
        CLI_TOKEN_HEADER, ManualClock, REAUTH_PASSWORD_HEADER,
        production_router_with_persistence_and_mock_peer,
    },
    auth::CookieTransport,
    db::Database,
    keys::InMemoryKeyProvider,
};

use super::helpers::{
    CLI_TOKEN, PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, response_json,
    temp_test_dir,
};

#[tokio::test]
async fn database_routes_enforce_reauth_csrf_redaction_and_atomic_import() {
    let root = temp_test_dir("api-db");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys = Arc::new(InMemoryKeyProvider::single(1, [42u8; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    db.set_mitm_sudo_encrypted_for_test("iv:tag:secret")
        .await
        .unwrap();
    db.insert_api_key(
        keys.as_ref(),
        "k1",
        "issued-secret-api-key",
        "primary",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();

    let clock = Arc::new(ManualClock::new(10_000));
    let router = production_router_with_persistence_and_mock_peer(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys.clone()),
        clock,
        "127.0.0.1:3010".parse().unwrap(),
    );
    let login_res = login(&router, PASSWORD).await;
    assert_eq!(login_res.status(), StatusCode::OK);
    let cookie = cookie_from(&login_res);
    let csrf = csrf_for(&router, &cookie).await;

    // Settings GET projects boolean only; PATCH rejects raw mitm fields and updates safely.
    let settings_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(settings_res.status(), StatusCode::OK);
    let settings_body = response_json(settings_res).await;
    assert_eq!(settings_body["mitmSudoConfigured"], true);
    assert!(settings_body.get("mitmSudoEncrypted").is_none());

    let bad_patch = authed_request(
        Method::PATCH,
        "/api/settings",
        &cookie,
        &csrf,
        r#"{"mitmSudoEncrypted":"forged"}"#,
    );
    assert_eq!(
        router.clone().oneshot(bad_patch).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    // Database GET export rejects anonymous, missing/wrong/duplicate/mixed reauth.
    for req in [
        Request::builder()
            .uri("/api/settings/database")
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/api/settings/database")
            .header(CLI_TOKEN_HEADER, CLI_TOKEN)
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/api/settings/database")
            .header("cookie", &cookie)
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/api/settings/database")
            .header("cookie", &cookie)
            .header(CLI_TOKEN_HEADER, "")
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/api/settings/database")
            .header("cookie", &cookie)
            .header(CLI_TOKEN_HEADER, "wrong-cli-token")
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/api/settings/database")
            .header("cookie", &cookie)
            .header(CLI_TOKEN_HEADER, CLI_TOKEN)
            .header(CLI_TOKEN_HEADER, CLI_TOKEN)
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/api/settings/database")
            .header("cookie", &cookie)
            .header(CLI_TOKEN_HEADER, CLI_TOKEN)
            .header(REAUTH_PASSWORD_HEADER, PASSWORD)
            .body(Body::empty())
            .unwrap(),
    ] {
        let res = router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    let export_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/database")
                .header("cookie", &cookie)
                .header(CLI_TOKEN_HEADER, CLI_TOKEN)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(export_res.status(), StatusCode::OK);
    let exported = response_json(export_res).await;
    let export_text = serde_json::to_string(&exported).unwrap();
    assert!(!export_text.contains("issued-secret-api-key"));
    assert!(!export_text.contains("iv:tag:secret"));
    assert!(!export_text.contains("mitmSudoEncrypted"));

    // POST import requires CSRF and re-auth BEFORE body parsing.
    let mut malformed_no_reauth =
        authed_request(Method::POST, "/api/settings/database", &cookie, &csrf, "{");
    malformed_no_reauth
        .headers_mut()
        .insert("content-type", "text/plain".parse().unwrap());
    assert_eq!(
        router
            .clone()
            .oneshot(malformed_no_reauth)
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Tampered export fails atomically and leaves live DB unchanged.
    let mut tampered = exported.clone();
    tampered["apiKeys"][0]["key"] = Value::String("rtxe:v1:00000001:deadbeef".to_owned());
    let mut tampered_req = authed_request(
        Method::POST,
        "/api/settings/database",
        &cookie,
        &csrf,
        &tampered.to_string(),
    );
    tampered_req
        .headers_mut()
        .insert(REAUTH_PASSWORD_HEADER, PASSWORD.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(tampered_req).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    // Tampered providerConnection ciphertext also returns 400 and leaves DB unchanged.
    let mut tampered_conn = exported.clone();
    tampered_conn["providerConnections"] = json!([{
        "id": "c-bad",
        "provider": "openai",
        "authType": "apikey",
        "name": "bad",
        "data": {"apiKey": "rtxe:v1:00000001:deadbeef"},
        "createdAt": "2026-12-09T00:00:00Z",
        "updatedAt": "2026-12-09T00:00:00Z"
    }]);
    let mut tampered_conn_req = authed_request(
        Method::POST,
        "/api/settings/database",
        &cookie,
        &csrf,
        &tampered_conn.to_string(),
    );
    tampered_conn_req
        .headers_mut()
        .insert(REAUTH_PASSWORD_HEADER, PASSWORD.parse().unwrap());
    assert_eq!(
        router
            .clone()
            .oneshot(tampered_conn_req)
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        db.get_api_key_decrypted(keys.as_ref(), "k1", false)
            .await
            .unwrap()
            .as_deref(),
        Some("issued-secret-api-key")
    );

    // Valid POST import succeeds and preserves target mitmSudoConfigured.
    let mut import_req = authed_request(
        Method::POST,
        "/api/settings/database",
        &cookie,
        &csrf,
        &exported.to_string(),
    );
    import_req
        .headers_mut()
        .insert(CLI_TOKEN_HEADER, CLI_TOKEN.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(import_req).await.unwrap().status(),
        StatusCode::OK
    );
    let settings_after = db.get_settings_projected().await.unwrap();
    assert_eq!(settings_after["mitmSudoConfigured"], true);

    // Alias persists durably via SQLite.
    let put_alias = authed_request(
        Method::PUT,
        "/api/models/alias",
        &cookie,
        &csrf,
        r#"{"alias":"fast","model":"model-a"}"#,
    );
    assert_eq!(
        router.clone().oneshot(put_alias).await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(
        db.get_alias("fast").await.unwrap().as_deref(),
        Some("model-a")
    );

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
