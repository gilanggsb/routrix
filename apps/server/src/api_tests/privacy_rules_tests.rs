use std::sync::Arc;

use axum::{Router, http::Method, http::StatusCode};
use serde_json::{Value, json};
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

const RULES: &str = "/api/privacy/rules";

struct Fixture {
    router: Router,
    cookie: String,
    csrf: String,
}

async fn fixture(name: &str) -> Fixture {
    let root = temp_test_dir(name);
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [43; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let (router, _state) = production_router_and_state_for_test(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db),
        Some(keys),
        Arc::new(ManualClock::new(1_735_689_600)),
    );
    let router = router.layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4321".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    Fixture {
        router,
        cookie,
        csrf,
    }
}

impl Fixture {
    async fn list(&self) -> (StatusCode, Value) {
        let request = authed_request(Method::GET, RULES, &self.cookie, &self.csrf, "");
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        (status, response_json(response).await)
    }

    async fn save_custom_rule(&self) {
        let body = json!({"privacyFirewall": {
            "mode": "redact",
            "categories": {"secret": "redact"},
            "customRules": [{
                "id": "acme-key", "keywords": ["acme"], "regex": "ACME-[0-9]{4}",
                "category": "secret", "enabled": true
            }]
        }})
        .to_string();
        let request = authed_request(
            Method::PATCH,
            "/api/settings",
            &self.cookie,
            &self.csrf,
            &body,
        );
        let response = self.router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
}

fn find<'a>(rules: &'a [Value], id: &str) -> &'a Value {
    rules
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("missing rule {id}"))
}

#[tokio::test]
async fn rules_require_auth() {
    let f = fixture("privacy-rules-auth").await;
    let anonymous = f
        .router
        .clone()
        .oneshot(production_request(Method::GET, RULES, ""))
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn lists_builtin_catalog_and_custom_rules_sorted() {
    let f = fixture("privacy-rules-list").await;
    f.save_custom_rule().await;
    let (status, body) = f.list().await;
    assert_eq!(status, StatusCode::OK);
    let rules = body["rules"].as_array().unwrap();

    let email = find(rules, "pii-email");
    assert_eq!(email["category"], "email");
    assert_eq!(email["source"], "builtin");
    assert_eq!(email["locked"], false);

    let known = find(rules, "routrix-known-credential");
    assert_eq!(known["locked"], true);
    assert_eq!(known["category"], "credential");

    for removed in ["ner-person", "ner-address"] {
        assert!(rules.iter().all(|r| r["id"] != removed), "{removed}");
    }
    assert_eq!(find(rules, "ner-address-cue")["category"], "address");

    let catalog = rules
        .iter()
        .find(|r| r["source"] == "catalog")
        .expect("a catalog rule");
    assert!(catalog["id"].as_str().unwrap().starts_with("catalog-"));
    assert_eq!(catalog["category"], "secret");
    assert_eq!(catalog["locked"], false);

    let custom = find(rules, "custom-acme-key");
    assert_eq!(custom["source"], "custom");
    assert_eq!(custom["category"], "secret");

    let ids: Vec<&str> = rules.iter().map(|r| r["id"].as_str().unwrap()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
}
