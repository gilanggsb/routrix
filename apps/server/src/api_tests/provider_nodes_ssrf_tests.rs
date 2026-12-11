use std::net::{IpAddr, Ipv4Addr};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use serde_json::json;
use tower::ServiceExt;

use super::{
    helpers::{
        PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
        production_request, response_json, setup_outbound_db_router,
    },
    provider_nodes_ssrf_checks::{
        spawn_ssrf_probe_servers, verify_wire_validation_and_redirect_traps,
    },
};

#[tokio::test]
async fn provider_nodes_and_validation_enforce_auth_csrf_save_ssrf_and_wire_use_ssrf() {
    let (trap_port, trap_handle, ok_port, captured_auth, ok_handle) =
        spawn_ssrf_probe_servers().await;

    let (root, db, keys, router) = setup_outbound_db_router(
        "api-ssrf",
        44u8,
        2_000,
        "127.0.0.1:4100",
        vec![
            (
                "public.example",
                IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
            ),
            localhost_entry("wire-ok.example"),
            localhost_entry("wire-trap.example"),
            ("mixed.example", IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))),
        ],
        vec![ok_port, trap_port],
    )
    .await;

    // 1. Auth precedence: unauthenticated invalid JSON must fail 401 before parsing.
    for (method, path) in [
        (Method::GET, "/api/provider-nodes"),
        (Method::POST, "/api/provider-nodes"),
        (Method::POST, "/api/provider-nodes/validate"),
        (Method::POST, "/api/providers/validate"),
    ] {
        let unauth = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::from("not json"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    }

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    // 2. CSRF / Origin precedence on mutation routes.
    let mut missing_csrf = production_request(Method::POST, "/api/provider-nodes", "{");
    missing_csrf
        .headers_mut()
        .insert("cookie", cookie.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(missing_csrf).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    // 3. Save-boundary SSRF rejections leave DB empty.
    for bad_url in [
        "http://127.0.0.1/v1",
        "http://localhost/v1",
        "http://localhost./v1",
        "http://169.254.169.254/latest/meta-data/",
        "http://[::1]/v1",
        "http://2130706433/v1",
        "https://user:pass@public.example/v1",
        "https://mixed.example/v1",
        "https://unlisted.example/v1",
    ] {
        let payload = json!({
            "id": "bad-node",
            "type": "openai-compatible",
            "name": "Bad",
            "baseUrl": bad_url
        })
        .to_string();
        let res = router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                "/api/provider-nodes",
                &cookie,
                &csrf,
                &payload,
            ))
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::BAD_REQUEST,
            "save accepted unsafe URL {bad_url}"
        );
    }
    assert!(db.list_provider_nodes().await.unwrap().is_empty());

    // 4. Positive save via POST /api/provider-nodes + listing via GET /api/provider-nodes.
    let save_payload = json!({
        "id": "wire-node",
        "type": "openai-compatible",
        "name": "Wire Node",
        "baseUrl": format!("http://wire-ok.example:{ok_port}/v1/models")
    })
    .to_string();
    let save_ok = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/provider-nodes",
            &cookie,
            &csrf,
            &save_payload,
        ))
        .await
        .unwrap();
    assert_eq!(save_ok.status(), StatusCode::CREATED);

    let list_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/provider-nodes")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_res.status(), StatusCode::OK);
    let list_json = response_json(list_res).await;
    assert_eq!(list_json["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(list_json["nodes"][0]["id"], "wire-node");

    // 5-8. Wire validation, redirect traps, legacy raw node URL blocks, and conflicting fields.
    verify_wire_validation_and_redirect_traps(
        &router,
        &db,
        keys.as_ref(),
        &cookie,
        &csrf,
        ok_port,
        trap_port,
        &captured_auth,
    )
    .await;

    trap_handle.abort();
    ok_handle.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
