use std::sync::Arc;

use axum::{Router, http::Method, http::StatusCode};
use serde_json::Value;
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, production_request,
    response_json, temp_test_dir,
};
use crate::{
    api::{ManualClock, production_router_and_state_for_test},
    auth::CookieTransport,
    db::Database,
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
};

const FINDINGS: &str = "/api/privacy/findings";

struct Fixture {
    db: Arc<Database>,
    router: Router,
    cookie: String,
    csrf: String,
}

/// The clock is 2025-01-01 00:00 UTC, so the 7-day window is 2024-12-26..=2025-01-01.
async fn fixture(name: &str) -> Fixture {
    let root = temp_test_dir(name);
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [43; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let (router, _state) = production_router_and_state_for_test(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        Arc::new(ManualClock::new(1_735_689_600)),
    );
    let router = router.layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4321".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    Fixture {
        db,
        router,
        cookie,
        csrf,
    }
}

impl Fixture {
    async fn get(&self, query: &str) -> (StatusCode, Value) {
        let uri = format!("{FINDINGS}{query}");
        let response = self
            .router
            .clone()
            .oneshot(authed_request(
                Method::GET,
                &uri,
                &self.cookie,
                &self.csrf,
                "",
            ))
            .await
            .unwrap();
        let status = response.status();
        (status, response_json(response).await)
    }

