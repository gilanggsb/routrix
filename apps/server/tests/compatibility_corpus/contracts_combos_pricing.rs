use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use serde_json::json;
use tower::ServiceExt;

use super::helpers::{response_json, session_json_req};

pub(super) async fn verify_combos_keys_aliases_and_pricing(
    router: &Router,
    cookie: &str,
    csrf: &str,
) {
    let combo_post = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/combos",
            cookie,
            csrf,
            json!({
                "id": "combo-1",
                "name": "default-combo",
                "kind": "fallback",
                "models": ["fast"]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(combo_post.status(), StatusCode::CREATED);
    let combo_post_json = response_json(combo_post).await;
    assert!(combo_post_json["combo"]["createdAt"].as_str().is_some());

    let combo_get = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/combos/combo-1")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(combo_get.status(), StatusCode::OK);

    let combo_put = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/combos/combo-1",
            cookie,
            csrf,
            json!({
                "name": "updated-combo",
                "kind": "round-robin",
                "models": ["fast", "openai/gpt-4o"]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(combo_put.status(), StatusCode::OK);

    let key_put = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/keys/k-corpus",
            cookie,
            csrf,
            json!({
                "name": "Renamed Corpus Key",
                "isActive": true
            }),
        ))
        .await
        .unwrap();
    assert_eq!(key_put.status(), StatusCode::OK);
    let key_put_json = response_json(key_put).await;
    assert_eq!(key_put_json["apiKey"]["name"], "Renamed Corpus Key");
    assert!(key_put_json["apiKey"].get("plaintextKey").is_none());

    let put_alias = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/models/alias",
            cookie,
            csrf,
            json!({"alias": "temp-alias", "model": "openai/gpt-4o-mini"}),
        ))
        .await
        .unwrap();
    assert_eq!(put_alias.status(), StatusCode::OK);

    let get_alias = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/models/alias/temp-alias")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_alias.status(), StatusCode::OK);

    let del_alias_body = router
        .clone()
        .oneshot(session_json_req(
            Method::DELETE,
            "/api/models/alias",
            cookie,
            csrf,
            json!({"alias": "temp-alias"}),
        ))
        .await
        .unwrap();
    assert_eq!(del_alias_body.status(), StatusCode::OK);

    verify_pricing_and_cleanup_routes(router, cookie, csrf).await;
}

async fn verify_pricing_and_cleanup_routes(router: &Router, cookie: &str, csrf: &str) {
    let pricing_unauth = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/pricing")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pricing_unauth.status(), StatusCode::UNAUTHORIZED);

    let pricing_get = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/pricing")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pricing_get.status(), StatusCode::OK);

    let pricing_patch = router
        .clone()
        .oneshot(session_json_req(
            Method::PATCH,
            "/api/pricing",
            cookie,
            csrf,
            json!({"rates": {"openai/gpt-4o": {"input": 3.0, "output": 12.0}}}),
        ))
        .await
        .unwrap();
    assert_eq!(pricing_patch.status(), StatusCode::OK);

    let pricing_del = router
        .clone()
        .oneshot(session_json_req(
            Method::DELETE,
            "/api/pricing",
            cookie,
            csrf,
            json!({"model": "openai/gpt-4o"}),
        ))
        .await
        .unwrap();
    assert_eq!(pricing_del.status(), StatusCode::OK);

    let pool_test_missing = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/proxy-pools/nonexistent/test",
            cookie,
            csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(pool_test_missing.status(), StatusCode::NOT_FOUND);

    let _ = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/models/alias",
            cookie,
            csrf,
            json!({"alias": "temp-alias-2", "model": "openai/gpt-4o-mini"}),
        ))
        .await
        .unwrap();
    let del_alias_path = router
        .clone()
        .oneshot(session_json_req(
            Method::DELETE,
            "/api/models/alias/temp-alias-2",
            cookie,
            csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(del_alias_path.status(), StatusCode::OK);
}
