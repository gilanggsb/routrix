use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use serde_json::json;
use server::{
    api::{BACKUP_PASSPHRASE_HEADER, REAUTH_PASSWORD_HEADER},
    db::{Database, UsageRecordInput},
};
use tower::ServiceExt;

use super::helpers::{PASSWORD, response_json, session_json_req};

pub(super) async fn verify_v1_public_endpoints(router: &Router) {
    for uri in [
        "/v1",
        "/api/v1",
        "/v1/models",
        "/api/v1/models",
        "/v1/models/info",
        "/v1beta/models",
    ] {
        let unauth = router
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
        let auth = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header(
                        header::AUTHORIZATION,
                        "Bearer sk-corpus-secret-1-padded-for-min-length-32",
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(auth.status(), StatusCode::OK);
    }

    let ct_res = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/messages/count_tokens")
                    .header("x-api-key", "sk-corpus-secret-1-padded-for-min-length-32")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"model":"fast","messages":[{"role":"user","content":"corpus"}]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(ct_res["input_tokens"], 16);

    for blocked in [
        "http://127.0.0.1:8080/admin",
        "http://169.254.169.254/latest/meta-data",
        "http://10.0.0.1/internal",
        "file:///etc/passwd",
    ] {
        let wf = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/web/fetch")
                    .header(
                        header::AUTHORIZATION,
                        "Bearer sk-corpus-secret-1-padded-for-min-length-32",
                    )
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(r#"{{"url":"{blocked}"}}"#)))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            wf.status(),
            StatusCode::BAD_REQUEST,
            "SSRF guard must block {blocked}"
        );
    }

    for endpoint in [
        "/v1/chat/completions",
        "/v1/messages",
        "/v1/responses",
        "/v1/responses/compact",
    ] {
        let missing_key = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(endpoint)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_key.status(), StatusCode::UNAUTHORIZED);

        let bad_payload = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(endpoint)
                    .header(
                        header::AUTHORIZATION,
                        "Bearer sk-corpus-secret-1-padded-for-min-length-32",
                    )
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"model":"openai/gpt-4o"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_payload.status(), StatusCode::BAD_REQUEST);

        let forbidden_model = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(endpoint)
                    .header(header::AUTHORIZATION, "Bearer sk-corpus-secret-1-padded-for-min-length-32")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"model":"anthropic/claude-opus","messages":[{"role":"user","content":"x"}],"input":"x"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forbidden_model.status(), StatusCode::FORBIDDEN);
    }
}

pub(super) async fn verify_usage_deletes_and_logout(
    router: &Router,
    db: &Database,
    cookie: &str,
    csrf: &str,
) {
    db.record_usage_and_detail(&UsageRecordInput {
        timestamp: "2026-12-10T01:00:00Z".to_owned(),
        date_key: "2026-12-10".to_owned(),
        provider: Some("openai".to_owned()),
        model: Some("gpt-4o".to_owned()),
        connection_id: Some("p-good".to_owned()),
        api_key_id: Some("k-corpus".to_owned()),
        endpoint: Some("/v1/chat/completions".to_owned()),
        prompt_tokens: 10,
        completion_tokens: 4,
        cached_tokens: 0,
        cost: 0.01,
        meta: None,
        detail_id: "det-corpus-1".to_owned(),
        status: 200,
        detail_data: json!({
            "request": { "headers": { "authorization": "Bearer sk-corpus-secret-1-padded-for-min-length-32" } }
        }),
    })
    .await
    .unwrap();

    for uri in [
        "/api/usage",
        "/api/usage/stats",
        "/api/usage/history",
        "/api/usage/request-details",
    ] {
        let unauth = router
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
        let ok = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header(header::COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        let text =
            String::from_utf8(to_bytes(ok.into_body(), 64 * 1024).await.unwrap().to_vec()).unwrap();
        assert!(!text.contains("sk-corpus-secret-1-padded-for-min-length-32"));
    }

    let export_after = router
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
    assert_eq!(export_after.status(), StatusCode::OK);
    let export_after_txt = String::from_utf8(
        to_bytes(export_after.into_body(), 256 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!export_after_txt.contains("sk-corpus-secret-1-padded-for-min-length-32"));
    assert!(!export_after_txt.contains("proxy-secret-updated"));
    assert!(!export_after_txt.contains("sk-upstream-secret-2"));

    for (del_uri, get_uri) in [
        ("/api/combos/combo-1", Some("/api/combos/combo-1")),
        (
            "/api/proxy-pools/pool-good",
            Some("/api/proxy-pools/pool-good"),
        ),
        ("/api/providers/p-good", Some("/api/providers/p-good")),
        ("/api/provider-nodes/n-good", None),
        ("/api/keys/k-corpus", Some("/api/keys/k-corpus")),
    ] {
        let del = router
            .clone()
            .oneshot(session_json_req(
                Method::DELETE,
                del_uri,
                cookie,
                csrf,
                json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(del.status(), StatusCode::OK, "failed DELETE {del_uri}");
        if let Some(check_get) = get_uri {
            let gone = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(check_get)
                        .header(header::COOKIE, cookie)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                gone.status(),
                StatusCode::NOT_FOUND,
                "expected 404 after delete on {check_get}"
            );
        }
    }

    let logout = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/auth/logout",
            cookie,
            csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(logout.status(), StatusCode::OK);
}