    async fn finding(&self, day: &str, key: &str, rule: &str, cat: &str, action: &str, n: i64) {
        sqlx::query("INSERT INTO privacyFindingsDaily (day, apiKeyId, ruleId, category, action, count) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(day).bind(key).bind(rule).bind(cat).bind(action).bind(n)
            .execute(&self.db.pool).await.unwrap();
    }

    async fn prefix(&self, prefix: &str, count: i64, seen: &str) {
        sqlx::query(
            "INSERT INTO privacyHeuristicPrefixes (prefix, count, lastSeenAt) VALUES (?, ?, ?)",
        )
        .bind(prefix)
        .bind(count)
        .bind(seen)
        .execute(&self.db.pool)
        .await
        .unwrap();
    }

    async fn key(&self, id: &str, name: &str) {
        sqlx::query("INSERT INTO apiKeys (id, key, name, isActive, createdAt) VALUES (?, ?, ?, 1, '2024-01-01T00:00:00Z')")
            .bind(id).bind(format!("hash-{id}")).bind(name)
            .execute(&self.db.pool).await.unwrap();
    }
}

#[tokio::test]
async fn findings_require_auth() {
    let f = fixture("privacy-findings-auth").await;
    let anonymous = f
        .router
        .clone()
        .oneshot(production_request(Method::GET, FINDINGS, ""))
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn days_must_be_7_30_or_90() {
    let f = fixture("privacy-findings-days").await;
    for bad in ["?days=0", "?days=14", "?days=abc", "?days=-7", "?days="] {
        let (status, body) = f.get(bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(body["error"], "days must be 7, 30 or 90");
    }
    for (query, days) in [("", 7), ("?days=7", 7), ("?days=30", 30), ("?days=90", 90)] {
        let (status, body) = f.get(query).await;
        assert_eq!(status, StatusCode::OK, "{query}");
        assert_eq!(body["days"], days);
        assert_eq!(body["daily"].as_array().unwrap().len(), days as usize);
    }
}

#[tokio::test]
async fn empty_database_gives_zero_filled_response() {
    let f = fixture("privacy-findings-empty").await;
    let (status, body) = f.get("?days=7").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["totals"]["total"], 0);
    assert_eq!(body["byCategory"].as_array().unwrap().len(), 0);
    assert_eq!(body["topRules"].as_array().unwrap().len(), 0);
    assert_eq!(body["byApiKey"].as_array().unwrap().len(), 0);
    assert_eq!(body["heuristicPrefixes"].as_array().unwrap().len(), 0);
    let daily = body["daily"].as_array().unwrap();
    assert_eq!(daily[0]["day"], "2024-12-26");
    assert_eq!(daily[6]["day"], "2025-01-01");
    assert!(daily.iter().all(|d| d["total"] == 0));
}

#[tokio::test]
async fn aggregates_totals_categories_rules_keys_and_days() {
    let f = fixture("privacy-findings-agg").await;
    f.key("k1", "Cursor laptop").await;
    f.finding("2025-01-01", "k1", "email", "email", "redact", 5)
        .await;
    f.finding(
        "2025-01-01",
        "k1",
        "catalog-github-pat",
        "secret",
        "block",
        2,
    )
    .await;
    f.finding("2024-12-30", "", "email", "email", "log_only", 3)
        .await;
    f.finding("2024-12-30", "gone", "ip", "ip", "log_only", 1)
        .await;
    // Outside the 7-day window, inside 30.
    f.finding("2024-12-10", "k1", "email", "email", "redact", 100)
        .await;

    let (_, body) = f.get("?days=7").await;
    assert_eq!(body["totals"]["total"], 11);
    assert_eq!(body["totals"]["blocked"], 2);
    assert_eq!(body["totals"]["redacted"], 5);
    assert_eq!(body["totals"]["logOnly"], 4);

    let cats = body["byCategory"].as_array().unwrap();
    assert_eq!(cats[0]["category"], "email");
    assert_eq!(cats[0]["total"], 8);
    assert_eq!(cats[0]["redacted"], 5);
    assert_eq!(cats[0]["logOnly"], 3);

    let rules = body["topRules"].as_array().unwrap();
    assert_eq!(rules[0]["ruleId"], "email");
    assert_eq!(rules[0]["total"], 8);
    assert_eq!(rules[1]["ruleId"], "catalog-github-pat");
    assert_eq!(body["ruleCounts"]["catalog-github-pat"], 2);

    let keys = body["byApiKey"].as_array().unwrap();
    assert_eq!(keys[0]["name"], "Cursor laptop");
    assert_eq!(keys[0]["apiKeyId"], "k1");
    assert_eq!(keys[0]["total"], 7);
    assert_eq!(keys[1]["name"], "No key / Local Chat");
    assert_eq!(keys[1]["apiKeyId"], Value::Null);
    assert_eq!(keys[1]["deleted"], false);
    assert_eq!(keys[2]["name"], "Deleted key");
    assert_eq!(keys[2]["deleted"], true);

    let daily = body["daily"].as_array().unwrap();
    assert_eq!(daily[4]["day"], "2024-12-30");
    assert_eq!(daily[4]["total"], 4);
    assert_eq!(daily[6]["total"], 7);
    assert_eq!(daily[5]["total"], 0);

    let (_, wide) = f.get("?days=30").await;
    assert_eq!(wide["totals"]["total"], 111);
}

#[tokio::test]
async fn top_rules_are_capped_and_prefixes_sorted() {
    let f = fixture("privacy-findings-caps").await;
    for i in 0..15 {
        f.finding(
            "2025-01-01",
            "",
            &format!("rule-{i:02}"),
            "secret",
            "redact",
            20 - i,
        )
        .await;
    }
    f.prefix("pk_live_", 3, "2024-12-25T10:00:00Z").await;
    f.prefix("wz-", 42, "2025-01-01T00:00:00Z").await;
    f.prefix("svc_", 17, "2024-12-31T09:00:00Z").await;
    f.prefix("old_", 99, "2024-11-01T09:00:00Z").await;

    let (_, body) = f.get("?days=7").await;
    let rules = body["topRules"].as_array().unwrap();
    assert_eq!(rules.len(), 10);
    assert_eq!(rules[0]["ruleId"], "rule-00");
    assert_eq!(body["ruleCounts"].as_object().unwrap().len(), 15);

    let prefixes = body["heuristicPrefixes"].as_array().unwrap();
    let names: Vec<&str> = prefixes
        .iter()
        .map(|p| p["prefix"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["wz-", "svc_"]);
    assert_eq!(prefixes[0]["count"], 42);
    assert_eq!(prefixes[0]["lastSeenAt"], "2025-01-01T00:00:00Z");

    let (_, wide) = f.get("?days=90").await;
    assert_eq!(wide["heuristicPrefixes"].as_array().unwrap().len(), 4);
}
