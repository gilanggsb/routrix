use std::{fs, net::SocketAddr, sync::Arc};

use axum::{
    extract::connect_info::MockConnectInfo,
    http::{Method, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Map, Value, json};
use tower::ServiceExt;

use crate::{
    api::production_router_from_state,
    auth::CookieTransport,
    db::Database,
    features::probe::{
        handlers::{ProbeRunSnapshot, RunStatus, apply_probe_run_event},
        history::ProbeRunRecord,
        reference::{
            ProbeAnalysis, ProbeCandidate, ProbeChallenge, ProbeDecision, ProbeOutput,
            ProbeReference, ReferenceError,
        },
        run::execute_probe_run,
        send::{ProbeTarget, Protocol},
    },
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    outbound::{OutboundClient, OutboundClientConfig, StaticDnsResolver},
    shared::http::{Clock, ManualClock, production_state_with_outbound},
};

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, localhost_entry, login,
    production_request, response_json, setup_outbound_db_router_with_session,
    spawn_http_script_server, temp_test_dir,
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

#[tokio::test]
async fn probe_sample_detail_route_enforces_auth_and_404() {
    let (root, db, _keys, _clock, router) = setup_outbound_db_router_with_session(
        "probe-detail-api",
        9,
        1_798_675_200,
        900,
        "127.0.0.1:4301",
        vec![],
        vec![],
    )
    .await;

    // 1. Unauthenticated -> 401
    let unauth = router
        .clone()
        .oneshot(production_request(
            Method::GET,
            "/api/probe/runs/probe-missing/samples/0",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    // 2. Missing run -> 404
    let missing_run = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/probe/runs/probe-missing/samples/0",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(missing_run.status(), StatusCode::NOT_FOUND);

    // 3. Feature disabled -> 404
    let disable_patch = Map::from_iter([(
        "probeModel".to_owned(),
        json!({ "enabled": false, "dailyCheck": false, "source": "ikale" }),
    )]);
    db.patch_settings(&disable_patch).await.unwrap();

    let disabled = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/probe/runs/probe-missing/samples/0",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(disabled.status(), StatusCode::NOT_FOUND);

    let _ = fs::remove_dir_all(&root);
}

struct MockProbeRef;

impl ProbeReference for MockProbeRef {
    fn version(&self) -> &str {
        "test-v1"
    }

    fn library(&self) -> &[crate::features::probe::reference::LibraryModel] {
        &[]
    }

    fn challenges(&self, n: usize) -> Result<Vec<ProbeChallenge>, ReferenceError> {
        Ok((0..n)
            .map(|i| ProbeChallenge {
                id: format!("c-{i}"),
                prompt: format!("Output 5 numbers for sample {i}"),
                expected_count: 5,
            })
            .collect())
    }

    fn analyze(
        &self,
        outputs: &[ProbeOutput],
        _strict: bool,
    ) -> Result<ProbeAnalysis, ReferenceError> {
        Ok(ProbeAnalysis {
            decision: ProbeDecision::Scored,
            prediction: "gpt-4o".to_owned(),
            prediction_name: "GPT-4o".to_owned(),
            family_prediction: "gpt-4".to_owned(),
            family_prediction_name: "GPT-4".to_owned(),
            probability: Some(0.99),
            results: vec![ProbeCandidate {
                model: "gpt-4o".to_owned(),
                display_name: "GPT-4o".to_owned(),
                family: "gpt-4".to_owned(),
                family_name: "GPT-4".to_owned(),
                score: 1.0,
                probability: Some(0.99),
            }],
            used_outputs: outputs.len(),
            error: None,
        })
    }
}

#[tokio::test]
async fn probe_sample_detail_route_returns_200_with_camel_case_fields_and_no_api_key() {
    let secret_key = "sk-secret-probe-detail-key";
    let sse_body = concat!(
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"1, 2, 3, \"}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"4, 5, \"}}]}\n\n",
        "data: [DONE]\n\n",
    );
    let sse_resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        sse_body.len(),
        sse_body
    );
    let (port, _hits, upstream) =
        spawn_http_script_server(vec![sse_resp.clone(), sse_resp.clone(), sse_resp]).await;

    let root = temp_test_dir("probe-detail-200");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [11; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let resolver = Arc::new(StaticDnsResolver::new(vec![(
        "custom.example".to_owned(),
        vec![localhost_entry("custom.example").1],
    )]));
    let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        vec![port],
    ));
    let clock = Arc::new(ManualClock::new(1_798_675_200));
    let state = production_state_with_outbound(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        outbound.clone(),
        clock.clone(),
    );
    let router = production_router_from_state(state.clone()).layer(MockConnectInfo(
        "127.0.0.1:4302".parse::<SocketAddr>().unwrap(),
    ));

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    let run_id = "probe-live-200";
    let initial = ProbeRunSnapshot {
        id: run_id.to_owned(),
        status: RunStatus::Running,
        mode: "custom".to_owned(),
        target: "custom.example (gpt-4o)".to_owned(),
        protocol: Protocol::ChatCompletions,
        claim: "gpt-4o".to_owned(),
        current_round: 0,
        samples: Vec::new(),
        rounds: Vec::new(),
        verdict: None,
        reference_version: Some("test-v1".to_owned()),
        started_at: "2027-01-02T00:00:00Z".to_owned(),
        finished_at: None,
        error: None,
    };
    let (cancel_rx, snap_arc, details_arc) = state.probe_runs.try_start(initial).unwrap();

    let target = ProbeTarget::Custom {
        base_url: format!("http://custom.example:{port}/v1"),
        api_key: secret_key.to_owned(),
        model: "gpt-4o".to_owned(),
    };
    let reference = MockProbeRef;
    let res = execute_probe_run(
        &state,
        &db,
        &outbound,
        &reference,
        &target,
        Protocol::ChatCompletions,
        None,
        clock.now(),
        cancel_rx,
        &|event| apply_probe_run_event(&snap_arc, &details_arc, event),
    )
    .await
    .unwrap();

    let mut final_snap = snap_arc.read().unwrap().clone();
    final_snap.status = RunStatus::Completed;
    final_snap.verdict = Some(res.verdict);
    state.probe_runs.finish(run_id, final_snap);

    // 1. Logged-in GET /api/probe/runs/{id}/samples/0 -> 200 with camelCase fields and no API key.
    let detail_res = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/probe/runs/probe-live-200/samples/0",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(detail_res.status(), StatusCode::OK);
    let body_bytes = detail_res.into_body().collect().await.unwrap().to_bytes();
    let body_str = String::from_utf8(body_bytes.to_vec()).unwrap();
    assert!(!body_str.contains(secret_key));
    assert!(!body_str.contains("Bearer "));

    let detail_json: Value = serde_json::from_str(&body_str).unwrap();
    let detail_obj = detail_json.as_object().unwrap();
    assert_eq!(detail_obj.len(), 7);
    assert_eq!(detail_json["round"], 1);
    assert_eq!(detail_json["index"], 0);
    assert_eq!(detail_json["prompt"], "Output 5 numbers for sample 0");
    assert_eq!(detail_json["text"], "1, 2, 3, 4, 5, ");
    assert_eq!(detail_json["textTruncated"], false);
    assert!(detail_json["elapsedMs"].is_u64());
    assert!(detail_json["firstReplyMs"].is_u64());

    // 2. Out-of-bounds index on existing run -> 404.
    let missing_idx = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/probe/runs/probe-live-200/samples/99",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(missing_idx.status(), StatusCode::NOT_FOUND);

    // 3. Snapshot shape remains unchanged (no answer text or detail fields in samples).
    let snap_res = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/probe/runs/probe-live-200",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(snap_res.status(), StatusCode::OK);
    let snap_json = response_json(snap_res).await;
    let sample_obj = snap_json["samples"][0].as_object().unwrap();
    assert!(!sample_obj.contains_key("text"));
    assert!(!sample_obj.contains_key("prompt"));
    assert!(!sample_obj.contains_key("textTruncated"));
    assert!(!sample_obj.contains_key("firstReplyMs"));
    assert!(!sample_obj.contains_key("elapsedMs"));

    upstream.abort();
    let _ = fs::remove_dir_all(&root);
}
