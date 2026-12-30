use std::{fs, path::PathBuf};

use serde_json::{Value, json};
use sqlx::{ConnectOptions, sqlite::SqliteConnectOptions};

use super::chat_update::{Change, Proposal, UpdateError, apply, propose};
use crate::db::Database;

async fn open_db(name: &str) -> (Database, PathBuf) {
    let root = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-privacy-chat-update-{name}-{}",
            std::process::id()
        ));
    let _ = fs::remove_dir_all(&root);
    let db = Database::open(&root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    (db, root)
}

async fn store(db: &Database, firewall: Value) {
    let patch = json!({ "privacyFirewall": firewall });
    db.patch_settings(patch.as_object().unwrap()).await.unwrap();
}

async fn stored(db: &Database) -> Value {
    db.get_settings_projected().await.unwrap()["privacyFirewall"].clone()
}

async fn proposed(db: &Database, args: Value) -> Proposal {
    match propose(db, &args.to_string()).await {
        Ok(proposal) => proposal,
        Err(error) => panic!("{args}: {error}"),
    }
}

async fn refusal(db: &Database, args: &str) -> UpdateError {
    match propose(db, args).await {
        Ok(_) => panic!("accepted: {args}"),
        Err(error) => error,
    }
}

fn change(field: &str, before: &str, after: &str, weakens: bool) -> Change {
    Change {
        field: field.to_owned(),
        before: before.to_owned(),
        after: after.to_owned(),
        weakens,
        rule: None,
    }
}

#[tokio::test]
async fn fields_outside_the_whitelist_are_rejected() {
    let (db, _) = open_db("whitelist").await;
    for args in [
        r#"{"mode":"block","ner":{"enabled":false}}"#,
        r#"{"allowlist":{"literals":["x"]}}"#,
        r#"{"disabledRules":["a"]}"#,
        r#"{"chatPrivacyAccess":false}"#,
        r#"{"categories":{"email":{"action":"block","enabled":false}}}"#,
    ] {
        let error = refusal(&db, args).await.to_string();
        assert!(
            error.contains("change this on the Privacy page"),
            "{args}: {error}"
        );
    }
}

