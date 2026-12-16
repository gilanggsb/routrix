use super::*;
use axum::{http::header, response::IntoResponse};

fn assert_security_headers(response: &axum::response::Response) {
    let headers = response.headers();
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(headers["x-frame-options"], "DENY");
    let csp = headers["content-security-policy"].to_str().unwrap();
    for directive in [
        "default-src 'self'",
        "object-src 'none'",
        "base-uri 'self'",
        "form-action 'self'",
        "frame-ancestors 'none'",
    ] {
        assert!(csp.contains(directive), "missing {directive} in {csp}");
    }
    assert!(!headers.contains_key("strict-transport-security"));
    for directive in ["script-src", "style-src"] {
        let value = csp
            .split(';')
            .map(str::trim)
            .find(|part| part.starts_with(directive))
            .unwrap_or_else(|| panic!("missing {directive} in {csp}"));
        assert!(
            !value.contains("'unsafe-inline'"),
            "{directive} allows unsafe-inline: {value}"
        );
    }
}

async fn get_response(router: Router, uri: &str) -> axum::response::Response {
    router
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

fn frontend_fixture(name: &str) -> PathBuf {
    let dir = temp_root(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("index.html"), "<html></html>").unwrap();
    dir
}

#[tokio::test]
async fn static_and_missing_assets_carry_security_headers() {
    let dir = frontend_fixture("sec-static");
    let router = app_in(&dir);
    let index = get_response(router.clone(), "/index.html").await;
    assert_eq!(index.status(), StatusCode::OK);
    assert_security_headers(&index);
    let missing = get_response(router, "/nope.js").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_security_headers(&missing);
    let _ = fs::remove_dir_all(dir);
}

#[tokio::test]
async fn api_and_health_responses_carry_security_headers() {
    let dir = frontend_fixture("sec-api");
    let router = app_in(&dir);
    for uri in ["/api/auth/session", "/health"] {
        let response = get_response(router.clone(), uri).await;
        assert_security_headers(&response);
    }
    let _ = fs::remove_dir_all(dir);
}

#[tokio::test]
async fn streaming_responses_carry_security_headers_and_keep_streaming() {
    let sse = || async {
        (
            [(header::CONTENT_TYPE, "text/event-stream")],
            "data: hello\n\n",
        )
            .into_response()
    };
    let router = with_security_headers(Router::new().route("/stream", get(sse)));
    let response = get_response(router, "/stream").await;
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    assert_security_headers(&response);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&body[..], b"data: hello\n\n");
}

#[tokio::test]
async fn existing_headers_are_not_overridden() {
    let handler = || async { ([(header::X_FRAME_OPTIONS, "SAMEORIGIN")], "ok") };
    let router = with_security_headers(Router::new().route("/x", get(handler)));
    let response = get_response(router, "/x").await;
    assert_eq!(response.headers()[header::X_FRAME_OPTIONS], "SAMEORIGIN");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
}

#[tokio::test]
async fn csp_script_src_uses_build_hashes_from_frontend_dir() {
    let dir = frontend_fixture("sec-hashes");
    fs::write(
        dir.join("csp-hashes.json"),
        r#"{"scriptHashes": ["sha256-abc+/=", "sha256-bad value", "nope"],
            "styleAttrHashes": ["sha256-def+/="]}"#,
    )
    .unwrap();
    let response = get_response(app_in(&dir), "/index.html").await;
    assert_security_headers(&response);
    let csp = response.headers()["content-security-policy"]
        .to_str()
        .unwrap();
    assert!(csp.contains("script-src 'self' 'sha256-abc+/=';"), "{csp}");
    assert!(!csp.contains("bad value") && !csp.contains("nope"), "{csp}");
    assert!(
        csp.contains("style-src-attr 'unsafe-hashes' 'sha256-def+/=';"),
        "{csp}"
    );
    assert!(csp.contains("style-src 'self';"), "{csp}");
    let _ = fs::remove_dir_all(dir);
}
