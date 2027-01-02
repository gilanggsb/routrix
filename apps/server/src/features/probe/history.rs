use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{QueryBuilder, Row, Sqlite};

use crate::shared::db_core::{Database, DbError};

pub const DEFAULT_HISTORY_PAGE_SIZE: u64 = 10;
pub const MAX_HISTORY_PAGE_SIZE: u64 = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeRunRecord {
    pub id: String,
    pub created_at: String,
    pub mode: String,
    pub target: String,
    pub protocol: String,
    pub claim: String,
    pub verdict: String,
    pub top_model: Option<String>,
    pub confidence: Option<f64>,
    pub rounds: u64,
    pub valid_samples: u64,
    pub reference_version: String,
    pub rounds_detail: Option<Value>,
}

#[derive(Debug, Clone, Default)]
pub struct ProbeHistoryQuery {
    pub search: Option<String>,
    pub mode: Option<String>,
    pub protocol: Option<String>,
    pub verdict: Option<String>,
    pub from_utc: Option<String>,
    pub to_utc: Option<String>,
    pub page: u64,
    pub page_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeHistoryPage {
    pub items: Vec<ProbeRunRecord>,
    pub total: u64,
    pub page: u64,
    pub page_size: u64,
    pub total_pages: u64,
}

fn push_filters(qb: &mut QueryBuilder<Sqlite>, query: &ProbeHistoryQuery) {
    let mut has_where = false;
    let mut sep = |qb: &mut QueryBuilder<Sqlite>| {
        if has_where {
            qb.push(" AND ");
        } else {
            qb.push(" WHERE ");
            has_where = true;
        }
    };

    if let Some(search) = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pattern = format!("%{search}%");
        sep(qb);
        qb.push("(target LIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" OR claim LIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" OR COALESCE(topModel, '') LIKE ");
        qb.push_bind(pattern);
        qb.push(")");
    }
    if let Some(mode) = query
        .mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sep(qb);
        qb.push("mode = ");
        qb.push_bind(mode.to_owned());
    }
    if let Some(protocol) = query
        .protocol
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sep(qb);
        qb.push("protocol = ");
        qb.push_bind(protocol.to_owned());
    }
    if let Some(verdict) = query
        .verdict
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sep(qb);
        qb.push("verdict = ");
        qb.push_bind(verdict.to_owned());
    }
    if let Some(from) = query
        .from_utc
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sep(qb);
        qb.push("createdAt >= ");
        qb.push_bind(from.to_owned());
    }
    if let Some(to) = query
        .to_utc
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sep(qb);
        qb.push("createdAt <= ");
        qb.push_bind(to.to_owned());
    }
}

impl Database {
    pub async fn insert_probe_run(&self, record: &ProbeRunRecord) -> Result<(), DbError> {
        let rounds_json = record
            .rounds_detail
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| DbError::InvalidInput)?;

