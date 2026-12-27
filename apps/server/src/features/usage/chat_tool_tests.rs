use std::fs;

use serde_json::{Value, json};

use super::chat_tool::{AliasMap, ToolError, run_usage_tool, usage_tool_definitions};
use crate::{
    db::{Database, UsageRecordInput},
    shared::http::format_epoch_utc,
};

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
    record(&db, "d-1", 200, Value::Null, "real-key-id-1", "real-conn-id-1").await;
    record(&db, "d-2", 200, Value::Null, "real-key-id-1", "real-conn-id-1").await;
    let mut aliases = AliasMap::default();
    let a = run_usage_tool(&db, "usage_breakdown", r#"{"period":"all","group":"apiKeys"}"#, &mut aliases)
        .await
        .unwrap();
    let b = run_usage_tool(&db, "usage_breakdown", r#"{"group":"accounts"}"#, &mut aliases)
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
    assert_eq!(a["items"][0]["id"], "key_A");
    assert_eq!(b["items"][0]["id"], "conn_A");
    assert_eq!(c["items"][0]["connection"], "conn_A");
    assert_eq!(c["items"][1]["connection"], "conn_A");
    let entries = aliases.entries();
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().any(|(alias, name)| alias == "key_A" && name == "deleted key"));
}

#[tokio::test]
async fn usage_tool_drops_error_preview() {
    let db = open_db("preview").await;
    let secret = "SECRET-UPSTREAM-BODY";
    record(&db, "d-1", 429, json!({"error": {"message": secret}}), "k", "c").await;
    record(&db, "d-2", 500, Value::String("weird".to_owned()), "k", "c").await;
    record(&db, "d-3", 418, Value::Null, "k", "c").await;
    let mut aliases = AliasMap::default();
    let out = run_usage_tool(&db, "usage_request_details", r#"{"status":429}"#, &mut aliases)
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
    let mut aliases = AliasMap::default();
    let out = run_usage_tool(&db, "usage_request_details", "{}", &mut aliases)
        .await
        .unwrap();
    assert_eq!(out["items"].as_array().unwrap().len(), 50);
    assert_eq!(out["total"], 60);
    let page2 = run_usage_tool(&db, "usage_request_details", r#"{"page":2}"#, &mut aliases)
        .await
        .unwrap();
    assert_eq!(page2["items"].as_array().unwrap().len(), 10);
    let breakdown = run_usage_tool(&db, "usage_breakdown", r#"{"group":"models","limit":500}"#, &mut aliases).await;
    assert!(matches!(breakdown, Err(ToolError::BadArgs(_))));
}

#[tokio::test]
async fn usage_tool_rejects_bad_args() {
    let db = open_db("bad").await;
    let mut aliases = AliasMap::default();
    let unknown = run_usage_tool(&db, "drop_tables", "{}", &mut aliases).await;
    assert!(matches!(unknown, Err(ToolError::UnknownTool)));
    let bad_period = run_usage_tool(&db, "usage_stats", r#"{"period":"1y"}"#, &mut aliases).await;
    assert!(matches!(bad_period, Err(ToolError::BadArgs(_))));
    let bad_group = run_usage_tool(&db, "usage_breakdown", r#"{"group":"ids"}"#, &mut aliases).await;
    assert!(matches!(bad_group, Err(ToolError::BadArgs(_))));
    let bad_json = run_usage_tool(&db, "usage_stats", "not json", &mut aliases).await;
    assert!(matches!(bad_json, Err(ToolError::BadArgs(_))));
}

#[tokio::test]
async fn usage_tool_empty_db_and_definitions() {
    let db = open_db("empty").await;
    let mut aliases = AliasMap::default();
    let stats = run_usage_tool(&db, "usage_stats", "{}", &mut aliases).await.unwrap();
    assert_eq!(stats["totalRequests"], 0);
    let details = run_usage_tool(&db, "usage_request_details", "{}", &mut aliases)
        .await
        .unwrap();
    assert_eq!(details["items"].as_array().unwrap().len(), 0);
    assert_eq!(usage_tool_definitions().len(), 3);
}
