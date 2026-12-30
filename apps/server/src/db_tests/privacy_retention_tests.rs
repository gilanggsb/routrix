use crate::db::Database;
use crate::features::privacy::retention::{cutoff_day, run_retention};

use super::unique_dir;

/// 2026-12-23T12:00:00Z
const NOW: u64 = 1_798_027_200;
const DAY: u64 = 86_400;

async fn open(name: &str) -> Database {
    let db = Database::open(&unique_dir(name)).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    db
}

async fn add_finding(db: &Database, day: &str) {
    sqlx::query("INSERT INTO privacyFindingsDaily (day, apiKeyId, ruleId, category, action, count) VALUES (?, '', 'email', 'email', 'redact', 1)")
        .bind(day)
        .execute(&db.pool)
        .await
        .unwrap();
}

async fn add_prefix(db: &Database, prefix: &str, seen: &str) {
    sqlx::query(
        "INSERT INTO privacyHeuristicPrefixes (prefix, count, lastSeenAt) VALUES (?, 1, ?)",
    )
    .bind(prefix)
    .bind(seen)
    .execute(&db.pool)
    .await
    .unwrap();
}

async fn column(db: &Database, sql: &'static str) -> Vec<String> {
    sqlx::query_scalar(sql).fetch_all(&db.pool).await.unwrap()
}

#[test]
fn cutoff_is_a_pure_utc_day_function_of_now() {
    assert_eq!(cutoff_day(NOW), "2026-09-24");
    assert_eq!(cutoff_day(NOW + DAY - 1 - 43_200), "2026-09-24");
    assert_eq!(cutoff_day(NOW + 43_200), "2026-09-25");
    assert_eq!(cutoff_day(0), "1970-01-01");
}

#[tokio::test]
async fn findings_keep_89_and_90_days_and_drop_91() {
    let db = open("retention-findings").await;
    for day in ["2026-09-25", "2026-09-24", "2026-09-23", "2026-12-23"] {
        add_finding(&db, day).await;
    }
    let (findings, prefixes) = run_retention(&db, NOW).await.unwrap();
    assert_eq!((findings, prefixes), (1, 0));
    let left = column(&db, "SELECT day FROM privacyFindingsDaily ORDER BY day").await;
    assert_eq!(left, ["2026-09-24", "2026-09-25", "2026-12-23"]);
}

#[tokio::test]
async fn prefixes_follow_last_seen_at() {
    let db = open("retention-prefixes").await;
    add_prefix(&db, "old_", "2026-09-23T23:59:59.000Z").await;
    add_prefix(&db, "edge_", "2026-09-24T00:00:00.000Z").await;
    add_prefix(&db, "new_", "2026-12-22T10:00:00.000Z").await;
    let (_, prefixes) = run_retention(&db, NOW).await.unwrap();
    assert_eq!(prefixes, 1);
    let left = column(
        &db,
        "SELECT prefix FROM privacyHeuristicPrefixes ORDER BY prefix",
    )
    .await;
    assert_eq!(left, ["edge_", "new_"]);
}

#[tokio::test]
async fn old_partial_scan_rows_are_still_deleted() {
    let db = open("retention-old-partial").await;
    for day in ["2026-09-23", "2026-09-24"] {
        sqlx::query("INSERT INTO privacyNerPartialDaily (day, apiKeyId, count) VALUES (?, '', 1)")
            .bind(day)
            .execute(&db.pool)
            .await
            .unwrap();
    }
    run_retention(&db, NOW).await.unwrap();
    let left = column(&db, "SELECT day FROM privacyNerPartialDaily").await;
    assert_eq!(left, ["2026-09-24"]);
}

#[tokio::test]
async fn empty_tables_are_fine() {
    let db = open("retention-empty").await;
    assert_eq!(run_retention(&db, NOW).await.unwrap(), (0, 0));
}
