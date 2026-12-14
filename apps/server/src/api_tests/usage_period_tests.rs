use std::sync::Arc;

use axum::{
    Router,
    http::{Method, StatusCode},
    response::Response,
};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, login, production_request, response_json,
    setup_outbound_db_router,
};
use crate::shared::{
    db_core::{Database, UsageRecordInput},
    http::format_epoch_utc,
};

const NOW: u64 = 1_735_689_600 + 12 * 3600;

struct Fixture {
    db: Arc<Database>,
    router: Router,
    cookie: String,
}

impl Fixture {
    async fn new() -> Self {
        let (_root, db, _keys, router) =
            setup_outbound_db_router("usage-period", 21, NOW, "127.0.0.1:1234", vec![], vec![])
                .await;
        let cookie = cookie_from(&login(&router, PASSWORD).await);
        Self { db, router, cookie }
    }

    async fn insert(&self, id: usize, time: u64, prompt: i64, completion: i64, cost: f64) {
        let (date_key, timestamp) = format_epoch_utc(time);
        self.db
            .record_usage_and_detail(&UsageRecordInput {
                timestamp,
                date_key,
                provider: None,
                model: None,
                connection_id: None,
                api_key_id: None,
                endpoint: None,
                prompt_tokens: prompt,
                completion_tokens: completion,
                cached_tokens: 0,
                cost,
                meta: None,
                detail_id: id.to_string(),
                status: 200,
                detail_data: json!({}),
            })
            .await
            .unwrap();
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

    async fn seed_periods(&self) {
        for (i, time) in [
            NOW - 61 * 86400,
            NOW - 59 * 86400,
            NOW - 29 * 86400,
            NOW - 6 * 86400,
            NOW - 86400,
            NOW - 1,
            NOW,
            NOW,
            NOW + 1,
            NOW + 86400,
        ]
        .into_iter()
        .enumerate()
        {
            self.insert(i, time, 1, 2, 0.5).await;
        }
    }
}

#[tokio::test]
async fn period_summaries_match_alias_and_exclude_future() {
    let fixture = Fixture::new().await;
    fixture.seed_periods().await;
    for (period, count) in [
        ("today", 3),
        ("24h", 4),
        ("7d", 5),
        ("30d", 6),
        ("60d", 7),
        ("all", 10),
    ] {
        let summary = fixture.json(&format!("/api/usage?period={period}")).await;
        let alias = fixture
            .json(&format!("/api/usage/stats?period={period}"))
            .await;
        assert_eq!(summary, alias);
        assert_eq!(summary["totalRequests"], count, "{period}");
        assert_eq!(summary["history"].as_array().unwrap().len(), count as usize);
        assert_eq!(
            summary["daily"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d["data"]["requests"].as_i64().unwrap())
                .sum::<i64>(),
            count
        );
    }
}

#[tokio::test]
async fn history_pages_preserve_id_order_and_metadata() {
    let fixture = Fixture::new().await;
    fixture.seed_periods().await;
    let first = fixture
        .json("/api/usage/history?period=24h&pageSize=2")
        .await;
    assert_eq!(first["history"][0]["id"], 8);
    assert_eq!(first["history"][1]["id"], 7);
    let second = fixture
        .json("/api/usage/history?period=24h&page=2&pageSize=2")
        .await;
    assert_eq!(
        second["pagination"],
        json!({"page":2,"pageSize":2,"total":4,"totalPages":2})
    );
    assert_eq!(second["history"][0]["id"], 6);
    assert_eq!(second["history"][1]["id"], 5);
    let beyond = fixture.json("/api/usage/history?page=999&pageSize=2").await;
    assert!(beyond["history"].as_array().unwrap().is_empty());
    assert_eq!(
        beyond["pagination"],
        json!({"page":999,"pageSize":2,"total":10,"totalPages":5})
    );
}

#[tokio::test]
async fn invalid_parameters_are_checked_after_authentication() {
    let fixture = Fixture::new().await;
    for uri in [
        "/api/usage?period=bad",
        "/api/usage/stats?period=bad",
        "/api/usage/history?period=bad",
        "/api/usage/history?page=0",
        "/api/usage/history?pageSize=0",
        "/api/usage/history?pageSize=101",
        "/api/usage/history?page=9223372036854775807&pageSize=100",
        "/api/usage/history?page=9223372036854775808",
        "/api/usage/history?page=abc",
    ] {
        let unauth = fixture
            .router
            .clone()
            .oneshot(production_request(Method::GET, uri, ""))
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            fixture.get(uri).await.status(),
            StatusCode::BAD_REQUEST,
            "{uri}"
        );
    }
}

