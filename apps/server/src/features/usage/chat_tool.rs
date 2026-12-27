//! Read-only usage tools for the dashboard chat. Output never carries raw key or
//! connection IDs (they become aliases) and never carries upstream error bodies
//! (they become a short category).

use std::{collections::HashMap, fmt};

use serde_json::{Map, Value, json};
use sqlx::Row;

use super::repo::RequestDetailFilters;
use crate::shared::{
    db_core::{Database, DbError, UsageBreakdownDimension, UsageBreakdownItem},
    http::format_epoch_utc,
};

const USAGE_PERIODS: [&str; 6] = ["all", "today", "24h", "7d", "30d", "60d"];
const MAX_DETAIL_ROWS: i64 = 50;
const MAX_BREAKDOWN_LIMIT: i64 = 50;
const DEFAULT_BREAKDOWN_LIMIT: i64 = 10;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: Value,
}

#[derive(Debug, PartialEq)]
pub(crate) enum ToolError {
    UnknownTool,
    BadArgs(&'static str),
    Db,
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTool => f.write_str("unknown tool"),
            Self::BadArgs(why) => write!(f, "invalid arguments: {why}"),
            Self::Db => f.write_str("usage data is unavailable"),
        }
    }
}

impl From<DbError> for ToolError {
    fn from(_: DbError) -> Self {
        Self::Db
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AliasKind {
    Key,
    Conn,
}

impl AliasKind {
    fn prefix(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Conn => "conn",
        }
    }
}

/// Maps real IDs to stable per-chat aliases (`key_A`, `conn_B`, ...).
#[derive(Debug, Default)]
pub(crate) struct AliasMap {
    by_id: HashMap<(AliasKind, String), usize>,
    entries: Vec<(String, String)>,
    counts: HashMap<AliasKind, usize>,
}

fn letters(mut n: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (n % 26) as u8);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

impl AliasMap {
    pub(crate) fn alias(&mut self, kind: AliasKind, real_id: &str) -> String {
        self.alias_named(kind, real_id, "unknown")
    }

    /// Same ID always gets the same alias. The display name is kept from the first
    /// call that gives a real one.
    pub(crate) fn alias_named(&mut self, kind: AliasKind, real_id: &str, name: &str) -> String {
        let key = (kind, real_id.to_owned());
        if let Some(&index) = self.by_id.get(&key) {
            if name != "unknown" && self.entries[index].1 == "unknown" {
                self.entries[index].1 = name.to_owned();
            }
            return self.entries[index].0.clone();
        }
        let count = self.counts.entry(kind).or_insert(0);
        let alias = format!("{}_{}", kind.prefix(), letters(*count));
        *count += 1;
        self.by_id.insert(key, self.entries.len());
        self.entries.push((alias.clone(), name.to_owned()));
        alias
    }

    pub(crate) fn entries(&self) -> Vec<(String, String)> {
        self.entries.clone()
    }
}

fn period_schema() -> Value {
    json!({"type": "string", "enum": USAGE_PERIODS, "default": "all"})
}

pub(crate) fn usage_tool_definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "usage_stats",
            description: "Totals for requests, tokens and cost, plus a per-day list, for a period.",
            parameters: json!({"type": "object", "properties": {"period": period_schema()}}),
        },
        ToolDef {
            name: "usage_breakdown",
            description: "Usage grouped by providers, models, accounts or API keys. IDs are aliases.",
            parameters: json!({"type": "object", "properties": {
                "period": period_schema(),
                "group": {"type": "string", "enum": ["providers", "models", "accounts", "apiKeys"]},
                "limit": {"type": "integer", "minimum": 1, "maximum": MAX_BREAKDOWN_LIMIT, "default": DEFAULT_BREAKDOWN_LIMIT}
            }, "required": ["group"]}),
        },
        ToolDef {
            name: "usage_request_details",
            description: "Recent requests (max 50 per page) with status and an error category. Error bodies are never shown.",
            parameters: json!({"type": "object", "properties": {
                "period": period_schema(),
                "provider": {"type": "string"},
                "model": {"type": "string"},
                "status": {"type": "integer", "minimum": 100, "maximum": 599},
                "page": {"type": "integer", "minimum": 1, "default": 1}
            }}),
        },
    ]
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn period_bounds(period: &str, now: u64) -> Result<Option<(String, String)>, ToolError> {
    let midnight = now - now % 86_400;
    let start = match period {
        "all" => return Ok(None),
        "today" => midnight,
        "24h" => now.saturating_sub(86_400),
        "7d" => midnight.saturating_sub(6 * 86_400),
        "30d" => midnight.saturating_sub(29 * 86_400),
        "60d" => midnight.saturating_sub(59 * 86_400),
        _ => return Err(ToolError::BadArgs("unknown period")),
    };
    Ok(Some((format_epoch_utc(start).1, format_epoch_utc(now).1)))
}

