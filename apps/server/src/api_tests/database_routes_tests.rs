use std::sync::Arc;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{
    api::{
        BACKUP_PASSPHRASE_HEADER, CLI_TOKEN_HEADER, ManualClock, REAUTH_PASSWORD_HEADER,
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

const PASSPHRASE: &str = "a long backup passphrase";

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
                .header(BACKUP_PASSPHRASE_HEADER, PASSPHRASE)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(export_res.status(), StatusCode::OK);
    let envelope = response_json(export_res).await;
    assert_eq!(envelope["format"], "routrix-encrypted-export-v2");
    let export_text = serde_json::to_string(&envelope).unwrap();
    assert!(!export_text.contains("issued-secret-api-key"));
    assert!(!export_text.contains("iv:tag:secret"));
    assert!(!export_text.contains("mitmSudoEncrypted"));

    // Local v1 bundle (sealed by this machine) still imports on the same machine.
    let exported = db.export_database(keys.as_ref()).await.unwrap();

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
    tampered["apiKeys"][0]["keyHash"] = Value::String("deadbeef".to_owned());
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
    assert!(
        db.resolve_api_key_for_request("issued-secret-api-key")
            .await
            .unwrap()
            .is_some()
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

fn passphrase_request(
    builder: axum::http::request::Builder,
    passphrase: Option<&str>,
) -> axum::http::request::Builder {
    match passphrase {
        Some(value) => builder.header(BACKUP_PASSPHRASE_HEADER, value),
        None => builder,
    }
}

#[tokio::test]
async fn export_v2_moves_provider_keys_between_machines_and_rejects_bad_passphrase() {
    // Machine A and machine B use different master keys.
    let root_a = temp_test_dir("api-db-v2-a");
    let db_a = Arc::new(Database::open(&root_a).await.unwrap());
    let keys_a = Arc::new(InMemoryKeyProvider::single(1, [42u8; 32]).unwrap());
    db_a.migrate(keys_a.as_ref()).await.unwrap();
    db_a.upsert_provider_connection(
        keys_a.as_ref(),
        &crate::db::ProviderConnectionInput {
            id: "conn-a".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "primary".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({"apiKey": "sk-provider-secret-value"}),
            created_at: "2026-12-09T00:00:00Z".to_owned(),
            updated_at: "2026-12-09T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    db_a.upsert_provider_node(
        keys_a.as_ref(),
        &crate::db::ProviderNodeInput {
            id: "node-a".to_owned(),
            node_type: "openai-compatible".to_owned(),
            name: "custom".to_owned(),
            data: json!({"baseUrl": "https://api.example.com/v1", "apiKey": "sk-node-secret-value"}),
            created_at: "2026-12-09T00:00:00Z".to_owned(),
            updated_at: "2026-12-09T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    db_a.insert_api_key(
        keys_a.as_ref(),
        "k1",
        "gateway-key-0123456789abcdef-0123456789",
        "primary",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();
    let router_a = production_router_with_persistence_and_mock_peer(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db_a.clone()),
        Some(keys_a.clone()),
        Arc::new(ManualClock::new(10_000)),
        "127.0.0.1:3010".parse().unwrap(),
    );
    let login_a = login(&router_a, PASSWORD).await;
    let cookie_a = cookie_from(&login_a);

    // Missing or short passphrase is refused before any export happens.
    for passphrase in [None, Some("short")] {
        let res = router_a
            .clone()
            .oneshot(
                passphrase_request(
                    Request::builder()
                        .uri("/api/settings/database")
                        .header("cookie", &cookie_a)
                        .header(CLI_TOKEN_HEADER, CLI_TOKEN),
                    passphrase,
                )
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    let export_res = router_a
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/database")
                .header("cookie", &cookie_a)
                .header(CLI_TOKEN_HEADER, CLI_TOKEN)
                .header(BACKUP_PASSPHRASE_HEADER, "a%20long%20backup%20passphrase")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(export_res.status(), StatusCode::OK);
    assert_eq!(
        export_res.headers().get("cache-control").unwrap(),
        "no-store"
    );
    let envelope = response_json(export_res).await;
    let text = envelope.to_string();
    assert!(!text.contains("sk-provider-secret-value"));
    assert!(!text.contains("sk-node-secret-value"));

    // The node secret is sealed at rest and redacted in API output.
    let stored = db_a.get_provider_node("node-a").await.unwrap().unwrap();
    let stored_key = stored.data["apiKey"].as_str().unwrap();
    assert!(stored_key.starts_with("rtxe:") && !stored_key.contains("sk-node-secret-value"));
    let nodes_res = router_a
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/provider-nodes")
                .header("cookie", &cookie_a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(nodes_res.status(), StatusCode::OK);
    let nodes_text = response_json(nodes_res).await.to_string();
    assert!(!nodes_text.contains("sk-node-secret-value") && !nodes_text.contains("rtxe:"));
    assert!(!text.contains("rtxe:v1:"));
    assert!(!text.contains("keyHash"));

    // Machine B: different master key, holds its own data.
    let root_b = temp_test_dir("api-db-v2-b");
    let db_b = Arc::new(Database::open(&root_b).await.unwrap());
    let keys_b = Arc::new(InMemoryKeyProvider::single(1, [7u8; 32]).unwrap());
    db_b.migrate(keys_b.as_ref()).await.unwrap();
    db_b.insert_api_key(
        keys_b.as_ref(),
        "kb",
        "other-machine-key-0123456789abcdef-01",
        "local",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();
    let router_b = production_router_with_persistence_and_mock_peer(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db_b.clone()),
        Some(keys_b.clone()),
        Arc::new(ManualClock::new(10_000)),
        "127.0.0.1:3010".parse().unwrap(),
    );
    let login_b = login(&router_b, PASSWORD).await;
    let cookie_b = cookie_from(&login_b);
    let csrf_b = csrf_for(&router_b, &cookie_b).await;

    let import = |passphrase: Option<&str>| {
        let mut request = authed_request(
            Method::POST,
            "/api/settings/database",
            &cookie_b,
            &csrf_b,
            &envelope.to_string(),
        );
        request
            .headers_mut()
            .insert(CLI_TOKEN_HEADER, CLI_TOKEN.parse().unwrap());
        if let Some(value) = passphrase {
            request
                .headers_mut()
                .insert(BACKUP_PASSPHRASE_HEADER, value.parse().unwrap());
        }
        request
    };

    // Wrong or missing passphrase: rejected, target DB unchanged.
    for passphrase in [Some("a wrong backup passphrase"), None, Some("short")] {
        let res = router_b.clone().oneshot(import(passphrase)).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        let body = response_json(res).await;
        if passphrase == Some("a wrong backup passphrase") {
            assert_eq!(
                body["error"],
                "backup passphrase is wrong or the backup is damaged"
            );
        }
    }
    assert!(
        db_b.resolve_api_key_for_request("other-machine-key-0123456789abcdef-01")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        db_b.get_provider_connection_decrypted(keys_b.as_ref(), "conn-a", false)
            .await
            .unwrap()
            .is_none()
    );

    // Right passphrase: provider key works on machine B (re-sealed with B's key).
    let res = router_b
        .clone()
        .oneshot(import(Some("a%20long%20backup%20passphrase")))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let record = db_b
        .get_provider_connection_decrypted(keys_b.as_ref(), "conn-a", false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(record.data["apiKey"], "sk-provider-secret-value");
    let node_b = db_b.get_provider_node("node-a").await.unwrap().unwrap();
    let node_b_key = node_b.data["apiKey"].as_str().unwrap();
    assert!(node_b_key.starts_with("rtxe:") && !node_b_key.contains("sk-node-secret-value"));
    assert!(
        db_b.resolve_api_key_for_request("gateway-key-0123456789abcdef-0123456789")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        db_b.resolve_api_key_for_request("other-machine-key-0123456789abcdef-01")
            .await
            .unwrap()
            .is_none()
    );

    db_a.close().await;
    db_b.close().await;
    let _ = std::fs::remove_dir_all(&root_a);
    let _ = std::fs::remove_dir_all(&root_b);
}

#[tokio::test]
async fn database_import_over_limit_returns_413_backup_error() {
    let root = temp_test_dir("api-db-too-large");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys = Arc::new(InMemoryKeyProvider::single(1, [9u8; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let router = production_router_with_persistence_and_mock_peer(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys.clone()),
        Arc::new(ManualClock::new(10_000)),
        "127.0.0.1:3010".parse().unwrap(),
    );
    let login_res = login(&router, PASSWORD).await;
    let cookie = cookie_from(&login_res);
    let csrf = csrf_for(&router, &cookie).await;

    let oversized = format!(
        r#"{{"ciphertext":"{}"}}"#,
        "a".repeat(crate::shared::http::MAX_DATABASE_IMPORT_BYTES)
    );
    let mut request = authed_request(
        Method::POST,
        "/api/settings/database",
        &cookie,
        &csrf,
        &oversized,
    );
    request
        .headers_mut()
        .insert(REAUTH_PASSWORD_HEADER, PASSWORD.parse().unwrap());
    let res = router.oneshot(request).await.unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body = response_json(res).await;
    assert_eq!(body["error"], "backup exceeds the 32 MiB size limit");

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
