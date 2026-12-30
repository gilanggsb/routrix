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

fn change(field: &str, before: &'static str, after: &'static str, weakens: bool) -> Change {
    Change {
        field: field.to_owned(),
        before,
        after,
        weakens,
    }
}

#[tokio::test]
async fn fields_outside_the_whitelist_are_rejected() {
    let (db, _) = open_db("whitelist").await;
    for args in [
        r#"{"customRules":[]}"#,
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