#[tokio::test]
async fn raw_customrules_key_refused() {
    let (db, _) = open_db("raw-rules").await;
    let error = refusal(&db, r#"{"customRules":[]}"#).await.to_string();
    assert!(error.contains("change this on the Privacy page"), "{error}");
}

#[tokio::test]
async fn mode_off_is_rejected() {
    let (db, _) = open_db("off").await;
    let error = refusal(&db, r#"{"mode":"off"}"#).await.to_string();
    assert!(error.contains("turning the firewall off"), "{error}");
}

#[tokio::test]
async fn invalid_values_are_rejected() {
    let (db, _) = open_db("invalid").await;
    for args in [
        "not json",
        "[]",
        "{}",
        r#"{"mode":"OFF"}"#,
        r#"{"mode":null}"#,
        r#"{"onGuardFailure":"maybe"}"#,
        r#"{"onGuardFailure":null}"#,
        r#"{"categories":[]}"#,
        r#"{"categories":{"email":"block"}}"#,
        r#"{"categories":{"email":{}}}"#,
        r#"{"categories":{"email":{"action":"off"}}}"#,
        r#"{"categories":{"nope":{"action":"block"}}}"#,
        // Already the current value, so there is nothing to approve.
        r#"{"mode":"log_only"}"#,
    ] {
        assert!(
            matches!(refusal(&db, args).await, UpdateError::Rejected(_)),
            "{args}"
        );
    }
}

#[tokio::test]
async fn a_broken_stored_policy_is_not_changed() {
    let (db, _) = open_db("broken").await;
    store(&db, json!({"mode": "block"})).await;
    sqlx::query(
        "UPDATE settings SET data = json_set(data, '$.privacyFirewall.customRules', 'garbage') WHERE id = 1",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let error = refusal(&db, r#"{"mode":"redact"}"#).await.to_string();
    assert!(error.contains("invalid"), "{error}");
}

#[tokio::test]
async fn the_diff_follows_stored_actions_and_the_mode() {
    let (db, _) = open_db("diff").await;
    // Only email has its own action; the other categories follow the mode.
    store(
        &db,
        json!({"mode": "redact", "categories": {"email": "block"}}),
    )
    .await;
    let proposal = proposed(
        &db,
        json!({"mode": "block", "onGuardFailure": "fail_open",
            "categories": {"email": {"action": "log_only"}, "phone": {"action": "redact"}}}),
    )
    .await;
    let block = |id: &str| change(&format!("categories.{id}.action"), "redact", "block", false);
    assert_eq!(
        proposal.changes,
        [
            block("address"),
            block("card"),
            block("credential"),
            change("categories.email.action", "block", "log_only", true),
            block("ip"),
            block("nik"),
            block("person"),
            block("secret"),
            change("mode", "redact", "block", false),
            change("onGuardFailure", "fail_closed", "fail_open", true),
        ]
    );
}

#[tokio::test]
async fn weakens_follows_the_strength_order() {
    let (db, _) = open_db("weakens").await;
    let order = ["log_only", "redact", "block"];
    for before in order {
        for after in order.into_iter().filter(|after| *after != before) {
            store(&db, json!({"mode": before, "categories": {"card": before}})).await;
            let args = json!({"categories": {"card": {"action": after}}});
            let weaker = order.iter().position(|level| *level == after)
                < order.iter().position(|level| *level == before);
            let changes = proposed(&db, args).await.changes;
            assert_eq!(
                changes,
                [change("categories.card.action", before, after, weaker)]
            );
        }
    }
    store(&db, json!({"mode": "block", "onGuardFailure": "fail_open"})).await;
    let changes = proposed(&db, json!({"onGuardFailure": "fail_closed"}))
        .await
        .changes;
    assert!(!changes[0].weakens);
}

#[tokio::test]
async fn a_stored_action_is_shown_while_the_mode_is_off() {
    let (db, _) = open_db("hidden").await;
    store(
        &db,
        json!({"mode": "off", "categories": {"credential": "block"}}),
    )
    .await;
    let args = json!({"categories": {"credential": {"action": "log_only"}}});
    assert_eq!(
        proposed(&db, args).await.changes,
        [change(
            "categories.credential.action",
            "block",
            "log_only",
            true
        )]
    );
}

#[tokio::test]
async fn propose_never_writes_and_apply_keeps_the_other_fields() {
    let (db, _) = open_db("apply").await;
    store(
        &db,
        json!({"mode": "log_only", "allowlist": {"literals": ["keep-me"]}}),
    )
    .await;
    let before = stored(&db).await;
    let proposal = proposed(&db, json!({"mode": "redact"})).await;
    assert_eq!(stored(&db).await, before);
    let (value, _) = apply(Some(&before), &proposal.base_hash, &proposal.patch).unwrap();
    assert_eq!(value["mode"], "redact");
    assert_eq!(value["allowlist"], before["allowlist"]);
}

#[tokio::test]
async fn apply_refuses_settings_that_changed() {
    let (db, _) = open_db("cas").await;
    let proposal = proposed(&db, json!({"mode": "redact"})).await;
    store(&db, json!({"mode": "block"})).await;
    let (hash, patch) = (proposal.base_hash, proposal.patch);
    let outcome = db
        .replace_privacy_firewall(|current| apply(current, &hash, &patch))
        .await
        .unwrap();
    assert_eq!(outcome, Err(UpdateError::Conflict));
    assert_eq!(stored(&db).await, json!({"mode": "block"}));
}

#[tokio::test]
async fn apply_saves_when_no_policy_was_stored() {
    let (db, _) = open_db("first").await;
    let proposal = proposed(&db, json!({"mode": "block"})).await;
    let (hash, patch) = (proposal.base_hash, proposal.patch);
    db.replace_privacy_firewall(|current| apply(current, &hash, &patch))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored(&db).await["mode"], "block");
}

#[tokio::test]
async fn an_invalid_replacement_is_not_saved() {
    let (db, _) = open_db("validate").await;
    store(&db, json!({"mode": "block"})).await;
    let outcome = db
        .replace_privacy_firewall(|_| Ok::<_, ()>((json!({"mode": "nope"}), ())))
        .await;
    assert!(outcome.is_err());
    assert_eq!(stored(&db).await, json!({"mode": "block"}));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_other_save_can_start_during_the_compare_and_write() {
    let (db, _) = open_db("lock").await;
    let mut other = SqliteConnectOptions::new()
        .filename(&db.db_path)
        .busy_timeout(std::time::Duration::ZERO)
        .connect()
        .await
        .unwrap();
    let blocked = db
        .replace_privacy_firewall(|_| {
            let write = tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current()
                    .block_on(sqlx::query("BEGIN IMMEDIATE").execute(&mut other))
            });
            Err::<(Value, ()), bool>(write.is_err())
        })
        .await
        .unwrap();
    assert_eq!(blocked, Err(true));
}

fn npwp_rule() -> Value {
    json!({"id": "npwp", "keywords": ["npwp"],
        "regex": r"\b\d{2}\.\d{3}\.\d{3}\.\d-\d{3}\.\d{3}\b", "category": "nik",
        "samples": {"match": ["NPWP 09.254.294.3-407.000"], "noMatch": ["NPWP belum ada"]}})
}

fn acme_rule(id: &str) -> Value {
    json!({"id": id, "keywords": ["acme"], "regex": r"ACME-\d{4}", "category": "secret",
        "enabled": true})
}

async fn store_rules(db: &Database, rules: Vec<Value>) {
    store(db, json!({"mode": "redact", "customRules": rules})).await;
}

async fn assert_refused(db: &Database, args: Value, expected: &str) {
    let error = refusal(db, &args.to_string()).await.to_string();
    assert!(error.contains(expected), "{args}: {error}");
}

fn changes_json(proposal: &Proposal) -> Value {
    serde_json::to_value(&proposal.changes).unwrap()
}

/// The diff of a toggle or a removal of the stored `acme` rule.
fn acme_change(before: &str, after: &str, weakens: bool) -> Value {
    json!([{"field": "customRules.acme", "before": before, "after": after, "weakens": weakens,
        "rule": {"keywords": ["acme"], "regex": r"ACME-\d{4}", "category": "secret",
            "samples": []}}])
}

#[tokio::test]
async fn add_rule_valid_issues_proposal() {
    let (db, _) = open_db("rule-add").await;
    store(&db, json!({"mode": "redact"})).await;
    let proposal = proposed(&db, json!({"addRule": npwp_rule()})).await;
    let rule = npwp_rule();
    assert_eq!(
        changes_json(&proposal),
        json!([{"field": "customRules.npwp", "before": "absent", "after": "enabled",
            "weakens": false,
            "rule": {"keywords": ["npwp"], "regex": rule["regex"], "category": "nik",
                "samples": [
                    {"text": "NPWP 09.254.294.3-407.000", "expected": true, "matched": true},
                    {"text": "NPWP belum ada", "expected": false, "matched": false}]}}])
    );
    let before = stored(&db).await;
    assert_eq!(before, json!({"mode": "redact"}));
    let (value, _) = apply(Some(&before), &proposal.base_hash, &proposal.patch).unwrap();
    // The samples are not stored.
    assert_eq!(
        value["customRules"],
        json!([{"id": "npwp", "keywords": ["npwp"], "regex": rule["regex"],
            "category": "nik", "enabled": true}])
    );
}

#[tokio::test]
async fn add_rule_bad_regex_refused() {
    let (db, _) = open_db("rule-regex").await;
    let mut rule = npwp_rule();
    rule["regex"] = json!("(unclosed");
    assert_refused(&db, json!({"addRule": rule}), "does not compile").await;
}

#[tokio::test]
async fn add_rule_missing_keyword_refused() {
    let (db, _) = open_db("rule-keyword").await;
    let mut rule = npwp_rule();
    rule["keywords"] = json!([]);
    assert_refused(&db, json!({"addRule": rule}), "1 to 20").await;
    rule.as_object_mut().unwrap().remove("keywords");
    assert_refused(&db, json!({"addRule": rule}), "keywords must be a list").await;
}

#[tokio::test]
async fn add_rule_sample_miss_refused() {
    let (db, _) = open_db("rule-sample").await;
    // A wanted match that is missed, then an unwanted one that is hit.
    let missed = json!({"match": ["NPWP 12345"], "noMatch": ["nothing"]});
    let hit = json!({"match": ["NPWP 09.254.294.3-407.000"],
        "noMatch": ["NPWP 01.000.000.0-000.000"]});
    for (samples, result) in [
        (
            missed,
            r#"{"expected":true,"matched":false,"text":"NPWP 12345"}"#,
        ),
        (
            hit,
            r#"{"expected":false,"matched":true,"text":"NPWP 01.000.000.0-000.000"}"#,
        ),
    ] {
        let mut rule = npwp_rule();
        rule["samples"] = samples;
        let error = refusal(&db, &json!({"addRule": rule}).to_string()).await;
        let error = error.to_string();
        let start = error.find('[').unwrap_or_else(|| panic!("{error}"));
        let results: Vec<Value> = serde_json::from_str(&error[start..]).unwrap();
        assert_eq!(results.len(), 2, "{error}");
        assert!(
            results.contains(&serde_json::from_str(result).unwrap()),
            "{error}"
        );
    }
    for samples in [
        Value::Null,
        json!({"match": [], "noMatch": ["a"]}),
        json!({"match": ["a"], "noMatch": []}),
        json!({"match": ["a"]}),
        json!({"match": ["a", "a", "a", "a", "a", "a"], "noMatch": ["a"]}),
        json!({"match": ["a".repeat(501)], "noMatch": ["a"]}),
    ] {
        let mut rule = npwp_rule();
        rule["samples"] = samples;
        assert_refused(&db, json!({"addRule": rule}), "samples need").await;
    }
}

#[tokio::test]
async fn add_rule_empty_match_regex_refused() {
    let (db, _) = open_db("rule-empty").await;
    let mut rule = npwp_rule();
    rule["regex"] = json!(r"\d*");
    assert_refused(&db, json!({"addRule": rule}), "empty text").await;
}

#[tokio::test]
async fn add_rule_duplicate_id_refused() {
    let (db, _) = open_db("rule-duplicate").await;
    let mut rule = npwp_rule();
    rule["id"] = json!("acme");
    store_rules(&db, vec![acme_rule("acme")]).await;
    assert_refused(&db, json!({"addRule": rule}), "duplicate id").await;
    // Nor can one proposal name a rule twice.
    let args = json!({"addRule": rule, "removeRule": {"id": "acme"}});
    assert_refused(&db, args, "one change per rule").await;
}

#[tokio::test]
async fn rule_op_on_builtin_refused() {
    let (db, _) = open_db("rule-builtin").await;
    store_rules(&db, vec![acme_rule("acme")]).await;
    for args in [
        json!({"removeRule": {"id": "pii-email"}}),
        json!({"setRuleEnabled": {"id": "pii-email", "enabled": false}}),
        json!({"removeRule": {"id": "nope"}}),
    ] {
        assert_refused(&db, args, "no custom rule with this id").await;
    }
}

#[tokio::test]
async fn remove_rule_weakens() {
    let (db, _) = open_db("rule-remove").await;
    store_rules(&db, vec![acme_rule("acme")]).await;
    let proposal = proposed(&db, json!({"removeRule": {"id": "acme"}})).await;
    assert_eq!(
        changes_json(&proposal),
        acme_change("enabled", "removed", true)
    );
    let before = stored(&db).await;
    let (value, _) = apply(Some(&before), &proposal.base_hash, &proposal.patch).unwrap();
    assert_eq!(value["customRules"], json!([]));
}

#[tokio::test]
async fn disable_rule_weakens() {
    let (db, _) = open_db("rule-disable").await;
    store_rules(&db, vec![acme_rule("acme")]).await;
    let off = json!({"setRuleEnabled": {"id": "acme", "enabled": false}});
    let proposal = proposed(&db, off.clone()).await;
    assert_eq!(
        changes_json(&proposal),
        acme_change("enabled", "disabled", true)
    );
    let before = stored(&db).await;
    let (value, _) = apply(Some(&before), &proposal.base_hash, &proposal.patch).unwrap();
    assert_eq!(value["customRules"][0]["enabled"], false);
    store(&db, value).await;
    assert_refused(&db, off, "already in place").await;
    let on = json!({"setRuleEnabled": {"id": "acme", "enabled": true}});
    assert_eq!(
        changes_json(&proposed(&db, on).await),
        acme_change("disabled", "enabled", false)
    );
}

#[tokio::test]
async fn more_than_three_rule_ops_refused() {
    let (db, _) = open_db("rule-ops").await;
    let ids = ["a1", "a2", "a3", "a4"];
    store_rules(&db, ids.map(acme_rule).to_vec()).await;
    let removals = ids.map(|id| json!({"id": id}));
    let three = json!({"removeRule": removals[..3]});
    assert_eq!(proposed(&db, three).await.changes.len(), 3);
    let four = json!({"removeRule": removals[..3],
        "setRuleEnabled": {"id": "a4", "enabled": false}});
    assert_refused(&db, four, "at most 3 rule changes").await;
}

#[tokio::test]
async fn add_rule_over_cap_refused() {
    let (db, _) = open_db("rule-cap").await;
    let full: Vec<Value> = (0..50).map(|i| acme_rule(&format!("r{i}"))).collect();
    store_rules(&db, full).await;
    assert_refused(&db, json!({"addRule": npwp_rule()}), "at most 50 rules").await;
    // A removal in the same proposal makes room.
    let swap = json!({"addRule": npwp_rule(), "removeRule": {"id": "r0"}});
    assert_eq!(proposed(&db, swap).await.changes.len(), 2);
}

#[tokio::test]
async fn rule_op_cas_conflict_no_write() {
    let (db, _) = open_db("rule-cas").await;
    let proposal = proposed(&db, json!({"addRule": npwp_rule()})).await;
    store(&db, json!({"mode": "block"})).await;
    let (hash, patch) = (proposal.base_hash, proposal.patch);
    let outcome = db
        .replace_privacy_firewall(|current| apply(current, &hash, &patch))
        .await
        .unwrap();
    assert_eq!(outcome, Err(UpdateError::Conflict));
    assert_eq!(stored(&db).await, json!({"mode": "block"}));
}
