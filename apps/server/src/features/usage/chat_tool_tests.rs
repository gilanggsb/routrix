use std::fs;

use serde_json::{Value, json};

use super::chat_tool::{AliasKind, AliasMap, ToolError, run_usage_tool, usage_tool_definitions};
use crate::{
    db::{Database, UsageRecordInput},
    shared::http::format_epoch_utc,
};

const SECRET: &[u8] = b"test-alias-secret";

fn now_iso() -> (String, String) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    format_epoch_utc(secs)
}

async fn open_db(name: &str) -> Database {
    let root = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("routrix-chat-tool-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let db = Database::open(&root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    db
}

async fn record(db: &Database, id: &str, status: i64, body: Value, key: &str, conn: &str) {
    let (date, ts) = now_iso();
    db.record_usage_and_detail(&UsageRecordInput {
        timestamp: ts,
        date_key: date,
        provider: Some("openai".to_owned()),
        model: Some("gpt-4o".to_owned()),
        connection_id: Some(conn.to_owned()),
        api_key_id: Some(key.to_owned()),
        endpoint: Some("/v1/chat/completions".to_owned()),
        prompt_tokens: 10,
        completion_tokens: 5,
        cached_tokens: 0,
        cost: 0.01,
        meta: None,
        detail_id: id.to_owned(),
        status,
        detail_data: json!({"provider": {"response": {"status": status, "body": body}}}),
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn usage_tool_aliases_ids() {
    let db = open_db("alias").await;
    record(
        &db,
        "d-1",
        200,
        Value::Null,
        "real-key-id-1",
        "real-conn-id-1",
    )
    .await;
    record(
        &db,
        "d-2",
        200,
        Value::Null,
        "real-key-id-1",
        "real-conn-id-1",
    )
    .await;
    let mut aliases = AliasMap::new(SECRET);
    let a = run_usage_tool(
        &db,
        "usage_breakdown",
        r#"{"period":"all","group":"apiKeys"}"#,
        &mut aliases,
    )
    .await
    .unwrap();
    let b = run_usage_tool(
        &db,
        "usage_breakdown",
        r#"{"group":"accounts"}"#,
        &mut aliases,
    )
    .await
    .unwrap();
    let c = run_usage_tool(&db, "usage_request_details", "{}", &mut aliases)
        .await
        .unwrap();
    for out in [&a, &b, &c] {
        let text = out.to_string();
        assert!(!text.contains("real-key-id-1"), "{text}");
        assert!(!text.contains("real-conn-id-1"), "{text}");
    }
    let mut fresh = AliasMap::new(SECRET);
    let key = fresh.alias(AliasKind::Key, "real-key-id-1");
    let conn = fresh.alias(AliasKind::Conn, "real-conn-id-1");
    assert_eq!(a["items"][0]["id"], key.as_str());
    assert_eq!(b["items"][0]["id"], conn.as_str());
    assert_eq!(c["items"][0]["connection"], conn.as_str());
    assert_eq!(c["items"][1]["connection"], conn.as_str());
    let entries = aliases.entries();
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .any(|(alias, name)| *alias == key && name == "deleted key")
    );
}

#[tokio::test]
async fn usage_tool_drops_error_preview() {
    let db = open_db("preview").await;
    let secret = "SECRET-UPSTREAM-BODY";
    record(
        &db,
        "d-1",
        429,
        json!({"error": {"message": secret}}),
        "k",
        "c",
    )
    .await;
    record(&db, "d-2", 500, Value::String("weird".to_owned()), "k", "c").await;
    record(&db, "d-3", 418, Value::Null, "k", "c").await;
    let mut aliases = AliasMap::new(SECRET);
    let out = run_usage_tool(
        &db,
        "usage_request_details",
        r#"{"status":429}"#,
        &mut aliases,
    )
    .await
    .unwrap();
    assert!(!out.to_string().contains(secret));
    assert_eq!(out["items"][0]["status"], 429);
    assert_eq!(out["items"][0]["category"], "rate_limit");
    assert_eq!(out["items"][0]["provider"], "openai");
    let all = run_usage_tool(&db, "usage_request_details", "{}", &mut aliases)
        .await
        .unwrap();
    let text = all.to_string();
    assert!(!text.contains(secret) && !text.contains("weird"));
    let cats: Vec<&str> = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["category"].as_str().unwrap())
        .collect();
    assert!(cats.contains(&"upstream") && cats.contains(&"unknown"));
}

#[tokio::test]
async fn usage_tool_caps_rows() {
    let db = open_db("caps").await;
    for i in 0..60 {
        record(&db, &format!("d-{i}"), 200, Value::Null, "k", "c").await;
    }
    let mut aliases = AliasMap::new(SECRET);
    let out = run_usage_tool(&db, "usage_request_details", "{}", &mut aliases)
        .await
        .unwrap();
    assert_eq!(out["items"].as_array().unwrap().len(), 50);
    assert_eq!(out["total"], 60);
    let page2 = run_usage_tool(&db, "usage_request_details", r#"{"page":2}"#, &mut aliases)
        .await
        .unwrap();
    assert_eq!(page2["items"].as_array().unwrap().len(), 10);
    let breakdown = run_usage_tool(
        &db,
        "usage_breakdown",
        r#"{"group":"models","limit":500}"#,
        &mut aliases,
    )
    .await;
    assert!(matches!(breakdown, Err(ToolError::BadArgs(_))));
}

#[tokio::test]
async fn usage_tool_rejects_bad_args() {
    let db = open_db("bad").await;
    let mut aliases = AliasMap::new(SECRET);
    let unknown = run_usage_tool(&db, "drop_tables", "{}", &mut aliases).await;
    assert!(matches!(unknown, Err(ToolError::UnknownTool)));
    let bad_period = run_usage_tool(&db, "usage_stats", r#"{"period":"1y"}"#, &mut aliases).await;
    assert!(matches!(bad_period, Err(ToolError::BadArgs(_))));
    let bad_group =
        run_usage_tool(&db, "usage_breakdown", r#"{"group":"ids"}"#, &mut aliases).await;
    assert!(matches!(bad_group, Err(ToolError::BadArgs(_))));
    let bad_json = run_usage_tool(&db, "usage_stats", "not json", &mut aliases).await;
    assert!(matches!(bad_json, Err(ToolError::BadArgs(_))));
    let bad_status = run_usage_tool(
        &db,
        "usage_request_details",
        r#"{"status":"abc"}"#,
        &mut aliases,
    )
    .await;
    assert!(matches!(bad_status, Err(ToolError::BadArgs(_))));
}

#[tokio::test]
async fn usage_tool_accepts_numeric_string_args() {
    let db = open_db("numstr").await;
    let mut aliases = AliasMap::new(SECRET);
    let details = run_usage_tool(
        &db,
        "usage_request_details",
        r#"{"status":"502","page":"1"}"#,
        &mut aliases,
    )
    .await;
    assert!(details.is_ok(), "numeric strings should parse: {details:?}");
}

#[tokio::test]
async fn usage_tool_treats_empty_strings_as_no_filter() {
    let db = open_db("emptystr").await;
    record(&db, "e-1", 502, Value::Null, "k", "c").await;
    let mut aliases = AliasMap::new(SECRET);
    let details = run_usage_tool(
        &db,
        "usage_request_details",
        r#"{"period":"all","provider":"","model":" ","status":""}"#,
        &mut aliases,
    )
    .await
    .unwrap();
    assert_eq!(details["total"], 1, "empty strings should mean no filter");
}

#[tokio::test]
async fn usage_tool_empty_db_and_definitions() {
    let db = open_db("empty").await;
    let mut aliases = AliasMap::new(SECRET);
    let stats = run_usage_tool(&db, "usage_stats", "{}", &mut aliases)
        .await
        .unwrap();
    assert_eq!(stats["totalRequests"], 0);
    let details = run_usage_tool(&db, "usage_request_details", "{}", &mut aliases)
        .await
        .unwrap();
    assert_eq!(details["items"].as_array().unwrap().len(), 0);
    assert_eq!(usage_tool_definitions().len(), 4);
}

#[test]
fn alias_stable_across_maps() {
    let mut first = AliasMap::new(SECRET);
    let mut second = AliasMap::new(SECRET);
    // Order of first use must not matter.
    second.alias(AliasKind::Key, "other");
    let a = first.alias(AliasKind::Key, "id-1");
    assert_eq!(a, second.alias(AliasKind::Key, "id-1"));
    let hex = a.strip_prefix("key_").unwrap();
    assert!(
        hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "{a}"
    );
    assert!(first.alias(AliasKind::Conn, "id-1").starts_with("conn_"));
}

#[test]
fn alias_differs_by_secret() {
    let a = AliasMap::new(b"secret-one").alias(AliasKind::Key, "id-1");
    let b = AliasMap::new(b"secret-two").alias(AliasKind::Key, "id-1");
    assert_ne!(a, b);
}

#[test]
fn alias_collision_extends_length() {
    let mut seen = std::collections::HashMap::new();
    let (one, two, short) = (0u32..200_000)
        .find_map(|i| {
            let id = format!("id-{i}");
            let alias = AliasMap::new(SECRET).alias(AliasKind::Key, &id);
            seen.insert(alias.clone(), id.clone())
                .map(|earlier| (earlier, id, alias))
        })
        .expect("a 6-hex collision");
    let mut aliases = AliasMap::new(SECRET);
    assert_eq!(aliases.alias(AliasKind::Key, &one), short);
    let longer = aliases.alias(AliasKind::Key, &two);
    assert!(
        longer.len() > short.len() && longer.starts_with(&short),
        "{longer}"
    );
    assert_eq!(aliases.alias(AliasKind::Key, &two), longer);
}

#[tokio::test]
async fn alias_missing_secret_fails_closed() {
    let db = open_db("nosecret").await;
    record(
        &db,
        "d-1",
        200,
        Value::Null,
        "real-key-id-1",
        "real-conn-id-1",
    )
    .await;
    let mut aliases = AliasMap::new(&[]);
    for (name, args) in [
        ("usage_breakdown", r#"{"group":"apiKeys"}"#),
        ("usage_request_details", "{}"),
    ] {
        let out = run_usage_tool(&db, name, args, &mut aliases).await;
        assert!(matches!(out, Err(ToolError::NoAliasSecret)), "{out:?}");
    }
    assert!(
        !aliases
            .alias(AliasKind::Key, "real-key-id-1")
            .contains("real-key-id-1")
    );
}
