use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use serde_json::{Map, Value, json};
use tower::ServiceExt;

use crate::{
    api::{
        ManualClock, production_router_with_persistence_and_mock_peer,
        production_router_with_persistence_coordinator_for_test,
    },
    auth::CookieTransport,
    db::Database,
    features::monitoring::persistence::{
        PersistenceCoordinator, PersistenceError, StorageStatus, Summary,
    },
    keys::InMemoryKeyProvider,
};

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, response_json,
    temp_test_dir,
};

#[derive(Default)]
struct FakeCoordinator {
    summary: Mutex<Summary>,
    clear_count: Mutex<usize>,
    patches: Mutex<Vec<Map<String, Value>>>,
    imports: Mutex<Vec<Value>>,
    active_requests: Mutex<Vec<String>>,
    billing_rows: Mutex<Vec<String>>,
}

impl FakeCoordinator {
    fn new(status: StorageStatus, _bytes: usize) -> Self {
        Self {
            summary: Mutex::new(Summary {
                status,
                last_saved_at_ms: Some(100),
                last_cleanup_at_ms: Some(200),
            }),
            ..Default::default()
        }
    }
}

impl Default for Summary {
    fn default() -> Self {
        Self {
            status: StorageStatus::Empty,
            last_saved_at_ms: None,
            last_cleanup_at_ms: None,
        }
    }
}

impl PersistenceCoordinator for FakeCoordinator {
    fn summary(&self) -> Summary {
        *self.summary.lock().unwrap()
    }
    fn clear(&self) -> Pin<Box<dyn Future<Output = Result<(), PersistenceError>> + Send + '_>> {
        *self.clear_count.lock().unwrap() += 1;
        Box::pin(async { Ok(()) })
    }
    fn reconfigure(
        &self,
        patch: Map<String, Value>,
    ) -> Pin<Box<dyn Future<Output = Result<Value, PersistenceError>> + Send + '_>> {
        self.patches.lock().unwrap().push(patch);
        Box::pin(async {
            Ok(json!({"monitoringFlushIntervalMinutes": 1, "monitoringRecentRetentionHours": 24}))
        })
    }
    fn import(
        &self,
        _keys: Arc<dyn crate::keys::ExternalKeyProvider>,
        payload: Value,
        _portable: bool,
    ) -> Pin<Box<dyn Future<Output = Result<(), PersistenceError>> + Send + '_>> {
        self.imports.lock().unwrap().push(payload);
        Box::pin(async { Ok(()) })
    }
}

