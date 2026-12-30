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
async fn settings_give_counts_and_never_allowlist_or_override_text() {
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
    let mut out = run_privacy_tool(&db, "privacy_settings", "").await.unwrap();
    assert_eq!(out["mode"], "redact");
    assert_eq!(out["categories"]["email"], "block");
    assert_eq!(out["categories"]["phone"], "redact");
    assert_eq!(out["onGuardFailure"], "fail_open");
    assert_eq!(out["nerEnabled"], true);
    assert_eq!(out["customRulesCount"], 1);
    assert_eq!(out["allowlistCounts"], json!({"literals": 2, "regex": 1}));
    assert_eq!(out["disabledRulesCount"], 1);
    assert_eq!(out["ruleActionsCount"], 1);
    // User rules are listed on purpose; nothing else may carry entry text.
    out.as_object_mut().unwrap().remove("customRules");
    let text = out.to_string().to_lowercase();
    assert!(!text.contains("seeded"), "{text}");
}

#[tokio::test]
async fn settings_lists_user_rules_only() {
    let db = open_db("rules").await;
    let empty = run_privacy_tool(&db, "privacy_settings", "{}")
        .await
        .unwrap();
    assert_eq!(empty["customRules"], json!([]));

    patch(
        &db,
        json!({"privacyFirewall": {
            "mode": "log_only",
            "customRules": [
                {"id": "npwp", "keywords": ["npwp"], "regex": "[0-9]{15}", "category": "nik"},
                {"id": "ticket", "keywords": ["ticket"], "regex": "TCK-[0-9]{4}", "category": "secret", "enabled": false}
            ],
            "disabledRules": ["seeded-disabled-rule"],
            "ruleActions": {"seeded-action-rule": "block"}
        }}),
    )
    .await;
    let out = run_privacy_tool(&db, "privacy_settings", "{}")
        .await
        .unwrap();
    assert_eq!(
        out["customRules"],
        json!([
            {"id": "npwp", "keywords": ["npwp"], "regex": "[0-9]{15}", "category": "nik", "enabled": true},
            {"id": "ticket", "keywords": ["ticket"], "regex": "TCK-[0-9]{4}", "category": "secret", "enabled": false}
        ])
    );
}

#[test]
fn update_schema_lists_rule_ops() {
    let tools = privacy_tool_definitions();
    let update = tools.iter().find(|t| t.name == "privacy_update").unwrap();
    let properties = &update.parameters["properties"];
    for (op, required) in [
        (
            "addRule",
            json!(["id", "keywords", "regex", "category", "samples"]),
        ),
        ("setRuleEnabled", json!(["id", "enabled"])),
        ("removeRule", json!(["id"])),
    ] {
        assert_eq!(properties[op]["type"], "array", "{op}");
        assert_eq!(properties[op]["maxItems"], 3, "{op}");
        assert_eq!(properties[op]["items"]["required"], required, "{op}");
        assert_eq!(properties[op]["items"]["additionalProperties"], false);
    }
    let rule = &properties["addRule"]["items"]["properties"];
    assert_eq!(rule["category"]["enum"].as_array().unwrap().len(), 9);
    assert_eq!(rule["enabled"]["type"], "boolean");
    let samples = &rule["samples"];
    assert_eq!(samples["required"], json!(["match", "noMatch"]));
    for list in ["match", "noMatch"] {
        assert_eq!(samples["properties"][list]["minItems"], 1, "{list}");
        assert_eq!(samples["properties"][list]["maxItems"], 5, "{list}");
    }
}

#[tokio::test]
async fn guide_mentions_rule_samples_and_refusal_rule() {
    let db = open_db("rule-guide").await;
    let out = guide(&db, r#"{"topic":"how-to-set"}"#).await;
    let text = out["text"].as_str().unwrap();
    for part in [
        "keyword is required",
        "only runs when a keyword appears",
        "9 categories",
        "action follows its category",
        "`match` and `noMatch` samples",
        "keyword `npwp`, category `nik`",
        "Never say you will add or change",
        "Do not repeat sample",
    ] {
        assert!(text.contains(part), "missing {part}: {text}");
    }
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
