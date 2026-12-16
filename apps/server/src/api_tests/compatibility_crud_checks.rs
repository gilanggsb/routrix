use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, COOKIE},
    },
};
use serde_json::Value;
use tower::ServiceExt;

use super::helpers::authed_request;

pub(super) async fn verify_v1_compat_endpoints(router: &Router, port: u16) {
    let ct_unauth = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/messages/count_tokens")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from("{invalid"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ct_unauth.status(), StatusCode::UNAUTHORIZED);

    let ct_bad = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/messages/count_tokens")
                .header(
                    AUTHORIZATION,
                    "Bearer sk-compat-key-padded-for-min-length-32-chars",
                )
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from("{invalid"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ct_bad.status(), StatusCode::BAD_REQUEST);

    let raw_payload =
        r#"{"model":"claude-sonnet","messages":[{"role":"user","content":"hello world"}]}"#;
    let expected_tokens = raw_payload.len().div_ceil(4);
    let ct_ok = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/messages/count_tokens")
                .header("x-api-key", "sk-compat-key-padded-for-min-length-32-chars")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(raw_payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ct_ok.status(), StatusCode::OK);
    let ct_json: Value =
        serde_json::from_slice(&to_bytes(ct_ok.into_body(), 1024).await.unwrap()).unwrap();
    assert_eq!(ct_json["input_tokens"], expected_tokens);

    let wf_ssrf = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/web/fetch")
                .header(
                    AUTHORIZATION,
                    "Bearer sk-compat-key-padded-for-min-length-32-chars",
                )
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"url":"http://169.254.169.254/latest/meta-data"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wf_ssrf.status(), StatusCode::BAD_REQUEST);

    let wf_ok = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/web/fetch")
                .header(
                    AUTHORIZATION,
                    "Bearer sk-compat-key-padded-for-min-length-32-chars",
                )
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"url":"http://public.example.test:{port}/doc"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wf_ok.status(), StatusCode::OK);
    let wf_json: Value =
        serde_json::from_slice(&to_bytes(wf_ok.into_body(), 16 * 1024).await.unwrap()).unwrap();
    assert_eq!(wf_json["body"], "fetched-public-doc");

    let compact_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/responses/compact")
                .header(
                    AUTHORIZATION,
                    "Bearer sk-compat-key-padded-for-min-length-32-chars",
                )
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"model":"openai-responses/gpt-4o","input":"hi"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(compact_res.status(), StatusCode::OK);

    for uri in ["/v1", "/api/v1", "/v1/models/info", "/v1beta/models"] {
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
                    .header(
                        AUTHORIZATION,
                        "Bearer sk-compat-key-padded-for-min-length-32-chars",
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
    }
}

pub(super) async fn verify_proxy_pools_and_crud(
    router: &Router,
    cookie: &str,
    csrf: &str,
    port: u16,
) {
    let details_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/usage/request-details")
                .header(COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(details_res.status(), StatusCode::OK);
    let details_text = String::from_utf8(
        to_bytes(details_res.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!details_text.contains("sk-compat-key-padded-for-min-length-32-chars"));

    let ssrf_pool = authed_request(
        Method::POST,
        "/api/proxy-pools",
        cookie,
        csrf,
        r#"{"id":"pool-bad","isActive":true,"data":{"proxyUrl":"http://127.0.0.1:8080"}}"#,
    );
    assert_eq!(
        router.clone().oneshot(ssrf_pool).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    let ok_pool_body = format!(
        r#"{{"id":"pool-1","isActive":true,"data":{{"proxyUrl":"http://public.example.test:{port}/proxy"}}}}"#
    );
    let ok_pool = authed_request(
        Method::POST,
        "/api/proxy-pools",
        cookie,
        csrf,
        &ok_pool_body,
    );
    assert_eq!(
        router.clone().oneshot(ok_pool).await.unwrap().status(),
        StatusCode::CREATED
    );

    let del_alias = authed_request(
        Method::DELETE,
        "/api/models/alias?alias=fast",
        cookie,
        csrf,
        "",
    );
    assert_eq!(
        router.clone().oneshot(del_alias).await.unwrap().status(),
        StatusCode::OK
    );

    for uri in [
        "/api/models",
        "/api/providers",
        "/api/providers/prov-p5",
        "/api/proxy-pools",
        "/api/proxy-pools/pool-1",
        "/api/keys/k-p5",
        "/api/usage/stats",
        "/api/usage/history",
    ] {
        let res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header(COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "failed on {uri}");
    }
}