fn parse_args(args_json: &str) -> Result<Map<String, Value>, ToolError> {
    if args_json.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(args_json) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(Value::Null) => Ok(Map::new()),
        _ => Err(ToolError::BadArgs("arguments must be a JSON object")),
    }
}

fn str_arg<'a>(args: &'a Map<String, Value>, name: &'static str) -> Result<Option<&'a str>, ToolError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(ToolError::BadArgs("expected a string")),
    }
}

fn int_arg(args: &Map<String, Value>, name: &'static str, min: i64, max: i64) -> Result<Option<i64>, ToolError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .filter(|v| (min..=max).contains(v))
            .map(Some)
            .ok_or(ToolError::BadArgs("integer out of range")),
    }
}

fn bounds_arg(args: &Map<String, Value>) -> Result<Option<(String, String)>, ToolError> {
    period_bounds(str_arg(args, "period")?.unwrap_or("all"), now_secs())
}

fn as_refs(bounds: &Option<(String, String)>) -> Option<(&str, &str)> {
    bounds.as_ref().map(|(s, e)| (s.as_str(), e.as_str()))
}

/// Maps a status and the stored error body to a coarse category. The body is only
/// read to pick the category and is never copied to the output.
fn error_category(status: i64, body: Option<&Value>) -> &'static str {
    let text = body.map(|b| b.to_string().to_lowercase()).unwrap_or_default();
    match status {
        402 => "quota",
        429 if text.contains("quota") || text.contains("insufficient") || text.contains("billing") => "quota",
        429 => "rate_limit",
        401 | 403 => "auth",
        408 | 504 => "timeout",
        500..=599 => "upstream",
        _ => "unknown",
    }
}

fn stats_json(summary: crate::shared::db_core::UsageSummary) -> Value {
    json!({
        "totalRequests": summary.total_requests,
        "promptTokens": summary.total_prompt_tokens,
        "completionTokens": summary.total_completion_tokens,
        "cachedTokens": summary.total_cached_tokens,
        "cost": summary.total_cost,
        "daily": summary.daily.into_iter().map(|d| json!({"date": d.date_key, "data": d.data})).collect::<Vec<_>>(),
    })
}

fn breakdown_json(dim: UsageBreakdownDimension, kind: Option<AliasKind>, aliases: &mut AliasMap) -> Value {
    let items = dim
        .items
        .into_iter()
        .map(|item: UsageBreakdownItem| {
            let id = match (kind, item.id.as_deref()) {
                (Some(kind), Some(real)) => {
                    let name = display_name(kind, &item, real);
                    Value::String(aliases.alias_named(kind, real, &name))
                }
                (None, Some(_)) => Value::String(item.label.clone()),
                (_, None) => Value::Null,
            };
            let label = if kind.is_some() { Value::Null } else { Value::String(item.label.clone()) };
            json!({
                "id": id, "label": label, "requests": item.requests,
                "promptTokens": item.prompt_tokens, "completionTokens": item.completion_tokens,
                "cachedTokens": item.cached_tokens, "totalTokens": item.total_tokens,
                "cost": item.cost, "lastUsed": item.last_used,
            })
        })
        .collect::<Vec<_>>();
    json!({"items": items, "truncated": dim.truncated})
}

