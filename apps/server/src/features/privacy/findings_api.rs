//! Findings API: `GET /api/privacy/findings?days=7|30|90`.
//!
//! Reads only the aggregate tables. The response holds rule ids, categories, safe prefixes
//! and counts. No matched value exists in these tables, so none can leak here.

use std::collections::{BTreeMap, HashMap};

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::findings_repo::{FindingRow, PrefixRow, finding_rows, key_names, top_prefixes};
use crate::shared::http::{
    ProductionState, authenticate_production, clear_cookie_on_denied, format_epoch_utc,
    map_db_error,
};

const ALLOWED_DAYS: [u32; 3] = [7, 30, 90];
const DEFAULT_DAYS: u32 = 7;
const MAX_RULES: usize = 10;
const MAX_KEYS: usize = 20;
const NO_KEY_LABEL: &str = "No key / Local Chat";
const DELETED_KEY_LABEL: &str = "Deleted key";

/// Counts split by the action taken.
#[derive(Default, Clone, Copy)]
struct Split {
    blocked: i64,
    redacted: i64,
    log_only: i64,
}

impl Split {
    fn add(&mut self, action: &str, count: i64) {
        match action {
            "block" => self.blocked += count,
            "redact" => self.redacted += count,
            _ => self.log_only += count,
        }
    }

    fn total(self) -> i64 {
        self.blocked + self.redacted + self.log_only
    }

    fn json(self) -> Value {
        json!({
            "total": self.total(),
            "blocked": self.blocked,
            "redacted": self.redacted,
            "logOnly": self.log_only,
        })
    }

    fn json_with(self, extra: Value) -> Value {
        let mut value = self.json();
        if let (Some(map), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
            map.extend(extra.clone());
        }
        value
    }
}

/// Sorts by total desc, then name asc, and keeps `limit` entries.
fn top<K: Ord + Clone>(map: BTreeMap<K, Split>, limit: usize) -> Vec<(K, Split)> {
    let mut list: Vec<(K, Split)> = map.into_iter().collect();
    list.sort_by(|a, b| b.1.total().cmp(&a.1.total()).then_with(|| a.0.cmp(&b.0)));
    list.truncate(limit);
    list
}

fn key_label(api_key_id: &str, names: &HashMap<String, String>) -> String {
    if api_key_id.is_empty() {
        NO_KEY_LABEL.to_string()
    } else {
        names
            .get(api_key_id)
            .cloned()
            .unwrap_or_else(|| DELETED_KEY_LABEL.to_string())
    }
}

/// UTC days of the window, oldest first, ending at the day of `now_secs`.
fn window_days(now_secs: u64, days: u32) -> Vec<String> {
    (0..u64::from(days))
        .rev()
        .map(|back| format_epoch_utc(now_secs.saturating_sub(back * 86_400)).0)
        .collect()
}

fn by_key_json(by_key: BTreeMap<String, Split>, names: &HashMap<String, String>) -> Vec<Value> {
    top(by_key, MAX_KEYS)
        .into_iter()
        .map(|(id, split)| {
            let deleted = !id.is_empty() && !names.contains_key(&id);
            split.json_with(json!({
                "apiKeyId": (!id.is_empty()).then_some(&id),
                "name": key_label(&id, names),
                "deleted": deleted,
            }))
        })
        .collect()
}

/// Folds the rows into the response. Pure, so tests need no database.
fn build_response(
    rows: &[FindingRow],
    names: &HashMap<String, String>,
    prefixes: &[PrefixRow],
    now_secs: u64,
    days: u32,
) -> Value {
    let day_list = window_days(now_secs, days);
    let mut totals = Split::default();
    let mut by_category: BTreeMap<String, Split> = BTreeMap::new();
    let mut by_rule: BTreeMap<(String, String), Split> = BTreeMap::new();
    let mut rule_counts: BTreeMap<String, i64> = BTreeMap::new();
    let mut by_key: BTreeMap<String, Split> = BTreeMap::new();
    let mut daily: BTreeMap<&str, Split> = day_list
        .iter()
        .map(|d| (d.as_str(), Split::default()))
        .collect();
    for row in rows {
        let Some(day) = daily.get_mut(row.day.as_str()) else {
            continue;
        };
        day.add(&row.action, row.count);
        totals.add(&row.action, row.count);
        by_category
            .entry(row.category.clone())
            .or_default()
            .add(&row.action, row.count);
        by_rule
            .entry((row.rule_id.clone(), row.category.clone()))
            .or_default()
            .add(&row.action, row.count);
        *rule_counts.entry(row.rule_id.clone()).or_default() += row.count;
        by_key
            .entry(row.api_key_id.clone())
            .or_default()
            .add(&row.action, row.count);
    }
    json!({
        "days": days,
        "totals": totals.json(),
        "byCategory": top(by_category, usize::MAX)
            .into_iter()
            .map(|(category, s)| s.json_with(json!({ "category": category })))
            .collect::<Vec<_>>(),
        "topRules": top(by_rule, MAX_RULES)
            .into_iter()
            .map(|((rule_id, category), s)| {
                s.json_with(json!({ "ruleId": rule_id, "category": category }))
            })
            .collect::<Vec<_>>(),
        "ruleCounts": rule_counts,
        "byApiKey": by_key_json(by_key, names),
        "daily": day_list
            .iter()
            .map(|d| daily[d.as_str()].json_with(json!({ "day": d })))
            .collect::<Vec<_>>(),
        "heuristicPrefixes": prefixes
            .iter()
            .map(|p| json!({
                "prefix": p.prefix,
                "count": p.count,
                "lastSeenAt": p.last_seen_at,
            }))
            .collect::<Vec<_>>(),
    })
}

fn invalid_days_response() -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": "days must be 7, 30 or 90", "allowed": ALLOWED_DAYS })),
    )
        .into_response()
}

fn parse_days(query: &HashMap<String, String>) -> Option<u32> {
    match query.get("days") {
        None => Some(DEFAULT_DAYS),
        Some(raw) => raw
            .parse::<u32>()
            .ok()
            .filter(|days| ALLOWED_DAYS.contains(days)),
    }
}

pub(crate) async fn privacy_findings_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let Some(days) = parse_days(&query) else {
        return invalid_days_response();
    };
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let now = state.clock.now();
    let window = window_days(now, days);
    let (from_day, to_day) = (&window[0], &window[window.len() - 1]);
    let result = async {
        let rows = finding_rows(&db, from_day, to_day).await?;
        let names = key_names(&db).await?;
        let prefixes = top_prefixes(&db, from_day).await?;
        Ok::<Value, crate::shared::db_core::DbError>(build_response(
            &rows, &names, &prefixes, now, days,
        ))
    }
    .await;
    match result {
        Ok(body) => (StatusCode::OK, Json(body)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}
