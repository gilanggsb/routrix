use std::sync::Arc;

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header::ORIGIN},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{api::ManualClock, auth::CookieTransport, shared::http::CSRF_HEADER};

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, production_test_router,
    setup_outbound_db_router,
};

#[tokio::test]
async fn bulk_delete_aliases_endpoint_enforces_auth_validation_and_contract() {
    let (root, _db, _keys, router) = setup_outbound_db_router(
        "api-bulk-delete-aliases",
        0x55u8,
        1_765_340_000,
        "127.0.0.1:4325",
        vec![],
        vec![],
    )
    .await;

    // 401 without session.
    let unauth = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/models/alias/bulk-delete")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"aliases":["openai/a"]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    // 401 without CSRF or Origin (authorize_mutation denies uniformly with 401).
    let mut no_csrf = authed_request(
        Method::POST,
        "/api/models/alias/bulk-delete",
        &cookie,
        &csrf,
        r#"{"aliases":["openai/a"]}"#,
    );
    no_csrf.headers_mut().remove(CSRF_HEADER);
    assert_eq!(
        router.clone().oneshot(no_csrf).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let mut no_origin = authed_request(
        Method::POST,
        "/api/models/alias/bulk-delete",
        &cookie,
        &csrf,
        r#"{"aliases":["openai/a"]}"#,
    );
    no_origin.headers_mut().remove(ORIGIN);
    assert_eq!(
        router.clone().oneshot(no_origin).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let send = async |method: Method, uri: &str, body: Value| {
        let resp = router
            .clone()
            .oneshot(authed_request(
                method,
                uri,
                &cookie,
                &csrf,
                &body.to_string(),
            ))
            .await
            .unwrap();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 256 * 1024).await.unwrap();
        (
            status,
            serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
        )
    };

    // 400 validation cases.
    let too_many: Vec<String> = (0..501).map(|i| format!("m/{i}")).collect();
    for bad in [
        json!({}),
        json!({ "aliases": [] }),
        json!({ "aliases": ["   "] }),
        json!({ "aliases": [123] }),
        json!({ "aliases": ["openai/a"], "extra": true }),
        json!({ "aliases": ["openai/a"], "cleanupReferences": "yes" }),
        json!({ "aliases": too_many }),
    ] {
        let (status, _) = send(Method::POST, "/api/models/alias/bulk-delete", bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    // Seed models, aliases, and combo.
    for m in ["openai/a", "openai/b", "openai/c"] {
        let (status, _) = send(
            Method::PUT,
            "/api/models",
            json!({ "alias": m, "model": m }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, _) = send(
        Method::PUT,
        "/api/models",
        json!({ "alias": "short-a", "model": "openai/a" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        Method::PUT,
        "/api/models",
        json!({ "alias": "short-b", "model": "openai/b" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        Method::POST,
        "/api/combos",
        json!({
            "id": "combo-1",
            "name": "smart",
            "kind": "fallback",
            "models": ["openai/a", "short-b", "openai/c"]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // cleanupReferences omitted (defaults false): combo and short-a stay untouched.
    let (status, body) = send(
        Method::POST,
        "/api/models/alias/bulk-delete",
        json!({ "aliases": ["openai/a", "openai/a", "openai/missing"] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "deleted": ["openai/a"],
            "deletedCount": 1,
            "notFound": ["openai/missing"],
            "removedAliases": [],
            "updatedCombos": []
        })
    );
    let (_, models) = send(Method::GET, "/api/models", json!({})).await;
    assert_eq!(models["aliases"]["short-a"], "openai/a");
    let (_, combos) = send(Method::GET, "/api/combos", json!({})).await;
    assert_eq!(
        combos["combos"][0]["models"],
        json!(["openai/a", "short-b", "openai/c"])
    );

    // cleanupReferences true: removes short-b and drops it from combo smart.
    let (status, body) = send(
        Method::POST,
        "/api/models/alias/bulk-delete",
        json!({ "aliases": ["openai/b"], "cleanupReferences": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "deleted": ["openai/b"],
            "deletedCount": 1,
            "notFound": [],
            "removedAliases": ["short-b"],
            "updatedCombos": ["smart"]
        })
    );
    let (_, models) = send(Method::GET, "/api/models", json!({})).await;
    assert!(models["aliases"].get("short-b").is_none());
    let (_, combos) = send(Method::GET, "/api/combos", json!({})).await;
    assert_eq!(
        combos["combos"][0]["models"],
        json!(["openai/a", "openai/c"])
    );

    // 503 when database is unavailable.
    let no_db_router = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        Arc::new(ManualClock::new(1_765_340_000)),
        "127.0.0.1:4326",
    );
    let no_db_cookie = cookie_from(&login(&no_db_router, PASSWORD).await);
    let no_db_csrf = csrf_for(&no_db_router, &no_db_cookie).await;
    let unavailable = no_db_router
        .oneshot(authed_request(
            Method::POST,
            "/api/models/alias/bulk-delete",
            &no_db_cookie,
            &no_db_csrf,
            r#"{"aliases":["openai/a"]}"#,
        ))
        .await
        .unwrap();
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

    let _ = std::fs::remove_dir_all(&root);
}
