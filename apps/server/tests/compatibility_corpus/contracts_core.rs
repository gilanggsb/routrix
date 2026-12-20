use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::json;
use server::db::Database;
use tower::ServiceExt;

use super::helpers::{ORIGIN_VALUE, PASSWORD, cookie_from, response_json, session_json_req};

pub(super) async fn verify_health_and_removed_routes(router: &Router) {
    let health = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::NO_CONTENT);

    let req_login = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings/require-login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(req_login["requireLogin"], true);
    assert_eq!(req_login["defaultPassword"], false);

    for removed in [
        "/api/auth/status",
        "/api/auth/reset-password",
        "/api/init",
        "/api/shutdown",
        "/api/version/shutdown",
        "/api/version/update",
        "/api/settings/proxy-test",
        "/api/cli-tools/antigravity-mitm",
        "/api/cli-tools/antigravity-mitm/alias",
    ] {
        let method = if removed.contains("status")
            || removed.contains("init")
            || removed.contains("antigravity-mitm")
        {
            Method::GET
        } else {
            Method::POST
        };
        let res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(removed)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NOT_FOUND,
            "removed route {removed} must stay closed"
        );
    }
}

pub(super) async fn login_and_get_csrf(router: &Router) -> (String, String) {
    let bad_login = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .body(Body::from(r#"{"password":"wrong-password"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_login.status(), StatusCode::UNAUTHORIZED);

    let ok_login = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_login.status(), StatusCode::OK);
    let cookie = cookie_from(&ok_login);

    let session_body = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(session_body["authenticated"], true);
    assert_eq!(session_body["origin"], ORIGIN_VALUE);

    let csrf_body = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/csrf")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let csrf = csrf_body["csrfToken"].as_str().unwrap().to_owned();
    (cookie, csrf)
}

pub(super) async fn verify_models_and_api_keys(
    router: &Router,
    db: &Database,
    cookie: &str,
    csrf: &str,
) {
    let no_csrf_models = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/models")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .header(header::COOKIE, cookie)
                .body(Body::from(r#"{"alias":"fast","model":"openai/gpt-4o"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(no_csrf_models.status(), StatusCode::UNAUTHORIZED);

    let put_models = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/models",
            cookie,
            csrf,
            json!({"alias": "fast", "model": "openai/gpt-4o"}),
        ))
        .await
        .unwrap();
    assert_eq!(put_models.status(), StatusCode::OK);
    assert_eq!(
        db.get_alias("fast").await.unwrap().as_deref(),
        Some("openai/gpt-4o")
    );
    assert_eq!(db.get_alias("openai/gpt-4o").await.unwrap(), None);

    let post_key = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/keys",
            cookie,
            csrf,
            json!({
                "id": "k-corpus",
                "name": "Corpus Key",
                "plaintextKey": "sk-corpus-secret-1-padded-for-min-length-32",
                "accessRestricted": true,
                "accessAllow": ["openai/*", "fast"]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(post_key.status(), StatusCode::CREATED);
    let post_key_txt = String::from_utf8(
        to_bytes(post_key.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!post_key_txt.contains("sk-corpus-secret-1-padded-for-min-length-32"));
}