fn display_name(kind: AliasKind, item: &UsageBreakdownItem, real_id: &str) -> String {
    if item.missing {
        return match kind {
            AliasKind::Key => "deleted key",
            AliasKind::Conn => "deleted connection",
        }
        .to_owned();
    }
    if item.label == real_id || item.label.is_empty() {
        return "unnamed".to_owned();
    }
    item.label.clone()
}

async fn connection_name(db: &Database, id: &str) -> Option<String> {
    let row = sqlx::query("SELECT name FROM providerConnections WHERE id = ?")
        .bind(id)
        .fetch_optional(&db.pool)
        .await
        .ok()??;
    let name: String = row.try_get("name").ok()?;
    (!name.is_empty() && name != id).then_some(name)
}

pub(crate) async fn run_usage_tool(
    db: &Database,
    name: &str,
    args_json: &str,
    aliases: &mut AliasMap,
) -> Result<Value, ToolError> {
    match name {
        "usage_stats" | "usage_breakdown" | "usage_request_details" => {}
        _ => return Err(ToolError::UnknownTool),
    }
    let args = parse_args(args_json)?;
    let bounds = bounds_arg(&args)?;
    match name {
        "usage_stats" => Ok(stats_json(db.query_usage_period(as_refs(&bounds)).await?)),
        "usage_breakdown" => {
            let group = str_arg(&args, "group")?.ok_or(ToolError::BadArgs("group is required"))?;
            let limit = int_arg(&args, "limit", 1, MAX_BREAKDOWN_LIMIT)?.unwrap_or(DEFAULT_BREAKDOWN_LIMIT);
            if !["providers", "models", "accounts", "apiKeys"].contains(&group) {
                return Err(ToolError::BadArgs("unknown group"));
            }
            let b = db.query_usage_breakdown(as_refs(&bounds), limit).await?;
            let out = match group {
                "providers" => breakdown_json(b.providers, None, aliases),
                "models" => breakdown_json(b.models, None, aliases),
                "accounts" => breakdown_json(b.accounts, Some(AliasKind::Conn), aliases),
                _ => breakdown_json(b.api_keys, Some(AliasKind::Key), aliases),
            };
            Ok(out)
        }
        _ => details(db, &args, bounds, aliases).await,
    }
}

async fn details(
    db: &Database,
    args: &Map<String, Value>,
    bounds: Option<(String, String)>,
    aliases: &mut AliasMap,
) -> Result<Value, ToolError> {
    let status = int_arg(args, "status", 100, 599)?;
    let page = int_arg(args, "page", 1, 1_000_000)?.unwrap_or(1);
    let filters = RequestDetailFilters {
        provider: str_arg(args, "provider")?.map(str::to_owned),
        model: str_arg(args, "model")?.map(str::to_owned),
        status,
        start: bounds.as_ref().map(|(s, _)| s.clone()),
        end: bounds.as_ref().map(|(_, e)| e.clone()),
    };
    let offset = (page - 1) * MAX_DETAIL_ROWS;
    let (total, rows) = db
        .list_request_details_sanitized_page(&filters, MAX_DETAIL_ROWS, offset)
        .await?;
    let mut items = Vec::new();
    for row in rows.into_iter().take(MAX_DETAIL_ROWS as usize) {
        let connection = match row.connection_id.as_deref() {
            Some(id) => {
                let name = connection_name(db, id).await.unwrap_or_else(|| "deleted connection".to_owned());
                Value::String(aliases.alias_named(AliasKind::Conn, id, &name))
            }
            None => Value::Null,
        };
        let category = if row.status >= 400 {
            let body = row.data.pointer("/provider/response/body");
            Value::String(error_category(row.status, body).to_owned())
        } else {
            Value::Null
        };
        items.push(json!({
            "timestamp": row.timestamp, "provider": row.provider, "model": row.model,
            "status": row.status, "category": category, "connection": connection,
        }));
    }
    Ok(json!({"page": page, "pageSize": MAX_DETAIL_ROWS, "total": total, "items": items}))
}
