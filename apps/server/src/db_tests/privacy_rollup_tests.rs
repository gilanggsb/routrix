use serde_json::{Value, json};
use sqlx::Row;

use crate::db::{Database, UsageRecordInput};

use super::unique_dir;

async fn open(name: &str) -> Database {
    let db = Database::open(&unique_dir(name)).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    db
}

async fn record(db: &Database, id: &str, ts: &str, key: Option<&str>, privacy: Option<Value>) {
    let detail = privacy.map_or_else(|| json!({}), |p| json!({ "privacy": p }));
    db.record_usage_and_detail(&UsageRecordInput {
        timestamp: ts.into(),
        date_key: ts[..10].into(),
        provider: None,
        model: None,
        connection_id: None,
        api_key_id: key.map(str::to_owned),
        endpoint: None,
        prompt_tokens: 1,
        completion_tokens: 1,
        cached_tokens: 0,
        cost: 0.0,
        meta: None,
        detail_id: id.into(),
        status: 200,
        detail_data: detail,
    })
    .await
    .unwrap();
}

fn email_privacy(count: u32) -> Value {
    json!({
        "findings": { "email:email": count, "secret:heuristic-key-shape": 1 },
        "actions": { "email:email": "redact", "secret:heuristic-key-shape": "log_only" },
        "heuristicPrefixes": ["tok_"],
    })
}

async fn finding_rows(db: &Database) -> Vec<(String, String, String, i64)> {
    sqlx::query("SELECT day, apiKeyId, ruleId || '/' || category || '/' || action AS r, count FROM privacyFindingsDaily ORDER BY day, apiKeyId, r")
        .fetch_all(&db.pool)
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.get(0), row.get(1), row.get(2), row.get(3)))
        .collect()
}

#[tokio::test]
async fn privacy_rollup_counts_accumulate_across_requests() {
    let db = open("rollup-accumulate").await;
    record(
        &db,
        "a",
        "2026-12-10T01:00:00Z",
        Some("k1"),
        Some(email_privacy(2)),
    )
    .await;
    record(
        &db,
        "b",
        "2026-12-10T23:59:59Z",
        Some("k1"),
        Some(email_privacy(3)),
    )
    .await;
    let rows = finding_rows(&db).await;
    assert!(rows.contains(&(
        "2026-12-10".into(),
        "k1".into(),
        "email/email/redact".into(),
        5
    )));
    assert!(rows.contains(&(
        "2026-12-10".into(),
        "k1".into(),
        "heuristic-key-shape/secret/log_only".into(),
        2
    )));
}

#[tokio::test]
async fn privacy_rollup_splits_by_utc_day_and_handles_keyless() {
    let db = open("rollup-day-keyless").await;
    record(
        &db,
        "a",
        "2026-12-10T23:59:59Z",
        None,
        Some(email_privacy(1)),
    )
    .await;
    record(
        &db,
        "b",
        "2026-12-11T00:00:00Z",
        None,
        Some(email_privacy(1)),
    )
    .await;
    record(
        &db,
        "c",
        "2026-12-11T00:00:01Z",
        None,
        Some(email_privacy(4)),
    )
    .await;
    let rows: Vec<_> = finding_rows(&db)
        .await
        .into_iter()
        .filter(|r| r.2 == "email/email/redact")
        .collect();
    assert_eq!(
        rows,
        vec![
            (
                "2026-12-10".into(),
                "".into(),
                "email/email/redact".into(),
                1
            ),
            (
                "2026-12-11".into(),
                "".into(),
                "email/email/redact".into(),
                5
            ),
        ]
    );
}

#[tokio::test]
async fn privacy_rollup_writes_nothing_without_findings() {
    let db = open("rollup-empty").await;
    record(&db, "a", "2026-12-10T01:00:00Z", Some("k1"), None).await;
    record(
        &db,
        "b",
        "2026-12-10T01:00:00Z",
        Some("k1"),
        Some(json!({ "findings": {} })),
    )
    .await;
    assert!(finding_rows(&db).await.is_empty());
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM privacyHeuristicPrefixes")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn privacy_rollup_stores_prefix_only_and_no_values() {
    let db = open("rollup-prefix").await;
    let tail = "Zk3QpW9xLm2VbN7cTr5YhJ8d";
    let privacy = json!({
        "findings": { "secret:heuristic-key-shape": 1 },
        "actions": { "secret:heuristic-key-shape": "log_only" },
        "heuristicPrefixes": ["tok_"],
    });
    record(
        &db,
        "a",
        "2026-12-10T01:00:00Z",
        Some("k1"),
        Some(privacy.clone()),
    )
    .await;
    record(&db, "b", "2026-12-12T01:00:00Z", Some("k1"), Some(privacy)).await;
    let row = sqlx::query("SELECT prefix, count, lastSeenAt FROM privacyHeuristicPrefixes")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>(0), "tok_");
    assert_eq!(row.get::<i64, _>(1), 2);
    assert_eq!(row.get::<String, _>(2), "2026-12-12T01:00:00Z");
    let dump: Vec<Option<String>> = vec![
        sqlx::query_scalar("SELECT group_concat(day || apiKeyId || ruleId || category || action || count) FROM privacyFindingsDaily")
            .fetch_one(&db.pool)
            .await
            .unwrap(),
        sqlx::query_scalar("SELECT group_concat(prefix || count || lastSeenAt) FROM privacyHeuristicPrefixes")
            .fetch_one(&db.pool)
            .await
            .unwrap(),
    ];
    for text in dump.into_iter().flatten() {
        assert!(!text.contains(tail));
    }
}

#[tokio::test]
async fn privacy_rollup_rolls_back_with_usage() {
    let db = open("rollup-rollback").await;
    sqlx::query("CREATE TRIGGER fail_detail BEFORE INSERT ON requestDetails BEGIN SELECT RAISE(ABORT, 'forced'); END")
        .execute(&db.pool)
        .await
        .unwrap();
    let detail = json!({ "privacy": email_privacy(2) });
    let result = db
        .record_usage_and_detail(&UsageRecordInput {
            timestamp: "2026-12-10T01:00:00Z".into(),
            date_key: "2026-12-10".into(),
            provider: None,
            model: None,
            connection_id: None,
            api_key_id: Some("k1".into()),
            endpoint: None,
            prompt_tokens: 1,
            completion_tokens: 1,
            cached_tokens: 0,
            cost: 0.0,
            meta: None,
            detail_id: "x".into(),
            status: 200,
            detail_data: detail,
        })
        .await;
    assert!(result.is_err());
    assert!(finding_rows(&db).await.is_empty());
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM privacyHeuristicPrefixes")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn privacy_rollup_counts_ner_partial_requests_per_day() {
    let db = open("rollup-ner-partial").await;
    let partial = json!({ "findings": {}, "nerPartial": true });
    record(
        &db,
        "a",
        "2026-12-10T01:00:00Z",
        Some("k1"),
        Some(partial.clone()),
    )
    .await;
    record(&db, "b", "2026-12-10T05:00:00Z", Some("k1"), Some(partial)).await;
    let plain = json!({ "findings": {}, "nerPartial": false });
    record(&db, "c", "2026-12-10T06:00:00Z", Some("k1"), Some(plain)).await;
    let rows: Vec<(String, String, i64)> =
        sqlx::query("SELECT day, apiKeyId, count FROM privacyNerPartialDaily")
            .fetch_all(&db.pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| (r.get(0), r.get(1), r.get(2)))
            .collect();
    assert_eq!(rows, vec![("2026-12-10".into(), "k1".into(), 2)]);
    assert!(finding_rows(&db).await.is_empty());
}
