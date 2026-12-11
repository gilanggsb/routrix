use axum::http::{HeaderValue, Method, StatusCode, header::CONTENT_TYPE};
use tower::ServiceExt;

use crate::api::{DASHBOARD_AUTH_HEADER, DashboardAuthVerifier, router};

use super::helpers::{TOKEN, fixture_router, request, response_json, verifier};

#[tokio::test]
async fn invalid_encoding_and_duplicates_are_denied_through_routes() {
    let invalid = HeaderValue::from_bytes(&[0xff]).unwrap();
    for values in [
        vec![invalid.clone()],
        vec![HeaderValue::from_static(TOKEN), invalid.clone()],
        vec![invalid.clone(), HeaderValue::from_static(TOKEN)],
    ] {
        let mut req = request(
            Method::POST,
            "/api/dashboard/chat/completions",
            None,
            r#"{"requireLogin":true}"#,
        );
        for value in values {
            req.headers_mut().append(DASHBOARD_AUTH_HEADER, value);
        }
        let response = fixture_router().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn auth_precedes_malformed_or_unsupported_body() {
    for token in [None, Some("forged")] {
        let mut req = request(Method::POST, "/api/dashboard/chat/completions", token, "{");
        req.headers_mut().remove(CONTENT_TYPE);
        let response = fixture_router().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let mut req = request(
        Method::POST,
        "/api/dashboard/chat/completions",
        Some(TOKEN),
        "{",
    );
    req.headers_mut().remove(CONTENT_TYPE);
    let response = router(verifier()).oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn fixture_chat_success_and_production_unavailable_are_route_level() {
    let body = r#"{"requireLogin":false,"modelAlias":"fast"}"#;
    let response = fixture_router()
        .oneshot(request(
            Method::POST,
            "/api/dashboard/chat/completions",
            Some(TOKEN),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json = response_json(response).await;
    assert_eq!(json["synthetic"], true);
    assert!(json["provider"].is_null());

    let response = router(verifier())
        .oneshot(request(
            Method::POST,
            "/api/dashboard/chat/completions",
            Some(TOKEN),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn missing_invalid_and_duplicate_auth_are_401_routes() {
    for token in [None, Some("forged"), Some("")] {
        let response = fixture_router()
            .oneshot(request(
                Method::POST,
                "/api/dashboard/chat/completions",
                token,
                r#"{"requireLogin":true}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let mut duplicate = request(
        Method::POST,
        "/api/dashboard/chat/completions",
        Some(TOKEN),
        r#"{"requireLogin":true}"#,
    );
    duplicate
        .headers_mut()
        .append(DASHBOARD_AUTH_HEADER, HeaderValue::from_static(TOKEN));
    assert_eq!(
        fixture_router().oneshot(duplicate).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn unconfigured_and_cli_domain_fail_closed() {
    let body = r#"{"requireLogin":true}"#;
    let response = router(DashboardAuthVerifier::unconfigured())
        .oneshot(request(
            Method::POST,
            "/api/dashboard/chat/completions",
            Some("anything"),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let response = fixture_router()
        .oneshot(request(
            Method::POST,
            "/api/dashboard/chat/completions",
            Some("configured-token"),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn strict_chat_schema_rejects_invalid_shapes() {
    for body in [
        "null",
        "[]",
        "{}",
        r#"{"requireLogin":null}"#,
        r#"{"requireLogin":"false"}"#,
        r#"{"requireLogin":false,"modelAlias":null}"#,
        r#"{"requireLogin":false,"modelAlias":""}"#,
        r#"{"requireLogin":false,"modelAlias":1}"#,
        r#"{"requireLogin":false,"unknown":true}"#,
    ] {
        let response = fixture_router()
            .oneshot(request(
                Method::POST,
                "/api/dashboard/chat/completions",
                Some(TOKEN),
                body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "body={body}");
    }
}

#[tokio::test]
async fn alias_put_get_share_state_and_support_same_and_overwrite() {
    let router = fixture_router();
    for body in [
        r#"{"alias":"fast","model":"model-a"}"#,
        r#"{"alias":"fast","model":"model-a"}"#,
        r#"{"alias":"fast","model":"model-b"}"#,
    ] {
        let response = router
            .clone()
            .oneshot(request(Method::PUT, "/api/models/alias", Some(TOKEN), body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
    let response = router
        .oneshot(request(
            Method::GET,
            "/api/models/alias/fast",
            Some(TOKEN),
            "",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["model"], "model-b");
}

#[tokio::test]
async fn alias_auth_validation_and_unknown_are_route_level() {
    let router = fixture_router();
    for method in [Method::PUT, Method::GET] {
        let uri = if method == Method::PUT {
            "/api/models/alias"
        } else {
            "/api/models/alias/fast"
        };
        let response = router
            .clone()
            .oneshot(request(
                method,
                uri,
                None,
                r#"{"alias":"fast","model":"m"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    for body in [
        "{",
        r#"{"alias":"","model":"m"}"#,
        r#"{"alias":"a","model":""}"#,
        r#"{"alias":"a","model":"m","extra":1}"#,
    ] {
        let response = router
            .clone()
            .oneshot(request(Method::PUT, "/api/models/alias", Some(TOKEN), body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    let response = router
        .oneshot(request(
            Method::GET,
            "/api/models/alias/unknown",
            Some(TOKEN),
            "",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[test]
fn dashboard_verifier_debug_does_not_echo_token() {
    let output = format!("{:?}", verifier());
    assert!(!output.contains(TOKEN));
    assert!(output.contains("REDACTED"));
}
