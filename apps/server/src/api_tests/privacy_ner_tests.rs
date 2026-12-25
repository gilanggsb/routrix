//! `/api/privacy/ner`: auth, the confirm rule and the idle states.
//!
//! No test here sends `{"confirm": true}`: that would start a real download. The download
//! itself is covered with a local server in `features/privacy/ner/tests`.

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

const NER: &str = "/api/privacy/ner";

struct Fixture {
    router: Router,
    cookie: String,
    csrf: String,
}

async fn fixture(name: &str) -> Fixture {
    let root = temp_test_dir(name);
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [44; 32]).unwrap());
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
    async fn call(&self, method: Method, body: &str) -> (StatusCode, Value) {
        let request = authed_request(method, NER, &self.cookie, &self.csrf, body);
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        (status, response_json(response).await)
    }
}

#[tokio::test]
async fn ner_routes_need_a_session_and_csrf() {
    let f = fixture("privacy-ner-auth").await;
    for method in [Method::GET, Method::POST, Method::DELETE] {
        let body = json!({"confirm": true}).to_string();
        let anonymous = f
            .router
            .clone()
            .oneshot(production_request(method.clone(), NER, &body))
            .await
            .unwrap();
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED, "{method}");
    }
    // A session without the CSRF header may read, but not change anything.
    for method in [Method::POST, Method::DELETE] {
        let mut no_csrf = production_request(method.clone(), NER, r#"{"confirm":true}"#);
        no_csrf
            .headers_mut()
            .insert(axum::http::header::COOKIE, f.cookie.parse().unwrap());
        let rejected = f.router.clone().oneshot(no_csrf).await.unwrap();
        assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED, "{method}");
    }
}

#[tokio::test]
async fn get_reports_the_status_without_paths_or_urls() {
    let f = fixture("privacy-ner-get").await;
    let (status, body) = f.call(Method::GET, "").await;
    assert_eq!(status, StatusCode::OK);
    // On a platform with no pinned runtime the state is `unavailable`; both are idle.
    let state = body["state"].as_str().unwrap();
    assert!(["not_installed", "unavailable"].contains(&state), "{state}");
    assert_eq!(body["license"], "Apache-2.0");
    let text = body.to_string();
    assert!(
        !text.contains("http") && !text.contains("routrix-"),
        "{text}"
    );
}

#[tokio::test]
async fn post_without_confirm_true_is_400_and_starts_nothing() {
    let f = fixture("privacy-ner-confirm").await;
    for body in [
        "{}",
        r#"{"confirm":false}"#,
        r#"{"confirm":"true"}"#,
        r#"{"confirm":1}"#,
        r#"{"other":true}"#,
        "[]",
        "not json",
        "",
    ] {
        let (status, _) = f.call(Method::POST, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "body {body:?}");
    }
    let (_, body) = f.call(Method::GET, "").await;
    assert_ne!(body["state"], "downloading");
}

#[tokio::test]
async fn delete_when_nothing_is_installed_is_ok() {
    let f = fixture("privacy-ner-delete").await;
    let (status, body) = f.call(Method::DELETE, "").await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(body["state"], "downloading");
}
