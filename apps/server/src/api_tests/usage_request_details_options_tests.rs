use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, login, production_request, response_json,
    setup_outbound_db_router,
};
use crate::shared::db_core::Database;

const OPTIONS_URI: &str = "/api/usage/request-details/options";

struct Fixture {
    db: Arc<Database>,
    router: Router,
    cookie: String,
}

impl Fixture {
    async fn new() -> Self {
        let (_root, db, _keys, router) = setup_outbound_db_router(
            "usage-request-details-options",
            21,
            1_735_732_800,
            "127.0.0.1:1234",
            vec![],
            vec![],
        )
        .await;
        let cookie = cookie_from(&login(&router, PASSWORD).await);
        Self { db, router, cookie }
    }

    async fn options(&self) -> Value {
        let response = self
            .router
            .clone()
            .oneshot(authed_request(
                Method::GET,
                OPTIONS_URI,
                &self.cookie,
                "",
                "",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        response_json(response).await
    }

    async fn insert(&self, id: &str, provider: Option<&str>, model: Option<&str>, data: Value) {
        sqlx::query("INSERT INTO requestDetails (id, timestamp, provider, model, connectionId, status, data) VALUES (?, '2025-01-01T00:00:00Z', ?, ?, NULL, 200, ?)")
            .bind(id)
            .bind(provider)
            .bind(model)
            .bind(data.to_string())
            .execute(&self.db.pool)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn empty_request_details_source_returns_empty_option_arrays() {
    let fixture = Fixture::new().await;
    assert_eq!(
        fixture.options().await,
        json!({"providers": [], "models": []})
    );
}

#[tokio::test]
async fn mixed_null_and_empty_metadata_omits_only_missing_values() {
    let fixture = Fixture::new().await;
    for (id, provider, model) in [
        ("null-provider", None, Some("model-null")),
        ("empty-provider", Some(""), Some("model-empty")),
        ("null-model", Some("provider-null"), None),
        ("empty-model", Some("provider-empty"), Some("")),
        ("null-empty", None, Some("")),
        ("empty-null", Some(""), None),
    ] {
        fixture.insert(id, provider, model, json!({})).await;
    }
    assert_eq!(
        fixture.options().await,
        json!({
            "providers": ["provider-empty", "provider-null"],
            "models": ["model-empty", "model-null"]
        })
    );
}

#[tokio::test]
async fn options_are_complete_sorted_deduplicated_and_do_not_expose_request_data() {
    let fixture = Fixture::new().await;
    for (id, provider, model, data) in [
        (
            "option-a",
            Some("zeta"),
            Some("model-z"),
            json!({"apiKey":"not returned"}),
        ),
        (
            "option-b",
            Some("alpha"),
            Some("model-a"),
            json!({"token":"not returned"}),
        ),
        (
            "option-c",
            Some("zeta"),
            Some("model-a"),
            json!({"secret":"not returned"}),
        ),
        (
            "option-d",
            Some(""),
            Some(""),
            json!({"password":"not returned"}),
        ),
        (
            "option-e",
            None,
            None,
            json!({"authorization":"not returned"}),
        ),
    ] {
        fixture.insert(id, provider, model, data).await;
    }
    let options = fixture.options().await;
    assert_eq!(options["providers"], json!(["alpha", "zeta"]));
    assert_eq!(options["models"], json!(["model-a", "model-z"]));
    assert!(!options.to_string().contains("not returned"));
}

#[tokio::test]
async fn options_include_values_beyond_the_default_details_page() {
    let fixture = Fixture::new().await;
    for (id, provider, model) in [
        ("option-a", Some("zeta"), Some("model-z")),
        ("option-b", Some("alpha"), Some("model-a")),
        ("option-c", Some("zeta"), Some("model-a")),
        ("option-d", Some(""), Some("")),
        ("option-e", None, None),
    ] {
        fixture.insert(id, provider, model, json!({})).await;
    }
    for index in 0..101 {
        let id = format!("detail-{index}");
        fixture.insert(&id, None, None, json!({})).await;
        sqlx::query("UPDATE requestDetails SET timestamp = ? WHERE id = ?")
            .bind("2026-01-01T00:00:00Z")
            .bind(id)
            .execute(&fixture.db.pool)
            .await
            .unwrap();
    }
    let response = fixture
        .router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/usage/request-details",
            &fixture.cookie,
            "",
            "",
        ))
        .await
        .unwrap();
    let body = response_json(response).await;
    assert_eq!(body["pagination"]["total"], 106);
    assert_eq!(body["details"].as_array().unwrap().len(), 100);
    assert_eq!(
        fixture.options().await["providers"],
        json!(["alpha", "zeta"])
    );
    assert_eq!(
        fixture.options().await["models"],
        json!(["model-a", "model-z"])
    );
}

#[tokio::test]
async fn options_require_authentication_before_processing() {
    let fixture = Fixture::new().await;
    let unauthenticated = fixture
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(OPTIONS_URI)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
    let invalid = fixture
        .router
        .clone()
        .oneshot(production_request(
            Method::GET,
            "/api/usage/request-details/options?status=bad",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::UNAUTHORIZED);
}
