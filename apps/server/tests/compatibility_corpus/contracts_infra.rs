use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderValue, Method, Request, StatusCode, header},
};
use serde_json::json;
use server::{
    api::{BACKUP_PASSPHRASE_HEADER, REAUTH_PASSWORD_HEADER},
    db::Database,
};
use tower::ServiceExt;

use super::helpers::{PASSWORD, response_json, session_json_req};

pub(super) async fn verify_settings_and_database_routes(
    router: &Router,
    db: &Database,
    cookie: &str,
    csrf: &str,
) {
    db.set_mitm_sudo_encrypted_for_test("rtxe:v1:opaque-ciphertext")
        .await
        .unwrap();
    let settings_json = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(settings_json["mitmSudoConfigured"], true);
    assert!(settings_json.get("mitmSudoPassword").is_none());

    let db_export_no_reauth = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/database")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(db_export_no_reauth.status(), StatusCode::UNAUTHORIZED);

    let db_export_ok = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/database")
                .header(header::COOKIE, cookie)
                .header(REAUTH_PASSWORD_HEADER, PASSWORD)
                .header(BACKUP_PASSPHRASE_HEADER, "corpus backup passphrase")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(db_export_ok.status(), StatusCode::OK);
    let export_text = String::from_utf8(
        to_bytes(db_export_ok.into_body(), 256 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!export_text.contains("sk-upstream-secret-2"));
    assert!(!export_text.contains("sk-corpus-secret-1-padded-for-min-length-32"));
    assert!(!export_text.contains("proxy-secret-updated"));

    let mut bad_import = session_json_req(
        Method::POST,
        "/api/settings/database",
        cookie,
        csrf,
        json!({"schemaVersion": 999}),
    );
    bad_import
        .headers_mut()
        .insert(REAUTH_PASSWORD_HEADER, HeaderValue::from_static(PASSWORD));
    assert_eq!(
        router.clone().oneshot(bad_import).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert!(
        db.get_provider_connection_redacted("p-good")
            .await
            .unwrap()
            .is_some()
    );
}
