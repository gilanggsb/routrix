//! The environment store never returns a value, seals it at rest, and only a
//! caller who proves the password may change it.

use std::sync::Arc;

use axum::{
    Router,
    http::{HeaderValue, Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::Row;
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, login, response_json, setup_outbound_db_router,
};
use crate::{
    db::Database,
    features::providers::env_vars::{EnvVarError, resolve_env_var},
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    shared::http::REAUTH_PASSWORD_HEADER,
};

const URI: &str = "/api/provider-env";
const SECRET: &str = "env-fixture-secret";

struct Fixture {
    root: std::path::PathBuf,
    db: Arc<Database>,
    keys: Arc<dyn ExternalKeyProvider>,
    router: Router,
    cookie: String,
    csrf: String,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let (root, db, keys, router) = setup_outbound_db_router(
            name,
            0x72u8,
            1_765_340_000,
            "127.0.0.1:4321",
            vec![("api.openai.com", "93.184.216.34".parse().unwrap())],
            vec![],
        )
        .await;
        let cookie = cookie_from(&login(&router, PASSWORD).await);
        let csrf = csrf_for(&router, &cookie).await;
        Self {
            root,
            db,
            keys,
            router,
            cookie,
            csrf,
        }
    }

    async fn send_as(
        &self,
        method: Method,
        uri: &str,
        body: &Value,
        password: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut request = authed_request(method, uri, &self.cookie, &self.csrf, &body.to_string());
        if let Some(password) = password {
            request.headers_mut().insert(
                REAUTH_PASSWORD_HEADER,
                HeaderValue::from_str(password).unwrap(),
            );
        }
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        (status, response_json(response).await)
    }

    async fn send(&self, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
        self.send_as(method, uri, &body, Some(PASSWORD)).await
    }

    async fn create(&self, name: &str, value: &str) {
        let (status, _) = self
            .send(Method::POST, URI, json!({"name": name, "value": value}))
            .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    async fn list(&self) -> Value {
        let (status, body) = self.send_as(Method::GET, URI, &json!({}), None).await;
        assert_eq!(status, StatusCode::OK);
        body
    }

    async fn stored_value(&self, name: &str) -> String {
        sqlx::query("SELECT value FROM providerEnvVars WHERE name = ?")
            .bind(name)
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
            .get("value")
    }

    async fn finish(self) {
        self.db.close().await;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn create_then_list_never_returns_value() {
    let f = Fixture::new("env-list").await;
    let (status, created) = f
        .send(
            Method::POST,
            URI,
            json!({"name": "TOKEN_A", "value": SECRET}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(!created.to_string().contains(SECRET));

    let listed = f.list().await;
    assert_eq!(
        listed,
        json!([{"name": "TOKEN_A", "updatedAt": created["updatedAt"], "usedBy": []}])
    );

    let (status, updated) = f
        .send(
            Method::PUT,
            "/api/provider-env/TOKEN_A",
            json!({"value": "next-secret"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!updated.to_string().contains("next-secret"));
    assert_eq!(
        resolve_env_var(&f.db, f.keys.as_ref(), "TOKEN_A")
            .await
            .unwrap(),
        "next-secret"
    );

    let (status, _) = f
        .send(Method::DELETE, "/api/provider-env/TOKEN_A", json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(f.list().await, json!([]));
    assert!(matches!(
        resolve_env_var(&f.db, f.keys.as_ref(), "TOKEN_A").await,
        Err(EnvVarError::Missing(name)) if name == "TOKEN_A"
    ));

    for (method, body) in [
        (Method::PUT, json!({"value": "x"})),
        (Method::DELETE, json!({})),
    ] {
        let (status, _) = f.send(method, "/api/provider-env/TOKEN_A", body).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    f.finish().await;
}

#[tokio::test]
async fn value_is_stored_sealed_and_survives_key_rotation() {
    let f = Fixture::new("env-sealed").await;
    f.create("TOKEN_A", SECRET).await;
    let stored = f.stored_value("TOKEN_A").await;
    assert!(stored.starts_with("rtxe:"));
    assert!(!stored.contains(SECRET));

    let mut keys = InMemoryKeyProvider::single(1, [0x72; 32]).unwrap();
    keys.add_version(2, [0x73; 32], true).unwrap();
    assert_eq!(
        f.db.rotate_encryption_key(&keys, 2, false).await.unwrap(),
        1
    );
    assert!(
        f.stored_value("TOKEN_A")
            .await
            .starts_with("rtxe:v1:00000002:")
    );
    assert_eq!(
        resolve_env_var(&f.db, &keys, "TOKEN_A").await.unwrap(),
        SECRET
    );
    f.finish().await;
}

#[tokio::test]
async fn backup_export_and_import_restore_variables() {
    let f = Fixture::new("env-backup").await;
    f.create("TOKEN_A", SECRET).await;
    let keys = f.keys.as_ref();

    let local = f.db.export_database(keys).await.unwrap();
    let exported = local["providerEnvVars"][0]["value"].as_str().unwrap();
    assert!(exported.starts_with("rtxe:"));
    assert!(!local.to_string().contains(SECRET));
    let portable = f.db.export_database_portable(keys).await.unwrap();

    for (bundle, is_portable) in [(&local, false), (&portable, true)] {
        let (status, _) = f
            .send(Method::DELETE, "/api/provider-env/TOKEN_A", json!({}))
            .await;
        assert_eq!(status, StatusCode::OK);
        f.create("EXTRA", SECRET).await;
        if is_portable {
            f.db.import_database_portable(keys, bundle).await.unwrap();
        } else {
            f.db.import_database(keys, bundle).await.unwrap();
        }
        assert!(f.stored_value("TOKEN_A").await.starts_with("rtxe:"));
        assert_eq!(
            resolve_env_var(&f.db, keys, "TOKEN_A").await.unwrap(),
            SECRET
        );
        assert!(matches!(
            resolve_env_var(&f.db, keys, "EXTRA").await,
            Err(EnvVarError::Missing(_))
        ));
    }

    // A bundle made before the env store leaves the stored values alone.
    let mut older = local.clone();
    older.as_object_mut().unwrap().remove("providerEnvVars");
    f.db.import_database(keys, &older).await.unwrap();
    assert_eq!(
        resolve_env_var(&f.db, keys, "TOKEN_A").await.unwrap(),
        SECRET
    );
    f.finish().await;
}

#[tokio::test]
async fn delete_in_use_returns_409() {
    let f = Fixture::new("env-in-use").await;
    f.create("TOKEN_A", SECRET).await;
    f.create("TOKEN", SECRET).await;
    for (id, data) in [
        (
            "c1",
            json!({"headers": [{"name": "x-team", "value": "Bearer {{TOKEN_A}}"}]}),
        ),
        // Rows without headers are tolerated.
        ("c2", json!({})),
    ] {
        let body = json!({"id": id, "provider": "openai", "name": id, "data": data});
        let (status, _) = f.send(Method::POST, "/api/providers", body).await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let users = json!([{"id": "c1", "name": "c1"}]);
    let listed = f.list().await;
    assert_eq!(listed[0]["usedBy"], json!([]), "TOKEN is not TOKEN_A");
    assert_eq!(listed[1]["usedBy"], users);

    let (status, body) = f
        .send(Method::DELETE, "/api/provider-env/TOKEN_A", json!({}))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["usedBy"], users);
    assert!(f.stored_value("TOKEN_A").await.starts_with("rtxe:"));

    let (status, _) = f
        .send(Method::DELETE, "/api/provider-env/TOKEN", json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    f.finish().await;
}

#[tokio::test]
async fn invalid_name_400() {
    let f = Fixture::new("env-invalid").await;
    for body in [
        json!({"name": "lower", "value": "v"}),
        json!({"name": "1A", "value": "v"}),
        json!({"name": " A", "value": "v"}),
        json!({"value": "v"}),
        json!({"name": "A", "value": ""}),
        json!({"name": "A", "value": "v".repeat(4097)}),
        json!({"name": "A"}),
    ] {
        let (status, _) = f.send(Method::POST, URI, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    let (status, _) = f
        .send(
            Method::PUT,
            "/api/provider-env/lower",
            json!({"value": "v"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(f.list().await, json!([]));

    f.create("A", &"v".repeat(4096)).await;
    let (status, _) = f
        .send(Method::POST, URI, json!({"name": "A", "value": "other"}))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    f.finish().await;
}

#[tokio::test]
async fn write_without_reauth_is_rejected() {
    let f = Fixture::new("env-reauth").await;
    f.create("TOKEN_A", SECRET).await;
    let before = f.stored_value("TOKEN_A").await;

    for (method, uri, body) in [
        (Method::POST, URI, json!({"name": "B", "value": "v"})),
        (
            Method::PUT,
            "/api/provider-env/TOKEN_A",
            json!({"value": "v"}),
        ),
        (Method::DELETE, "/api/provider-env/TOKEN_A", json!({})),
    ] {
        let (status, payload) = f.send_as(method.clone(), uri, &body, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
        assert_eq!(payload, json!({"error": "reauth_required"}));
        let (status, _) = f
            .send_as(method.clone(), uri, &body, Some("not-the-password"))
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
    }
    assert_eq!(f.stored_value("TOKEN_A").await, before);
    assert_eq!(f.list().await.as_array().unwrap().len(), 1);
    f.finish().await;
}
