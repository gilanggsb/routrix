use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, login, response_json, setup_outbound_db_router,
};
use axum::http::Method;
use axum::http::StatusCode;
use tower::ServiceExt;

#[tokio::test]
async fn put_updates_preserve_existing_sealed_secrets_and_seal_new_secrets() {
    let (root, db, keys, router) = setup_outbound_db_router(
        "p9-secret-preserve",
        0x67u8,
        1_765_330_000,
        "127.0.0.1:4312",
        vec![(
            "public.example.test",
            std::net::IpAddr::V4(std::net::Ipv4Addr::new(93, 184, 216, 34)),
        )],
        vec![],
    )
    .await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    // 1. Create provider connection with secret apiKey.
    let create_conn_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/providers",
            &cookie,
            &csrf,
            r#"{"id":"conn-p9","provider":"openai","authType":"apikey","name":"Initial","priority":1,"isActive":true,"data":{"baseUrl":"https://public.example.test/v1","apiKey":"sk-initial-secret"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(create_conn_res.status(), StatusCode::CREATED);
    assert_eq!(
        response_json(create_conn_res).await["connection"]["data"]["apiKey"],
        "[REDACTED]"
    );
    let raw_conn_initial = db
        .get_provider_connection_raw_data("conn-p9")
        .await
        .unwrap()
        .unwrap();
    let sealed_conn_initial = raw_conn_initial["apiKey"].as_str().unwrap().to_owned();
    assert!(sealed_conn_initial.starts_with("rtxe:v1:"));

    // 2. Partial PUT omitting apiKey preserves sealed ciphertext & decryptable secret.
    let put_conn_res = router
        .clone()
        .oneshot(authed_request(
            Method::PUT,
            "/api/providers/conn-p9",
            &cookie,
            &csrf,
            r#"{"provider":"openai","authType":"apikey","name":"Renamed","priority":3,"isActive":false,"data":{"baseUrl":"https://public.example.test/v2"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(put_conn_res.status(), StatusCode::OK);
    let put_conn_json = response_json(put_conn_res).await;
    assert_eq!(put_conn_json["connection"]["name"], "Renamed");
    assert_eq!(put_conn_json["connection"]["priority"], 3);
    assert_eq!(put_conn_json["connection"]["isActive"], false);
    assert_eq!(put_conn_json["connection"]["data"]["apiKey"], "[REDACTED]");

    let raw_conn_after = db
        .get_provider_connection_raw_data("conn-p9")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(raw_conn_after["apiKey"], sealed_conn_initial);
    let dec_conn = db
        .get_provider_connection_decrypted(keys.as_ref(), "conn-p9", false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dec_conn.data["apiKey"], "sk-initial-secret");

    // 3. PUT with a new non-empty apiKey replaces & re-seals cleanly.
    let put_conn_rot_res = router
        .clone()
        .oneshot(authed_request(
            Method::PUT,
            "/api/providers/conn-p9",
            &cookie,
            &csrf,
            r#"{"provider":"openai","authType":"apikey","name":"Rotated","priority":2,"isActive":true,"data":{"baseUrl":"https://public.example.test/v2","apiKey":"sk-rotated-secret"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(put_conn_rot_res.status(), StatusCode::OK);
    let raw_conn_rot = db
        .get_provider_connection_raw_data("conn-p9")
        .await
        .unwrap()
        .unwrap();
    assert_ne!(raw_conn_rot["apiKey"], sealed_conn_initial);
    let dec_conn_rot = db
        .get_provider_connection_decrypted(keys.as_ref(), "conn-p9", false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dec_conn_rot.data["apiKey"], "sk-rotated-secret");

    // 4. Proxy pool POST seals password at rest, and partial PUT preserves sealed password.
    let create_pool_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/proxy-pools",
            &cookie,
            &csrf,
            r#"{"id":"pool-p9","isActive":true,"testStatus":"ok","data":{"proxyUrl":"https://public.example.test:8443/proxy","password":"pool-initial-secret"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(create_pool_res.status(), StatusCode::CREATED);
    assert_eq!(
        response_json(create_pool_res).await["proxyPool"]["data"]["password"],
        "[REDACTED]"
    );
    let raw_pool_initial = db
        .get_proxy_pool_raw_data("pool-p9")
        .await
        .unwrap()
        .unwrap();
    let sealed_pool_initial = raw_pool_initial["password"].as_str().unwrap().to_owned();
    assert!(sealed_pool_initial.starts_with("rtxe:v1:"));

    let put_pool_res = router
        .clone()
        .oneshot(authed_request(
            Method::PUT,
            "/api/proxy-pools/pool-p9",
            &cookie,
            &csrf,
            r#"{"isActive":false,"testStatus":"updated","data":{"proxyUrl":"https://public.example.test:8443/proxy2"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(put_pool_res.status(), StatusCode::OK);
    let put_pool_json = response_json(put_pool_res).await;
    assert_eq!(put_pool_json["proxyPool"]["isActive"], false);
    assert_eq!(put_pool_json["proxyPool"]["testStatus"], "updated");
    assert_eq!(put_pool_json["proxyPool"]["data"]["password"], "[REDACTED]");

    let raw_pool_after = db
        .get_proxy_pool_raw_data("pool-p9")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(raw_pool_after["password"], sealed_pool_initial);

    // 5. Proxy pool PUT with a new password replaces and re-seals cleanly.
    let put_pool_rot_res = router
        .clone()
        .oneshot(authed_request(
            Method::PUT,
            "/api/proxy-pools/pool-p9",
            &cookie,
            &csrf,
            r#"{"isActive":true,"testStatus":"ok","data":{"proxyUrl":"https://public.example.test:8443/proxy2","password":"pool-new-secret"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(put_pool_rot_res.status(), StatusCode::OK);
    let raw_pool_rot = db
        .get_proxy_pool_raw_data("pool-p9")
        .await
        .unwrap()
        .unwrap();
    assert_ne!(raw_pool_rot["password"], sealed_pool_initial);
    let mut opened_pool = raw_pool_rot.clone();
    crate::storage::open_sensitive_json_fields(&mut opened_pool, keys.as_ref(), false).unwrap();
    assert_eq!(opened_pool["password"], "pool-new-secret");

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn proxy_password_is_sealed_and_redacted() {
    let (root, db, keys, router) = setup_outbound_db_router(
        "proxy-password-seal",
        0x68u8,
        1_765_330_000,
        "127.0.0.1:4313",
        vec![(
            "public.example.test",
            std::net::IpAddr::V4(std::net::Ipv4Addr::new(93, 184, 216, 34)),
        )],
        vec![],
    )
    .await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    let create_conn = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/providers",
            &cookie,
            &csrf,
            r#"{"id":"conn-proxy","provider":"openai","authType":"apikey","name":"Proxied","priority":1,"isActive":true,"data":{"baseUrl":"https://public.example.test/v1","apiKey":"sk-fixture","proxyUrl":"https://public.example.test:8443","proxyPassword":"conn-proxy-fixture","providerSpecificData":{"proxy_password":"nested-proxy-fixture"}}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(create_conn.status(), StatusCode::CREATED);
    let create_pool = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/proxy-pools",
            &cookie,
            &csrf,
            r#"{"id":"pool-proxy","isActive":true,"testStatus":"ok","data":{"proxyUrl":"https://public.example.test:8443","proxyPassword":"pool-proxy-fixture"}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(create_pool.status(), StatusCode::CREATED);

    let raw_conn = db
        .get_provider_connection_raw_data("conn-proxy")
        .await
        .unwrap()
        .unwrap();
    let raw_pool = db
        .get_proxy_pool_raw_data("pool-proxy")
        .await
        .unwrap()
        .unwrap();
    for stored in [
        &raw_conn["proxyPassword"],
        &raw_conn["providerSpecificData"]["proxy_password"],
        &raw_pool["proxyPassword"],
    ] {
        assert!(
            stored.as_str().unwrap().starts_with("rtxe:v1:"),
            "proxy password not sealed"
        );
    }

    let mut opened = raw_conn.clone();
    crate::storage::open_sensitive_json_fields(&mut opened, keys.as_ref(), false).unwrap();
    assert!(
        opened["proxyPassword"] == "conn-proxy-fixture"
            && opened["providerSpecificData"]["proxy_password"] == "nested-proxy-fixture",
        "sealed proxy password does not open"
    );

    let get_conn = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/providers/conn-proxy",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(get_conn.status(), StatusCode::OK);
    let conn = response_json(get_conn).await;
    assert!(
        conn["connection"]["data"]["proxyPassword"] == "[REDACTED]"
            && conn["connection"]["data"]["providerSpecificData"]["proxy_password"] == "[REDACTED]",
        "connection proxy password not redacted"
    );
    let get_pool = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/proxy-pools/pool-proxy",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(get_pool.status(), StatusCode::OK);
    assert!(
        response_json(get_pool).await["proxyPool"]["data"]["proxyPassword"] == "[REDACTED]",
        "pool proxy password not redacted"
    );

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
