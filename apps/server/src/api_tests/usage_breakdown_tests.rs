use std::sync::Arc;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, login, production_request, response_json,
    setup_outbound_db_router,
};
use crate::shared::{db_core::Database, http::format_epoch_utc};
use axum::{
    Router,
    http::{Method, StatusCode},
    response::Response,
};
use serde_json::Value;
use tower::ServiceExt;

const MIDNIGHT: u64 = 1_735_689_600;
const NOW: u64 = MIDNIGHT + 43_200;
const DIMENSIONS: [&str; 4] = ["providers", "models", "accounts", "apiKeys"];

struct Fixture {
    db: Arc<Database>,
    router: Router,
    cookie: String,
}

impl Fixture {
    async fn new() -> Self {
        let (_, db, _, router) =
            setup_outbound_db_router("usage-breakdown", 29, NOW, "127.0.0.1:1234", vec![], vec![])
                .await;
        let cookie = cookie_from(&login(&router, PASSWORD).await);
        Self { db, router, cookie }
    }

    async fn insert(&self, time: u64, ids: [Option<&str>; 4], tokens: (i64, i64), cost: f64) {
        sqlx::query("INSERT INTO usageHistory (timestamp, provider, model, connectionId, apiKeyId, promptTokens, completionTokens, cost) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(format_epoch_utc(time).1)
            .bind(ids[0]).bind(ids[1]).bind(ids[2]).bind(ids[3])
            .bind(tokens.0).bind(tokens.1).bind(cost)
            .execute(&self.db.pool).await.unwrap();
    }

    async fn get(&self, uri: &str) -> Response {
        self.router
            .clone()
            .oneshot(authed_request(Method::GET, uri, &self.cookie, "", ""))
            .await
            .unwrap()
    }

    async fn json(&self, uri: &str) -> Value {
        let response = self.get(uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        response_json(response).await
    }
}

async fn add_metadata(fixture: &Fixture) {
    sqlx::query("INSERT INTO providerNodes (id,type,name,data,createdAt,updatedAt) VALUES ('p','x','Provider name','private-marker','x','x'),('empty','x','','private-marker','x','x')")
        .execute(&fixture.db.pool).await.unwrap();
    sqlx::query("INSERT INTO providerConnections (id,provider,authType,name,data,createdAt,updatedAt) VALUES ('a','p','x','Account name','private-marker','x','x'),('empty','p','x','','private-marker','x','x')")
        .execute(&fixture.db.pool).await.unwrap();
    sqlx::query("INSERT INTO apiKeys (id,key,name,createdAt) VALUES ('k','private-marker','Key name','x'),('empty','another-private-marker','','x')")
        .execute(&fixture.db.pool).await.unwrap();
}

async fn add_label_fixture(fixture: &Fixture) {
    for _ in 0..2 {
        fixture
            .insert(
                NOW,
                [Some("p"), Some("alias/exact"), Some("a"), Some("k")],
                (2, 3),
                1.0,
            )
            .await;
    }
    fixture
        .insert(
            NOW,
            [Some("gone"), Some("other"), Some("gone"), Some("gone")],
            (1, 2),
            2.0,
        )
        .await;
    fixture
        .insert(
            NOW,
            [Some("empty"), Some("empty"), Some("empty"), Some("empty")],
            (1, 2),
            2.0,
        )
        .await;
    fixture
        .insert(NOW, [None, None, None, None], (1, 2), 2.0)
        .await;
}

#[tokio::test]
async fn usage_breakdown_labels_and_privacy() {
    let fixture = Fixture::new().await;
    add_metadata(&fixture).await;
    add_label_fixture(&fixture).await;
    let body = fixture.json("/api/usage/breakdown").await;
    assert_eq!(body["period"], "all");
    assert!(body["start"].is_null() && body["end"].is_null());
    assert_eq!(body["limit"], 10);
    assert_labels(&body);
    assert!(!body.to_string().contains("private-marker"));
}

fn assert_labels(body: &Value) {
    assert_eq!(body["providers"]["items"][0]["label"], "Provider name");
    assert_eq!(body["providers"]["items"][1]["label"], "empty");
    assert_eq!(body["providers"]["items"][1]["missing"], false);
    assert_eq!(body["providers"]["items"][2]["label"], "gone");
    assert_eq!(body["providers"]["items"][2]["missing"], true);
    assert_eq!(body["models"]["items"][0]["label"], "alias/exact");
    assert_eq!(body["models"]["items"][0]["missing"], false);
    assert_eq!(body["accounts"]["items"][0]["label"], "Account name");
    assert_eq!(body["accounts"]["items"][1]["label"], "empty");
    assert_eq!(body["accounts"]["items"][1]["missing"], false);
    assert_eq!(body["accounts"]["items"][2]["label"], "Deleted account");
    assert_eq!(body["apiKeys"]["items"][0]["label"], "Key name");
    assert_eq!(body["apiKeys"]["items"][1]["label"], "empty");
    assert_eq!(body["apiKeys"]["items"][1]["missing"], false);
    assert_eq!(body["apiKeys"]["items"][2]["label"], "Deleted API key");
    for (dimension, label) in [
        ("providers", "No provider"),
        ("models", "No model"),
        ("accounts", "No account"),
        ("apiKeys", "No API key"),
    ] {
        assert_eq!(body[dimension]["items"][3]["label"], label);
        assert_eq!(body[dimension]["items"][3]["missing"], false);
    }
}

#[tokio::test]
async fn usage_breakdown_sums_and_limit_are_reported() {
    let fixture = Fixture::new().await;
    add_metadata(&fixture).await;
    add_label_fixture(&fixture).await;
    let body = fixture.json("/api/usage/breakdown").await;
    for dimension in DIMENSIONS {
        let items = body[dimension]["items"].as_array().unwrap();
        assert_eq!(items.len(), 4);
        assert_eq!(body[dimension]["truncated"], false);
        assert_eq!(items[0]["requests"], 2);
        assert_eq!(items[0]["promptTokens"], 4);
        assert_eq!(items[0]["completionTokens"], 6);
        assert_eq!(items[0]["totalTokens"], 10);
        assert_eq!(items[0]["cost"], 2.0);
    }
    let limited = fixture.json("/api/usage/breakdown?limit=2").await;
    for dimension in DIMENSIONS {
        assert_eq!(limited[dimension]["items"].as_array().unwrap().len(), 2);
        assert_eq!(limited[dimension]["truncated"], true);
    }
}

#[tokio::test]
async fn usage_breakdown_orders_by_cost_before_requests_and_id() {
    let fixture = Fixture::new().await;
    fixture
        .insert(
            NOW,
            [Some("z"), Some("z"), Some("z"), Some("z")],
            (1, 0),
            1.0,
        )
        .await;
    fixture
        .insert(
            NOW,
            [Some("a"), Some("a"), Some("a"), Some("a")],
            (1, 0),
            3.0,
        )
        .await;
    for _ in 0..3 {
        fixture
            .insert(
                NOW,
                [Some("m"), Some("m"), Some("m"), Some("m")],
                (1, 0),
                0.5,
            )
            .await;
    }
    let body = fixture.json("/api/usage/breakdown?limit=2").await;
    for dimension in DIMENSIONS {
        let items = body[dimension]["items"].as_array().unwrap();
        assert_eq!(items[0]["id"], "a");
        assert_eq!(items[1]["id"], "m");
        assert_eq!(body[dimension]["truncated"], true);
    }
}

async fn seed_period_boundaries(fixture: &Fixture) {
    for start in [
        MIDNIGHT,
        NOW - 86400,
        MIDNIGHT - 6 * 86400,
        MIDNIGHT - 29 * 86400,
        MIDNIGHT - 59 * 86400,
    ] {
        for time in [start - 1, start] {
            fixture.insert(time, [None; 4], (1, 1), 1.0).await;
        }
    }
    fixture.insert(NOW, [None; 4], (1, 1), 1.0).await;
    fixture.insert(NOW + 1, [None; 4], (1, 1), 1.0).await;
}

#[tokio::test]
async fn usage_breakdown_period_bounds_are_inclusive_and_future_safe() {
    let fixture = Fixture::new().await;
    seed_period_boundaries(&fixture).await;
    for (period, start, count) in [
        ("today", MIDNIGHT, 2),
        ("24h", NOW - 86400, 4),
        ("7d", MIDNIGHT - 6 * 86400, 6),
        ("30d", MIDNIGHT - 29 * 86400, 8),
        ("60d", MIDNIGHT - 59 * 86400, 10),
    ] {
        let body = fixture
            .json(&format!("/api/usage/breakdown?period={period}"))
            .await;
        assert_eq!(body["start"], format_epoch_utc(start).1);
        assert_eq!(body["end"], format_epoch_utc(NOW).1);
        assert_eq!(body["models"]["items"][0]["requests"], count);
    }
    assert_eq!(
        fixture.json("/api/usage/breakdown?period=all").await["models"]["items"][0]["requests"],
        12
    );
}

#[tokio::test]
async fn usage_breakdown_validation_is_auth_first_and_first_wins() {
    let fixture = Fixture::new().await;
    for uri in invalid_uris() {
        let unauthenticated = fixture
            .router
            .clone()
            .oneshot(production_request(Method::GET, uri, ""))
            .await
            .unwrap();
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            fixture.get(uri).await.status(),
            StatusCode::BAD_REQUEST,
            "{uri}"
        );
    }
    assert_eq!(
        fixture
            .get("/api/usage/breakdown?period=24h&period=bad&limit=1&limit=0&extra=x")
            .await
            .status(),
        StatusCode::OK
    );
}

fn invalid_uris() -> [&'static str; 7] {
    [
        "/api/usage/breakdown?period=bad",
        "/api/usage/breakdown?limit=0",
        "/api/usage/breakdown?limit=51",
        "/api/usage/breakdown?limit=-1",
        "/api/usage/breakdown?limit=1.5",
        "/api/usage/breakdown?limit=9223372036854775808",
        "/api/usage/breakdown?limit=",
    ]
}

#[tokio::test]
async fn usage_breakdown_numeric_failures_return_500() {
    let fixture = Fixture::new().await;
    fixture.insert(NOW, [None; 4], (i64::MAX, 1), 0.0).await;
    assert_eq!(
        fixture.get("/api/usage/breakdown").await.status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    fixture.insert(NOW, [None; 4], (1, 0), 0.0).await;
    assert_eq!(
        fixture.get("/api/usage/breakdown").await.status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    clear_history(&fixture).await;
    fixture.insert(NOW, [None; 4], (0, 0), f64::MAX).await;
    fixture.insert(NOW, [None; 4], (0, 0), f64::MAX).await;
    assert_eq!(
        fixture.get("/api/usage/breakdown").await.status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
}

async fn clear_history(fixture: &Fixture) {
    sqlx::query("DELETE FROM usageHistory")
        .execute(&fixture.db.pool)
        .await
        .unwrap();
}
