use std::fs;

use serde_json::{Value, json};

use super::chat_tool::{PrivacyToolError, privacy_tool_definitions, run_privacy_tool};
use crate::db::Database;

async fn open_db(name: &str) -> Database {
    let root = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-privacy-chat-tool-{name}-{}",
            std::process::id()
        ));
    let _ = fs::remove_dir_all(&root);
    let db = Database::open(&root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    db
}

async fn patch(db: &Database, value: Value) -> Value {
    db.patch_settings(value.as_object().unwrap()).await.unwrap()
}

async fn guide(db: &Database, args: &str) -> Value {
    run_privacy_tool(db, "privacy_guide", args).await.unwrap()
}

#[tokio::test]
async fn chat_privacy_access_defaults_off_and_validates() {
    let db = open_db("setting").await;
    let projected = db.get_settings_projected().await.unwrap();
    assert_eq!(projected["chatPrivacyAccess"], json!(false));
    for bad in [json!("yes"), json!(1), Value::Null] {
        let bad = json!({"chatPrivacyAccess": bad});
        assert!(db.patch_settings(bad.as_object().unwrap()).await.is_err());
    }
    let kept = patch(&db, json!({"pricingSyncEnabled": false})).await;
    assert_eq!(kept["chatPrivacyAccess"], json!(false));
    let on = patch(&db, json!({"chatPrivacyAccess": true})).await;
    assert_eq!(on["chatPrivacyAccess"], json!(true));
}

#[test]
fn definitions_list_the_privacy_tools() {
    let names: Vec<_> = privacy_tool_definitions()
        .iter()
        .map(|tool| tool.name)
        .collect();
    assert_eq!(
        names,
        ["privacy_guide", "privacy_settings", "privacy_update"]
    );
}

#[tokio::test]
async fn unknown_tool_names_are_rejected() {
    let db = open_db("unknown").await;
    for name in ["privacy_update", "usage_stats", ""] {
        let out = run_privacy_tool(&db, name, "{}").await;
        assert_eq!(out, Err(PrivacyToolError::UnknownTool), "{name}");
    }
}

#[tokio::test]
async fn guide_has_a_text_for_every_topic() {
    let db = open_db("guide").await;
    let list = guide(&db, "").await;
    let topics = [
        "modes",
        "categories",
        "actions",
        "onGuardFailure",
        "try-it",
        "findings",
        "how-to-set",
    ];
    assert_eq!(list["topics"], json!(topics));
    for topic in topics {
        let out = guide(&db, &json!({"topic": topic}).to_string()).await;
        assert_eq!(out["topic"], topic);
        let text = out["text"].as_str().unwrap();
        assert!(text.contains("Privacy"), "{topic}: {text}");
        assert!(!text.contains("\n## "), "{topic} holds another section");
    }
}

#[tokio::test]
async fn guide_lists_topics_for_an_unknown_or_missing_topic() {
    let db = open_db("topics").await;
    let list = guide(&db, "{}").await;
    for args in [r#"{"topic":"nope"}"#, r#"{"topic":""}"#, "null"] {
        assert_eq!(guide(&db, args).await, list, "{args}");
    }
}

#[tokio::test]
async fn guide_rejects_malformed_arguments() {
    let db = open_db("args").await;
    for args in ["[1]", "not json", r#"{"topic":3}"#] {
        let out = run_privacy_tool(&db, "privacy_guide", args).await;
        assert!(
            matches!(out, Err(PrivacyToolError::BadArgs(_))),
            "{args}: {out:?}"
        );
    }
}

#[tokio::test]
async fn settings_show_the_default_policy() {
    let db = open_db("default").await;
    let out = run_privacy_tool(&db, "privacy_settings", "{}")
        .await
        .unwrap();
    assert_eq!(out["mode"], "log_only");
    assert_eq!(out["categories"]["email"], "log_only");
    assert_eq!(out["categories"].as_object().unwrap().len(), 9);
    assert_eq!(out["onGuardFailure"], "fail_closed");
    assert_eq!(out["nerEnabled"], false);
    assert_eq!(out["customRulesCount"], 0);
}

#[tokio::test]
async fn settings_give_counts_and_never_entry_text() {
    let db = open_db("secrets").await;
    patch(
        &db,
        json!({"privacyFirewall": {
            "mode": "redact",
            "categories": {"email": "block"},
            "onGuardFailure": "fail_open",
            "ner": {"enabled": true},
            "allowlist": {"literals": ["SEEDEDLITERAL-1", "SEEDEDLITERAL-2"], "regex": ["SEEDEDALLOW[0-9]+"]},
            "customRules": [{"id": "seeded-rule-id", "keywords": ["SEEDEDKEYWORD"], "regex": "SEEDEDPATTERN_[0-9]{4}", "category": "secret"}],
            "disabledRules": ["seeded-disabled-rule"],
            "ruleActions": {"seeded-action-rule": "block"}
        }}),
    )
    .await;
    let out = run_privacy_tool(&db, "privacy_settings", "").await.unwrap();
    assert_eq!(out["mode"], "redact");
    assert_eq!(out["categories"]["email"], "block");
    assert_eq!(out["categories"]["phone"], "redact");
    assert_eq!(out["onGuardFailure"], "fail_open");
    assert_eq!(out["nerEnabled"], true);
    assert_eq!(out["customRulesCount"], 1);
    assert_eq!(out["allowlistCounts"], json!({"literals": 2, "regex": 1}));
    assert_eq!(out["disabledRulesCount"], 1);
    assert_eq!(out["ruleActionsCount"], 1);
    let text = out.to_string().to_lowercase();
    assert!(!text.contains("seeded"), "{text}");
}

#[tokio::test]
async fn settings_show_every_category_off_when_the_mode_is_off() {
    let db = open_db("off").await;
    patch(&db, json!({"privacyFirewall": {"mode": "off"}})).await;
    let out = run_privacy_tool(&db, "privacy_settings", "{}")
        .await
        .unwrap();
    assert_eq!(out["mode"], "off");
    assert_eq!(out["categories"]["secret"], "off");
}

#[tokio::test]
async fn settings_report_an_unreadable_policy() {
    let db = open_db("broken").await;
    patch(&db, json!({"privacyFirewall": {"mode": "off"}})).await;
    sqlx::query(
        "UPDATE settings SET data = json_set(data, '$.privacyFirewall', 'garbage') WHERE id = 1",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let out = run_privacy_tool(&db, "privacy_settings", "{}").await;
    assert_eq!(out, Err(PrivacyToolError::BadPolicy));
}
