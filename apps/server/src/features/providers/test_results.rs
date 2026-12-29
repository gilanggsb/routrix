//! The last test result of a connection or node, kept as JSON in the `kv` table
//! under the `provider_test` scope. It holds a status code or a fixed error
//! text only, never a secret or an upstream body.

use std::collections::HashMap;

use serde_json::{Value, json};
use sqlx::Row;

use crate::shared::{
    console_log::{LogEntry, console_log},
    db_core::{Database, DbError},
};

const SCOPE: &str = "provider_test";

#[derive(Debug, Clone, Copy)]
pub(crate) enum TestSubject {
    Connection,
    Node,
}

impl TestSubject {
    fn key(self, id: &str) -> String {
        match self {
            Self::Connection => format!("connection:{id}"),
            Self::Node => format!("node:{id}"),
        }
    }
}

impl Database {
    /// Stores a test result. A failure is logged: the test itself already ran.
    pub(crate) async fn record_provider_test(
        &self,
        subject: TestSubject,
        id: &str,
        at: &str,
        status: Option<u16>,
        error: &str,
    ) {
        let ok = status.is_some_and(|code| (200..300).contains(&code));
        let value = json!({ "ok": ok, "status": status, "error": error, "testedAt": at });
        let saved = async {
            sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
                .bind(SCOPE)
                .bind(subject.key(id))
                .bind(value.to_string())
                .execute(&self.pool)
                .await?;
            self.enforce_sidecar_modes()
        }
        .await;
        if let Err(error) = saved {
            warn(&format!("provider test result was not saved: {error}"));
        }
    }

    /// Drops a result that no longer describes the stored settings.
    pub(crate) async fn forget_provider_test(&self, subject: TestSubject, id: &str) {
        let deleted = sqlx::query("DELETE FROM kv WHERE scope = ? AND key = ?")
            .bind(SCOPE)
            .bind(subject.key(id))
            .execute(&self.pool)
            .await;
        if let Err(error) = deleted {
            warn(&format!("provider test result was not removed: {error}"));
        }
    }

    /// Sets `lastTest` (or null) on every connection or node object in `items`.
    pub(crate) async fn attach_provider_tests(
        &self,
        subject: TestSubject,
        items: &mut [Value],
    ) -> Result<(), DbError> {
        let rows = sqlx::query("SELECT key, value FROM kv WHERE scope = ?")
            .bind(SCOPE)
            .fetch_all(&self.pool)
            .await?;
        let mut stored: HashMap<String, Value> = rows
            .into_iter()
            .filter_map(|row| {
                let value = serde_json::from_str(&row.get::<String, _>("value")).ok()?;
                Some((row.get::<String, _>("key"), value))
            })
            .collect();
        for item in items {
            let key = subject.key(item["id"].as_str().unwrap_or_default());
            item["lastTest"] = stored.remove(&key).unwrap_or(Value::Null);
        }
        Ok(())
    }
}

fn warn(message: &str) {
    console_log().push_stderr(LogEntry::warn("providers", message.to_owned()));
}