        sqlx::query(
            "INSERT INTO probeRuns (id, createdAt, mode, target, protocol, claim, verdict, topModel, confidence, rounds, validSamples, referenceVersion, roundsJson)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&record.id)
        .bind(&record.created_at)
        .bind(&record.mode)
        .bind(&record.target)
        .bind(&record.protocol)
        .bind(&record.claim)
        .bind(&record.verdict)
        .bind(&record.top_model)
        .bind(record.confidence)
        .bind(record.rounds as i64)
        .bind(record.valid_samples as i64)
        .bind(&record.reference_version)
        .bind(rounds_json)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn query_probe_history(
        &self,
        query: &ProbeHistoryQuery,
    ) -> Result<ProbeHistoryPage, DbError> {
        let page = query.page.max(1);
        let page_size = if query.page_size == 0 {
            DEFAULT_HISTORY_PAGE_SIZE
        } else {
            query.page_size.min(MAX_HISTORY_PAGE_SIZE)
        };

        let mut count_qb: QueryBuilder<Sqlite> =
            QueryBuilder::new("SELECT COUNT(*) FROM probeRuns");
        push_filters(&mut count_qb, query);
        let total: i64 = count_qb.build_query_scalar().fetch_one(&self.pool).await?;
        let total = total.max(0) as u64;
        let total_pages = total.div_ceil(page_size).max(1);
        let offset = (page - 1).saturating_mul(page_size);

        let mut list_qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT id, createdAt, mode, target, protocol, claim, verdict, topModel, confidence, rounds, validSamples, referenceVersion, roundsJson FROM probeRuns",
        );
        push_filters(&mut list_qb, query);
        list_qb.push(" ORDER BY createdAt DESC, id DESC LIMIT ");
        list_qb.push_bind(page_size as i64);
        list_qb.push(" OFFSET ");
        list_qb.push_bind(offset as i64);

        let rows = list_qb.build().fetch_all(&self.pool).await?;
        let items = rows
            .into_iter()
            .map(|r| {
                let rounds_raw: Option<String> = r.get("roundsJson");
                let rounds_detail = rounds_raw
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok());
                ProbeRunRecord {
                    id: r.get("id"),
                    created_at: r.get("createdAt"),
                    mode: r.get("mode"),
                    target: r.get("target"),
                    protocol: r.get("protocol"),
                    claim: r.get("claim"),
                    verdict: r.get("verdict"),
                    top_model: r.get("topModel"),
                    confidence: r.get("confidence"),
                    rounds: (r.get::<i64, _>("rounds")).max(0) as u64,
                    valid_samples: (r.get::<i64, _>("validSamples")).max(0) as u64,
                    reference_version: r.get("referenceVersion"),
                    rounds_detail,
                }
            })
            .collect();

        Ok(ProbeHistoryPage {
            items,
            total,
            page,
            page_size,
            total_pages,
        })
    }

    pub async fn clear_probe_history(&self) -> Result<u64, DbError> {
        let res = sqlx::query("DELETE FROM probeRuns")
            .execute(&self.pool)
            .await?;
        self.enforce_sidecar_modes()?;
        Ok(res.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::shared::{db_core::SCHEMA_VERSION, keys::InMemoryKeyProvider};

    use super::*;

    #[tokio::test]
    async fn migration_v9_to_v10_and_history_pagination_and_filters() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-probe-hist-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let kp = InMemoryKeyProvider::single(1, [4u8; 32]).unwrap();
        let db = Database::open(&dir).await.unwrap();
        db.migrate(&kp).await.unwrap();
        assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);
        assert_eq!(SCHEMA_VERSION, 10);

        for i in 1..=15u64 {
            db.insert_probe_run(&ProbeRunRecord {
                id: format!("run-{i:02}"),
                created_at: format!("2026-12-31T00:00:{i:02}Z"),
                mode: if i % 2 == 0 { "provider" } else { "custom" }.to_owned(),
                target: if i % 2 == 0 {
                    "openai/gpt-4o".to_owned()
                } else {
                    "api.example.com (claude-3-5-sonnet)".to_owned()
                },
                protocol: "chat_completions".to_owned(),
                claim: "gpt-4o".to_owned(),
                verdict: if i == 15 {
                    "likely_substituted"
                } else {
                    "verified"
                }
                .to_owned(),
                top_model: Some("gpt-4o".to_owned()),
                confidence: Some(0.96),
                rounds: 1,
                valid_samples: 3,
                reference_version: "sha-abc".to_owned(),
                rounds_detail: None,
            })
            .await
            .unwrap();
        }

        let page1 = db
            .query_probe_history(&ProbeHistoryQuery {
                page: 1,
                page_size: 10,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(page1.total, 15);
        assert_eq!(page1.total_pages, 2);
        assert_eq!(page1.items.len(), 10);
        assert_eq!(page1.items[0].id, "run-15");

        let page2 = db
            .query_probe_history(&ProbeHistoryQuery {
                page: 2,
                page_size: 10,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(page2.items.len(), 5);

        let filtered = db
            .query_probe_history(&ProbeHistoryQuery {
                verdict: Some("likely_substituted".to_owned()),
                page: 1,
                page_size: 10,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(filtered.total, 1);
        assert_eq!(filtered.items[0].id, "run-15");

        assert_eq!(db.clear_probe_history().await.unwrap(), 15);
        let empty = db
            .query_probe_history(&ProbeHistoryQuery::default())
            .await
            .unwrap();
        assert_eq!(empty.total, 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