async fn fixture_with_coordinator(
    status: StorageStatus,
) -> (
    axum::Router,
    Arc<FakeCoordinator>,
    Arc<Database>,
    String,
    String,
) {
    let root = temp_test_dir("monitoring-settings-coordinator");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys = Arc::new(InMemoryKeyProvider::single(1, [8u8; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    sqlx::query("INSERT INTO kv (scope, key, value) VALUES ('monitoring', 'checkpoint.v1', ?)")
        .bind("checkpoint-data")
        .execute(&db.pool)
        .await
        .unwrap();
    let fake = Arc::new(FakeCoordinator::new(status, 12));
    let router = production_router_with_persistence_coordinator_for_test(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        Arc::new(ManualClock::new(10_000)),
        fake.clone(),
    );
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    (router, fake, db, cookie, csrf)
}

#[tokio::test]
async fn coordinator_history_statuses_and_clear_are_authenticated() {
    for status in [
        StorageStatus::Empty,
        StorageStatus::Saved,
        StorageStatus::Off,
        StorageStatus::Error,
    ] {
        let (router, fake, _db, cookie, csrf) = fixture_with_coordinator(status).await;
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/monitoring/history")
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = response_json(response).await;
        assert_eq!(
            body["status"],
            match status {
                StorageStatus::Empty => "empty",
                StorageStatus::Saved => "saved",
                StorageStatus::Off => "off",
                StorageStatus::Error => "error",
            }
        );
        assert_eq!(body["checkpointBytes"], 15);
        assert_eq!(body["capacity"], 100);
        assert_eq!(body["maxBytes"], 1_048_576);
        let clear = router
            .oneshot(authed_request(
                Method::DELETE,
                "/api/monitoring/history",
                &cookie,
                &csrf,
                "",
            ))
            .await
            .unwrap();
        assert_eq!(clear.status(), StatusCode::NO_CONTENT);
        assert_eq!(*fake.clear_count.lock().unwrap(), 1);
    }
}

#[tokio::test]
async fn coordinator_ttl_decrease_is_forwarded_without_resetting_interval() {
    let (router, fake, _db, cookie, csrf) = fixture_with_coordinator(StorageStatus::Saved).await;
    let patch = authed_request(
        Method::PATCH,
        "/api/settings",
        &cookie,
        &csrf,
        r#"{"monitoringRecentRetentionHours":1}"#,
    );
    assert_eq!(
        router.oneshot(patch).await.unwrap().status(),
        StatusCode::OK
    );
    let patches = fake.patches.lock().unwrap();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0]["monitoringRecentRetentionHours"], 1);
    assert!(patches[0].get("monitoringFlushIntervalMinutes").is_none());
}

#[tokio::test]
async fn clear_preserves_active_and_billing_state_in_the_injected_coordinator() {
    let (router, fake, _db, cookie, csrf) = fixture_with_coordinator(StorageStatus::Saved).await;
    fake.active_requests
        .lock()
        .unwrap()
        .push("active-1".to_owned());
    fake.billing_rows
        .lock()
        .unwrap()
        .push("billing-1".to_owned());
    let clear = router
        .oneshot(authed_request(
            Method::DELETE,
            "/api/monitoring/history",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(clear.status(), StatusCode::NO_CONTENT);
    assert_eq!(&*fake.active_requests.lock().unwrap(), &["active-1"]);
    assert_eq!(&*fake.billing_rows.lock().unwrap(), &["billing-1"]);
}

#[tokio::test]
async fn import_validates_policy_before_dispatching_to_coordinator() {
    let (router, fake, _db, cookie, csrf) = fixture_with_coordinator(StorageStatus::Saved).await;
    let invalid = authed_request(
        Method::POST,
        "/api/settings/database",
        &cookie,
        &csrf,
        r#"{"settings":{"monitoringRecentRetentionHours":2}}"#,
    );
    let mut invalid = invalid;
    invalid
        .headers_mut()
        .insert("x-routrix-reauth-password", PASSWORD.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(invalid).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert!(fake.imports.lock().unwrap().is_empty());

    let valid = authed_request(
        Method::POST,
        "/api/settings/database",
        &cookie,
        &csrf,
        r#"{"settings":{"monitoringRecentRetentionHours":1}}"#,
    );
    let mut valid = valid;
    valid
        .headers_mut()
        .insert("x-routrix-reauth-password", PASSWORD.parse().unwrap());
    assert_eq!(
        router.oneshot(valid).await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(fake.imports.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn coordinator_receives_partial_policy_and_import_after_validation() {
    let (router, fake, _db, cookie, csrf) = fixture_with_coordinator(StorageStatus::Saved).await;
    let patch = authed_request(
        Method::PATCH,
        "/api/settings",
        &cookie,
        &csrf,
        r#"{"monitoringFlushIntervalMinutes":1}"#,
    );
    assert_eq!(
        router.clone().oneshot(patch).await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(fake.patches.lock().unwrap().len(), 1);
    let bad = authed_request(
        Method::PATCH,
        "/api/settings",
        &cookie,
        &csrf,
        r#"{"monitoringFlushIntervalMinutes":2}"#,
    );
    assert_eq!(
        router.clone().oneshot(bad).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(fake.patches.lock().unwrap().len(), 1);
}

async fn basic_fixture() -> (axum::Router, Arc<Database>, String, String) {
    let root = temp_test_dir("monitoring-settings-basic");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys = Arc::new(InMemoryKeyProvider::single(1, [7u8; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let router = production_router_with_persistence_and_mock_peer(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        Arc::new(ManualClock::new(10_000)),
        "127.0.0.1:3010".parse().unwrap(),
    );
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    (router, db, cookie, csrf)
}

#[tokio::test]
async fn monitoring_settings_require_auth_and_same_origin_mutation() {
    let (router, db, cookie, csrf) = basic_fixture().await;
    let anonymous = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let cross_origin = Request::builder()
        .method(Method::PATCH)
        .uri("/api/settings")
        .header("cookie", &cookie)
        .header("x-csrf-token", &csrf)
        .header("origin", "https://evil.invalid")
        .header("sec-fetch-site", "cross-site")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"monitoringFlushIntervalMinutes":1}"#))
        .unwrap();
    assert_eq!(
        router.clone().oneshot(cross_origin).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        db.get_settings_projected().await.unwrap()["monitoringFlushIntervalMinutes"],
        5
    );
    let history = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/monitoring/history")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(history.status(), StatusCode::SERVICE_UNAVAILABLE);
    let clear = router
        .clone()
        .oneshot(authed_request(
            Method::DELETE,
            "/api/monitoring/history",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(clear.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn monitoring_settings_validate_enums_and_preserve_partial_updates() {
    let (router, db, cookie, csrf) = basic_fixture().await;
    let defaults = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let defaults = response_json(defaults).await;
    assert_eq!(defaults["monitoringFlushIntervalMinutes"], 5);
    assert_eq!(defaults["monitoringRecentRetentionHours"], 24);
    let patch = authed_request(
        Method::PATCH,
        "/api/settings",
        &cookie,
        &csrf,
        r#"{"monitoringFlushIntervalMinutes":1}"#,
    );
    assert_eq!(
        router.clone().oneshot(patch).await.unwrap().status(),
        StatusCode::OK
    );
    let saved = db.get_settings_projected().await.unwrap();
    assert_eq!(saved["monitoringFlushIntervalMinutes"], 1);
    assert_eq!(saved["monitoringRecentRetentionHours"], 24);
    for invalid in [
        json!({"monitoringFlushIntervalMinutes": 2}),
        json!({"monitoringFlushIntervalMinutes": 1.5}),
        json!({"monitoringRecentRetentionHours": "24"}),
        json!({"monitoringRecentRetentionHours": null}),
    ] {
        let before = db.get_settings_projected().await.unwrap();
        let response = router
            .clone()
            .oneshot(authed_request(
                Method::PATCH,
                "/api/settings",
                &cookie,
                &csrf,
                &invalid.to_string(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(db.get_settings_projected().await.unwrap(), before);
    }
}

#[tokio::test]
async fn monitoring_settings_patch_rejects_status_fields_without_mutation() {
    let (router, db, cookie, csrf) = basic_fixture().await;
    let before = db.get_settings_projected().await.unwrap();
    let request = authed_request(
        Method::PATCH,
        "/api/settings",
        &cookie,
        &csrf,
        r#"{"status":"off","monitoringFlushIntervalMinutes":15}"#,
    );
    assert_eq!(
        router.oneshot(request).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(db.get_settings_projected().await.unwrap(), before);
}
