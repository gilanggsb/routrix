//! Daily retention for the privacy aggregate tables. Rows older than 90 days go away.
//! Logs carry counts only, never values.

use std::sync::Arc;
use std::time::Duration;

use crate::shared::{
    console_log::{LogEntry, console_log},
    db_core::Database,
    http::Clock,
};

const RETENTION_DAYS: u64 = 90;
const RUN_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// UTC day (`YYYY-MM-DD`) of the oldest row to keep. Older days are deleted.
pub fn cutoff_day(now_secs: u64) -> String {
    let days = (now_secs / 86_400).saturating_sub(RETENTION_DAYS) as i64;
    // Civil-from-days (Howard Hinnant), proleptic Gregorian.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Deletes expired rows. Returns (findings rows, prefix rows) removed.
pub async fn run_retention(db: &Database, now_secs: u64) -> Result<(u64, u64), sqlx::Error> {
    let cutoff = cutoff_day(now_secs);
    let findings = sqlx::query("DELETE FROM privacyFindingsDaily WHERE day < ?")
        .bind(&cutoff)
        .execute(&db.pool)
        .await?
        .rows_affected();
    sqlx::query("DELETE FROM privacyNerPartialDaily WHERE day < ?")
        .bind(&cutoff)
        .execute(&db.pool)
        .await?;
    let prefixes = sqlx::query("DELETE FROM privacyHeuristicPrefixes WHERE date(lastSeenAt) < ?")
        .bind(&cutoff)
        .execute(&db.pool)
        .await?
        .rows_affected();
    Ok((findings, prefixes))
}

/// Runs once now, then every 24 hours. The task ends with the runtime.
pub fn spawn_retention_scheduler(db: Arc<Database>, clock: Arc<dyn Clock>) {
    tokio::spawn(async move {
        loop {
            if run_retention(&db, clock.now()).await.is_err() {
                console_log().push(LogEntry::warn("privacy", "retention cleanup failed"));
            }
            tokio::time::sleep(RUN_INTERVAL).await;
        }
    });
}
