use std::fs;

use axum::http::{Method, StatusCode};
use serde_json::{Map, json};
use tower::ServiceExt;

use crate::features::probe::history::ProbeRunRecord;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login, production_request,
    response_json, setup_outbound_db_router_with_session, spawn_http_script_server,
};

#[tokio::test]
async fn probe_api_enforces_auth_csrf_feature_gate_and_history_pagination() {
    let models_body = serde_json::to_string(&json!({
        "data": [
            { "id": "gpt-4o", "owned_by": "openai" },
            { "id": "claude-3-5-sonnet", "owned_by": "anthropic" }
        ]
    }))
    .unwrap();
    let models_resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        models_body.len(),
        models_body
    );
    let (port, _hits, upstream) = spawn_http_script_server(vec![models_resp]).await;

    let (root, db, _keys, _clock, router) = setup_outbound_db_router_with_session(
        "probe-api",
        9,
        1_798_675_200,
        900,
        "127.0.0.1:4300",
        vec![localhost_entry("custom.example")],
        vec![port],
    )
    .await;

    // 1. Unauthenticated -> 401
    let unauth = router
        .clone()
        .oneshot(production_request(Method::GET, "/api/probe/history", ""))
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    // 2. Missing CSRF on mutation -> 401
    let no_csrf = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/probe/custom/models",
            &cookie,
            "",
            r#"{"baseUrl":"http://custom.example/v1","apiKey":"sk-test"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(no_csrf.status(), StatusCode::UNAUTHORIZED);

    // 3. POST /api/probe/custom/models -> 200 with models list
    let custom_url = format!("http://custom.example:{port}/v1");
    let custom_models = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/probe/custom/models",
            &cookie,
            &csrf,
            &serde_json::to_string(&json!({
                "baseUrl": custom_url,
                "apiKey": "sk-custom-secret-key"
            }))
            .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(custom_models.status(), StatusCode::OK);
    let models_json = response_json(custom_models).await;
    assert_eq!(models_json["models"].as_array().unwrap().len(), 2);

    // 4. Seed 12 history items -> verify pagination 10/page & filtering
    for i in 1..=12u64 {
        db.insert_probe_run(&ProbeRunRecord {
            id: format!("run-{i:02}"),
            created_at: format!("2026-12-31T00:00:{i:02}Z"),
            mode: "custom".to_owned(),
            target: "custom.example (gpt-4o)".to_owned(),
            protocol: "chat_completions".to_owned(),
            claim: "gpt-4o".to_owned(),
            verdict: if i == 12 { "same_family" } else { "verified" }.to_owned(),
            top_model: Some("gpt-4o".to_owned()),
            confidence: Some(0.96),
            rounds: 1,
            valid_samples: 3,
            reference_version: "v1".to_owned(),
            rounds_detail: None,
        })
        .await
        .unwrap();
    }

    let hist_p1 = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/probe/history?page=1&pageSize=10",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(hist_p1.status(), StatusCode::OK);
    let hist_p1_json = response_json(hist_p1).await;
    assert_eq!(hist_p1_json["total"], 12);
    assert_eq!(hist_p1_json["totalPages"], 2);
    assert_eq!(hist_p1_json["items"].as_array().unwrap().len(), 10);

    let hist_filtered = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/probe/history?verdict=same_family",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(hist_filtered.status(), StatusCode::OK);
    let hist_filtered_json = response_json(hist_filtered).await;
    assert_eq!(hist_filtered_json["total"], 1);

    // 5. Feature disabled -> /api/probe/* returns 404
    let disable_patch = Map::from_iter([(
        "probeModel".to_owned(),
        json!({ "enabled": false, "dailyCheck": false, "source": "ikale" }),
    )]);
    db.patch_settings(&disable_patch).await.unwrap();

    let disabled_hist = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/probe/history",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(disabled_hist.status(), StatusCode::NOT_FOUND);

    let disabled_run = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/probe/runs",
            &cookie,
            &csrf,
            r#"{"mode":"model","model":"gpt-4o"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(disabled_run.status(), StatusCode::NOT_FOUND);

    // 6. Re-enable and clear history
    let enable_patch = Map::from_iter([(
        "probeModel".to_owned(),
        json!({ "enabled": true, "dailyCheck": false, "source": "ikale" }),
    )]);
    db.patch_settings(&enable_patch).await.unwrap();

    let cleared = router
        .clone()
        .oneshot(authed_request(
            Method::DELETE,
            "/api/probe/history",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(cleared.status(), StatusCode::OK);
    let cleared_json = response_json(cleared).await;
    assert_eq!(cleared_json["deleted"], 12);

    upstream.abort();
    let _ = fs::remove_dir_all(&root);
}
