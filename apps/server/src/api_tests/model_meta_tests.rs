//! Model capabilities and test results are stored per routed model ID, and the
//! provider prefix is unique, renames the saved models and routes requests.

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderValue, Method, Request, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
    setup_outbound_db_router, spawn_http_script_server,
};

fn answer(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

async fn send(
    router: &Router,
    cookie: &str,
    csrf: &str,
    method: Method,
    uri: &str,
    body: Value,
    model_test: bool,
) -> (StatusCode, Value) {
    let mut request: Request<Body> = authed_request(method, uri, cookie, csrf, &body.to_string());
    if model_test {
        request
            .headers_mut()
            .insert("x-routrix-model-test", HeaderValue::from_static("1"));
    }
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn model_meta_and_provider_prefix() {
    let completion = json!({
        "id": "up_1", "object": "chat.completion", "model": "m",
        "choices": [{ "index": 0, "finish_reason": "stop",
            "message": { "role": "assistant", "content": "ok" } }],
        "usage": { "prompt_tokens": 1, "completion_tokens": 1 }
    })
    .to_string();
    let (port, captured, upstream) = spawn_http_script_server(vec![
        answer("200 OK", &completion),
        answer("200 OK", &completion),
        answer("400 Bad Request", r#"{"error":"sk-echoed"}"#),
    ])
    .await;
    let base_url = format!("http://up.example:{port}/v1");
    let (root, db, _keys, router) = setup_outbound_db_router(
        "api-model-meta",
        0x74u8,
        1_765_340_000,
        "127.0.0.1:4323",
        vec![localhost_entry("up.example")],
        vec![port],
    )
    .await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    let call = async |method: Method, uri: &str, body: Value| {
        send(&router, &cookie, &csrf, method, uri, body, false).await
    };
    let test_model = async |model: &str, marked: bool| {
        let body = json!({"model": model, "messages": [{"role": "user", "content": "ping"}]});
        send(
            &router,
            &cookie,
            &csrf,
            Method::POST,
            "/api/dashboard/chat/completions",
            body,
            marked,
        )
        .await
        .0
    };
    let models = async || call(Method::GET, "/api/models", json!({})).await.1;

    let connection = json!({"id": "c1", "provider": "openai", "name": "c1",
        "data": {"baseUrl": base_url, "apiKey": "up-key"}});
    let (status, _) = call(Method::POST, "/api/providers", connection).await;
    assert_eq!(status, StatusCode::CREATED);

    let add = |capabilities: Value| json!({"alias": "openai/gpt-4o", "model": "openai/gpt-4o", "capabilities": capabilities});
    let (status, _) = call(Method::PUT, "/api/models", add(json!(["magic"]))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(Method::PUT, "/api/models", add(json!(["chat", "audio"]))).await;
    assert_eq!(status, StatusCode::OK);
    let meta = models().await["modelMeta"]["openai/gpt-4o"].clone();
    assert_eq!(meta["capabilities"], json!(["chat", "audio"]));
    assert_eq!(meta["family"], "GPT");
    assert_eq!(meta["lastTest"], Value::Null);

    // A stale cached family value stored in SQLite is recomputed on read.
    sqlx::query("UPDATE kv SET value = json_set(value, '$.family', 'GPT-4o') WHERE scope = 'model_meta' AND key = 'openai/gpt-4o'")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(
        models().await["modelMeta"]["openai/gpt-4o"]["family"],
        "GPT"
    );

    // An ordinary chat is not a model test.
    assert_eq!(test_model("openai/gpt-4o", false).await, StatusCode::OK);
    assert_eq!(
        models().await["modelMeta"]["openai/gpt-4o"]["lastTest"],
        Value::Null
    );
    assert_eq!(test_model("openai/gpt-4o", true).await, StatusCode::OK);
    let meta = models().await["modelMeta"]["openai/gpt-4o"].clone();
    assert_eq!(meta["lastTest"]["ok"], true);
    assert_eq!(meta["capabilities"], json!(["chat", "audio"]));

    let node = |id: &str, prefix: &str| {
        json!({"id": id, "type": "openai-compatible", "name": id,
            "data": {"baseUrl": base_url, "prefix": prefix}})
    };
    let (status, _) = call(Method::POST, "/api/provider-nodes", node("n1", "nodepre")).await;
    assert_eq!(status, StatusCode::CREATED);
    for (provider, prefix, expected) in [
        ("openai", "claude", StatusCode::CONFLICT),
        ("openai", "NodePre", StatusCode::CONFLICT),
        ("openai", "n1", StatusCode::CONFLICT),
        ("openai", "a/b", StatusCode::BAD_REQUEST),
        ("nobody", "free", StatusCode::NOT_FOUND),
        ("openai", "oa", StatusCode::OK),
        ("n1", "OA", StatusCode::CONFLICT),
    ] {
        let uri = format!("/api/provider-prefix/{provider}");
        let (status, _) = call(Method::PUT, &uri, json!({ "prefix": prefix })).await;
        assert_eq!(status, expected, "{provider} {prefix}");
    }
    let (status, _) = call(Method::POST, "/api/provider-nodes", node("n2", "oa")).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let listed = models().await;
    assert_eq!(listed["providerPrefixes"]["openai"], "oa");
    assert_eq!(listed["aliases"], json!({"oa/gpt-4o": "oa/gpt-4o"}));
    assert_eq!(listed["modelMeta"]["oa/gpt-4o"]["lastTest"]["ok"], true);

    // The new prefix routes, and a failed test keeps the status only.
    assert_ne!(test_model("oa/gpt-4o", true).await, StatusCode::OK);
    assert_eq!(captured.lock().unwrap().len(), 3);
    let test = models().await["modelMeta"]["oa/gpt-4o"]["lastTest"].clone();
    assert_eq!(test["ok"], false);
    assert!(!test["error"].as_str().unwrap().is_empty());
    assert!(!test.to_string().contains("sk-echoed"));

    // A node prefix renames its saved models too.
    let entry = json!({"alias": "nodepre/m1", "model": "nodepre/m1"});
    assert_eq!(
        call(Method::PUT, "/api/models", entry).await.0,
        StatusCode::OK
    );
    let (status, _) = call(
        Method::PUT,
        "/api/provider-prefix/n1",
        json!({"prefix": "fresh"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(models().await["aliases"]["fresh/m1"], "fresh/m1");

    let (status, _) = call(
        Method::DELETE,
        "/api/models/alias",
        json!({"alias": "oa/gpt-4o"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(models().await["modelMeta"]["oa/gpt-4o"].is_null());

    upstream.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

/// A router with a logged-in caller for `(method, uri, body)` requests.
async fn setup(
    name: &str,
    seed: u8,
    hosts: Vec<u16>,
) -> (
    std::path::PathBuf,
    std::sync::Arc<crate::shared::db_core::Database>,
    Router,
    String,
    String,
) {
    let (root, db, _keys, router) = setup_outbound_db_router(
        name,
        seed,
        1_765_340_000,
        "127.0.0.1:4323",
        vec![localhost_entry("up.example")],
        hosts,
    )
    .await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    (root, db, router, cookie, csrf)
}

fn node(prefix: &str, name: &str) -> Value {
    json!({"id": "n1", "type": "openai-compatible", "name": name,
        "data": {"baseUrl": "http://up.example:9/v1", "prefix": prefix}})
}

fn entry(model: &str) -> Value {
    json!({"alias": model, "model": model})
}

#[tokio::test]
async fn node_update_without_a_prefix_change_keeps_model_names() {
    let (root, db, router, cookie, csrf) = setup("api-node-same-prefix", 0x75, vec![9]).await;
    let call = async |method: Method, uri: &str, body: Value| {
        send(&router, &cookie, &csrf, method, uri, body, false).await
    };
    let (status, _) = call(Method::POST, "/api/provider-nodes", node("pre", "a")).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = call(Method::PUT, "/api/models", entry("n1/m")).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = call(Method::PUT, "/api/provider-nodes/n1", node("pre", "b")).await;
    assert_eq!(status, StatusCode::OK);
    let listed = call(Method::GET, "/api/models", json!({})).await.1;
    assert_eq!(listed["aliases"], json!({"n1/m": "n1/m"}));

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn prefix_rename_never_overwrites_and_covers_custom_models() {
    let (root, db, router, cookie, csrf) = setup("api-prefix-conflict", 0x76, vec![9]).await;
    let call = async |method: Method, uri: &str, body: Value| {
        send(&router, &cookie, &csrf, method, uri, body, false).await
    };
    let (status, _) = call(Method::POST, "/api/provider-nodes", node("pre", "a")).await;
    assert_eq!(status, StatusCode::CREATED);
    for model in ["pre/a", "pre/m", "new/m"] {
        let (status, _) = call(Method::PUT, "/api/models", entry(model)).await;
        assert_eq!(status, StatusCode::OK);
    }
    for (key, value) in [
        ("pre/c", r#"{"id":"pre/c","providerAlias":"pre"}"#),
        (
            "pre/other",
            r#"{"id":"pre/other","providerAlias":"openrouter"}"#,
        ),
    ] {
        sqlx::query("INSERT INTO kv (scope, key, value) VALUES ('custom_models', ?, ?)")
            .bind(key)
            .bind(value)
            .execute(&db.pool)
            .await
            .unwrap();
    }
    let custom = async || {
        sqlx::query_as::<_, (String, String)>(
            "SELECT key, value FROM kv WHERE scope = 'custom_models' ORDER BY key",
        )
        .fetch_all(&db.pool)
        .await
        .unwrap()
    };
    let before = custom().await;
    let aliases = json!({"new/m": "new/m", "pre/a": "pre/a", "pre/m": "pre/m"});

    for (uri, body) in [
        ("/api/provider-prefix/n1", json!({"prefix": "new"})),
        ("/api/provider-nodes/n1", node("new", "renamed")),
    ] {
        let (status, _) = call(Method::PUT, uri, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{uri}");
        let listed = call(Method::GET, "/api/models", json!({})).await.1;
        assert_eq!(listed["aliases"], aliases, "{uri}");
        assert_eq!(custom().await, before, "{uri}");
        let saved = db.get_provider_node("n1").await.unwrap().unwrap();
        assert_eq!(
            (saved.name.as_str(), &saved.data["prefix"]),
            ("a", &json!("pre"))
        );
    }

    let (status, _) = call(
        Method::DELETE,
        "/api/models/alias",
        json!({"alias": "new/m"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        Method::PUT,
        "/api/provider-prefix/n1",
        json!({"prefix": "new"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let listed = call(Method::GET, "/api/models", json!({})).await.1;
    assert_eq!(
        listed["aliases"],
        json!({"new/a": "new/a", "new/m": "new/m"})
    );
    let after = custom().await;
    let keys: Vec<&str> = after.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["new/c", "pre/other"]);
    assert_eq!(
        serde_json::from_str::<Value>(&after[0].1).unwrap(),
        json!({"id": "new/c", "providerAlias": "new"})
    );

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn prefix_rename_keeps_model_meta_and_an_unchanged_prefix_writes_nothing() {
    let (root, db, router, cookie, csrf) = setup("api-prefix-meta", 0x78, vec![9]).await;
    let call = async |method: Method, uri: &str, body: Value| {
        send(&router, &cookie, &csrf, method, uri, body, false).await
    };
    let (status, _) = call(Method::POST, "/api/provider-nodes", node("pre", "a")).await;
    assert_eq!(status, StatusCode::CREATED);
    // The user alias keeps `new/m` saved without a model entry of that name.
    for body in [entry("pre/m"), json!({"alias": "fast", "model": "new/m"})] {
        let (status, _) = call(Method::PUT, "/api/models", body).await;
        assert_eq!(status, StatusCode::OK);
    }
    for (key, value) in [("pre/m", "old"), ("new/m", "kept")] {
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES ('model_meta', ?, ?)")
            .bind(key)
            .bind(value)
            .execute(&db.pool)
            .await
            .unwrap();
    }
    let stored = async || {
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT scope, key, value FROM kv ORDER BY scope, key",
        )
        .fetch_all(&db.pool)
        .await
        .unwrap()
    };
    let before = stored().await;

    let uri = "/api/provider-prefix/n1";
    for (prefix, expected) in [("new", StatusCode::CONFLICT), ("pre", StatusCode::OK)] {
        let (status, _) = call(Method::PUT, uri, json!({ "prefix": prefix })).await;
        assert_eq!(status, expected, "{prefix}");
        assert_eq!(stored().await, before, "{prefix}");
    }

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn prefix_rename_drops_colliding_meta_of_unsaved_models() {
    let (root, db, router, cookie, csrf) = setup("api-prefix-orphan-meta", 0x79, vec![9]).await;
    let call = async |method: Method, uri: &str, body: Value| {
        send(&router, &cookie, &csrf, method, uri, body, false).await
    };
    let (status, _) = call(Method::POST, "/api/provider-nodes", node("pre", "a")).await;
    assert_eq!(status, StatusCode::CREATED);
    let meta = async || {
        sqlx::query_as::<_, (String, String)>(
            "SELECT key, value FROM kv WHERE scope = 'model_meta' ORDER BY key",
        )
        .fetch_all(&db.pool)
        .await
        .unwrap()
    };
    let add_meta = async |rows: &[(&str, &str)]| {
        for (key, value) in rows {
            sqlx::query("INSERT INTO kv (scope, key, value) VALUES ('model_meta', ?, ?)")
                .bind(key)
                .bind(value)
                .execute(&db.pool)
                .await
                .unwrap();
        }
    };
    let pair = |key: &str, value: &str| (key.to_owned(), value.to_owned());

    // `pre/m` is saved and its new name is a leftover; for `x` it is the reverse.
    for model in ["pre/m", "new/x"] {
        let (status, _) = call(Method::PUT, "/api/models", entry(model)).await;
        assert_eq!(status, StatusCode::OK);
    }
    add_meta(&[
        ("pre/m", "saved"),
        ("new/m", "leftover"),
        ("pre/x", "leftover"),
        ("new/x", "saved"),
    ])
    .await;
    let uri = "/api/provider-prefix/n1";
    let (status, _) = call(Method::PUT, uri, json!({"prefix": "new"})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        meta().await,
        [pair("new/m", "saved"), pair("new/x", "saved")]
    );

    // A node update renames the same way.
    add_meta(&[("next/m", "leftover")]).await;
    let (status, _) = call(Method::PUT, "/api/provider-nodes/n1", node("next", "a")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        meta().await,
        [pair("next/m", "saved"), pair("next/x", "saved")]
    );

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn model_test_outcome_survives_a_failed_save() {
    let completion = json!({
        "id": "up_1", "object": "chat.completion", "model": "m",
        "choices": [{ "index": 0, "finish_reason": "stop",
            "message": { "role": "assistant", "content": "ok" } }]
    })
    .to_string();
    let (port, _captured, upstream) =
        spawn_http_script_server(vec![answer("200 OK", &completion)]).await;
    let (root, db, router, cookie, csrf) = setup("api-model-test-save", 0x77, vec![port]).await;
    let call = async |method: Method, uri: &str, body: Value, marked: bool| {
        send(&router, &cookie, &csrf, method, uri, body, marked)
            .await
            .0
    };
    let connection = json!({"id": "c1", "provider": "openai", "name": "c1",
        "data": {"baseUrl": format!("http://up.example:{port}/v1"), "apiKey": "up-key"}});
    let status = call(Method::POST, "/api/providers", connection, false).await;
    assert_eq!(status, StatusCode::CREATED);
    let status = call(Method::PUT, "/api/models", entry("openai/gpt-4o"), false).await;
    assert_eq!(status, StatusCode::OK);
    sqlx::query(
        "CREATE TRIGGER no_meta BEFORE INSERT ON kv WHEN NEW.scope = 'model_meta'
         BEGIN SELECT RAISE(ABORT, 'meta write refused'); END",
    )
    .execute(&db.pool)
    .await
    .unwrap();

    let body = json!({"model": "openai/gpt-4o", "messages": [{"role": "user", "content": "ping"}]});
    let status = call(Method::POST, "/api/dashboard/chat/completions", body, true).await;
    assert_eq!(status, StatusCode::OK);

    upstream.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn provider_node_auto_assigns_unique_short_prefix_when_omitted() {
    let (root, db, router, cookie, csrf) = setup("api-auto-node-prefix", 0x7a, vec![9]).await;
    let call = async |method: Method, uri: &str, body: Value| {
        send(&router, &cookie, &csrf, method, uri, body, false).await
    };
    let make_node = |id: &str, name: &str, prefix: Option<&str>| {
        let mut data = json!({ "baseUrl": "http://up.example:9/v1" });
        if let Some(p) = prefix {
            data["prefix"] = json!(p);
        }
        json!({ "id": id, "type": "openai-compatible", "name": name, "data": data })
    };

    // First node omits prefix -> "weize"
    let (status, body) = call(
        Method::POST,
        "/api/provider-nodes",
        make_node("openai-compatible-chat-111", "Weize Router", None),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["node"]["data"]["prefix"], "weize");

    // Second node with distinct word omits prefix -> "weize-prem"
    let (status, body) = call(
        Method::POST,
        "/api/provider-nodes",
        make_node(
            "openai-compatible-chat-222",
            "Weize Router Premium",
            Some(""),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["node"]["data"]["prefix"], "weize-prem");

    // Third node with colliding name omits prefix -> "weize-2"
    let (status, body) = call(
        Method::POST,
        "/api/provider-nodes",
        make_node("openai-compatible-chat-333", "Weize Router", None),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["node"]["data"]["prefix"], "weize-2");

    // Invalid explicit prefix is rejected with 400.
    let (status, _) = call(
        Method::POST,
        "/api/provider-nodes",
        make_node("openai-compatible-chat-444", "Bad Prefix", Some("a/b")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Legacy node saved directly without prefix gets auto-assigned and renames models on PUT.
    sqlx::query(
        "INSERT INTO providerNodes (id, type, name, data, createdAt, updatedAt)
         VALUES ('legacy-uuid-node', 'openai-compatible', 'Acme Proxy Fast', '{\"baseUrl\":\"http://up.example:9/v1\"}', '2026-12-30T00:00:00Z', '2026-12-30T00:00:00Z')",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let (status, _) = call(Method::PUT, "/api/models", entry("legacy-uuid-node/gpt-4o")).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(
        Method::PUT,
        "/api/provider-nodes/legacy-uuid-node",
        make_node("legacy-uuid-node", "Acme Proxy Fast", None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["node"]["data"]["prefix"], "acme-fast");
    let listed = call(Method::GET, "/api/models", json!({})).await.1;
    assert_eq!(listed["aliases"]["acme-fast/gpt-4o"], "acme-fast/gpt-4o");

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn first_connection_sets_or_auto_assigns_prefix_atomically_and_rejects_conflicts() {
    let (root, db, router, cookie, csrf) = setup("api-conn-auto-prefix", 0x7b, vec![9]).await;
    let call = async |method: Method, uri: &str, body: Value| {
        send(&router, &cookie, &csrf, method, uri, body, false).await
    };
    let conn = |id: &str, provider: &str, name: &str, prefix: Option<&str>| {
        let mut body = json!({
            "id": id,
            "provider": provider,
            "name": name,
            "data": { "baseUrl": "http://up.example:9/v1", "apiKey": "sk-test" }
        });
        if let Some(p) = prefix {
            body["prefix"] = json!(p);
        }
        body
    };

    // Invalid prefix rejects 400 and writes 0 connections.
    let (status, _) = call(
        Method::POST,
        "/api/providers",
        conn("c-bad", "openai", "Bad", Some("a/b")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        db.list_provider_connections_redacted()
            .await
            .unwrap()
            .is_empty()
    );

    // Conflicting prefix rejects 409 and writes 0 connections.
    let (status, _) = call(
        Method::POST,
        "/api/providers",
        conn("c-conflict", "openai", "Conflict", Some("claude")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        db.list_provider_connections_redacted()
            .await
            .unwrap()
            .is_empty()
    );

    // First connection on built-in provider saves custom prefix atomically.
    let (status, _) = call(
        Method::POST,
        "/api/providers",
        conn("c-oa-1", "openai", "Primary", Some("oa")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let listed = call(Method::GET, "/api/models", json!({})).await.1;
    assert_eq!(listed["providerPrefixes"]["openai"], "oa");

    // Second connection attempting to change prefix returns 409 without adding connection or changing prefix.
    let (status, _) = call(
        Method::POST,
        "/api/providers",
        conn("c-oa-2", "openai", "Secondary", Some("oa-next")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        db.list_provider_connections_redacted().await.unwrap().len(),
        1
    );
    let listed = call(Method::GET, "/api/models", json!({})).await.1;
    assert_eq!(listed["providerPrefixes"]["openai"], "oa");

    // Legacy custom node with no prefix gets auto-assigned on first connection when prefix omitted.
    sqlx::query(
        "INSERT INTO providerNodes (id, type, name, data, createdAt, updatedAt)
         VALUES ('legacy-node-1', 'openai-compatible', 'Weize Router Pro', '{\"baseUrl\":\"http://up.example:9/v1\"}', '2026-12-30T00:00:00Z', '2026-12-30T00:00:00Z')",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let (status, _) = call(
        Method::POST,
        "/api/providers",
        conn("c-leg-1", "legacy-node-1", "Main", None),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let saved_node = db
        .get_provider_node("legacy-node-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved_node.data["prefix"], "weize-pro");

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