#[tokio::test]
async fn duplicate_parameters_use_first_value() {
    let fixture = Fixture::new().await;
    assert_eq!(
        fixture
            .get("/api/usage/history?period=24h&period=bad&page=1&page=0&unknown=x")
            .await
            .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn empty_pages_and_all_history_cap() {
    let fixture = Fixture::new().await;
    let empty = fixture.json("/api/usage/history").await;
    assert_eq!(
        empty["pagination"],
        json!({"page":1,"pageSize":100,"total":0,"totalPages":0})
    );
    for i in 0..105 {
        fixture.insert(i, NOW - i as u64 * 86400, 1, 2, 0.5).await;
    }
    let summary = fixture.json("/api/usage").await;
    assert_eq!(summary["totalRequests"], 105);
    assert_eq!(summary["history"].as_array().unwrap().len(), 100);
    assert_eq!(summary["daily"].as_array().unwrap().len(), 90);
    let page = fixture.json("/api/usage/history?page=2").await;
    assert_eq!(
        page["pagination"],
        json!({"page":2,"pageSize":100,"total":105,"totalPages":2})
    );
    assert_eq!(page["history"].as_array().unwrap().len(), 5);
    assert_eq!(page["history"][0]["id"], 5);
}

#[tokio::test]
async fn request_details_filters_paginate_and_sanitize_nested_headers() {
    let fixture = Fixture::new().await;
    for (id, timestamp, provider, model, status, data) in [
        (
            "a",
            "2025-01-01T00:00:00Z",
            Some("alpha"),
            Some("m1"),
            200,
            json!({"headers":{"Authorization":"secret"}}),
        ),
        (
            "b",
            "2025-01-02T23:59:59Z",
            Some("alpha"),
            Some("m2"),
            404,
            json!({"nested":{"headers":{"X-Api-Key":"secret"}}}),
        ),
        (
            "c",
            "2025-01-03T00:00:00Z",
            Some("beta"),
            Some("m1"),
            500,
            json!({"headers":{"Cookie":"secret"}}),
        ),
    ] {
        sqlx::query("INSERT INTO requestDetails (id, timestamp, provider, model, connectionId, status, data) VALUES (?, ?, ?, ?, NULL, ?, ?)")
            .bind(id).bind(timestamp).bind(provider).bind(model).bind(status).bind(data.to_string())
            .execute(&fixture.db.pool).await.unwrap();
    }
    let result = fixture.json("/api/usage/request-details?provider=alpha&startDate=2025-01-01&endDate=2025-01-02&pageSize=1").await;
    assert_eq!(
        result["pagination"],
        json!({"page":1,"pageSize":1,"total":2,"totalPages":2})
    );
    assert_eq!(result["details"].as_array().unwrap().len(), 1);
    assert_eq!(result["details"][0]["id"], "b");
    assert_eq!(
        result["details"][0]["data"]["nested"]["headers"]["X-Api-Key"],
        "[REDACTED]"
    );
    let second = fixture.json("/api/usage/request-details?provider=alpha&startDate=2025-01-01&endDate=2025-01-02&page=2&pageSize=1").await;
    assert_eq!(second["details"][0]["id"], "a");
}

#[tokio::test]
async fn request_details_reject_invalid_params_after_auth_and_support_empty_pages() {
    let fixture = Fixture::new().await;
    for query in [
        "?status=99",
        "?status=600",
        "?page=0",
        "?pageSize=101",
        "?startDate=2025-02-30",
        "?startDate=2025-01-02&endDate=2025-01-01",
        "?startDate=2025-01-01T00:00:00Z",
    ] {
        assert_eq!(
            fixture
                .get(&format!("/api/usage/request-details{query}"))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            fixture
                .router
                .clone()
                .oneshot(production_request(
                    Method::GET,
                    &format!("/api/usage/request-details{query}"),
                    ""
                ))
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let empty = fixture
        .json("/api/usage/request-details?page=2&pageSize=1")
        .await;
    assert_eq!(empty["details"].as_array().unwrap().len(), 0);
    assert_eq!(
        empty["pagination"],
        json!({"page":2,"pageSize":1,"total":0,"totalPages":0})
    );
}

#[tokio::test]
async fn request_details_default_response_is_paginated() {
    let fixture = Fixture::new().await;
    let response = fixture.json("/api/usage/request-details").await;
    assert_eq!(response["details"].as_array().unwrap().len(), 0);
    assert_eq!(
        response["pagination"],
        json!({"page":1,"pageSize":100,"total":0,"totalPages":0})
    );
}

#[tokio::test]
async fn bounded_summary_totals_include_records_beyond_embedded_cap() {
    let fixture = Fixture::new().await;
    for i in 0..105 {
        let value = (i + 1) as i64;
        fixture
            .insert(
                i,
                NOW - (i % 2) as u64 * 86400,
                value,
                value * 2,
                value as f64 * 0.25,
            )
            .await;
    }
    let summary = fixture.json("/api/usage/stats?period=24h").await;
    assert_eq!(summary["history"].as_array().unwrap().len(), 100);
    assert_eq!(summary["history"][0]["id"], 105);
    assert_eq!(summary["history"][99]["id"], 6);
    assert_eq!(summary["totalRequests"], 105);
    assert_eq!(summary["totalPromptTokens"], 5565);
    assert_eq!(summary["totalCompletionTokens"], 11130);
    assert_eq!(summary["totalCost"], 1391.25);
    let daily = summary["daily"].as_array().unwrap();
    assert_eq!(
        daily
            .iter()
            .map(|d| d["data"]["requests"].as_i64().unwrap())
            .sum::<i64>(),
        105
    );
    assert_eq!(
        daily
            .iter()
            .map(|d| d["data"]["promptTokens"].as_i64().unwrap())
            .sum::<i64>(),
        5565
    );
    assert_eq!(
        daily
            .iter()
            .map(|d| d["data"]["completionTokens"].as_i64().unwrap())
            .sum::<i64>(),
        11130
    );
    assert_eq!(
        daily
            .iter()
            .map(|d| d["data"]["cost"].as_f64().unwrap())
            .sum::<f64>(),
        1391.25
    );
}
