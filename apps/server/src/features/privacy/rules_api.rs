//! Rules API: `GET /api/privacy/rules`.
//!
//! Lists every rule id the firewall can report: built-in, catalog and the saved custom rules.
//! The response holds ids, categories, source and a lock flag. No pattern or keyword leaves
//! the server.

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::{
    catalog::{self, RULE_ID_PREFIX as CATALOG_PREFIX},
    custom_rules::{CustomRuleSpec, RULE_ID_PREFIX as CUSTOM_PREFIX},
    heuristic, known,
    ner::{
        address_cues,
        labels::{RULE_ADDRESS, RULE_PERSON},
    },
    types::Category,
};
use crate::shared::http::{
    ProductionState, authenticate_production, clear_cookie_on_denied, map_db_error,
};

/// Built-in rule ids with their category. The known credential rule cannot be disabled.
const BUILTIN: [(&str, Category); 10] = [
    ("pii-email", Category::Email),
    ("pii-phone", Category::Phone),
    ("pii-nik", Category::Nik),
    ("pii-card", Category::Card),
    ("pii-ip", Category::Ip),
    (heuristic::RULE_ID, Category::Secret),
    (known::RULE_ID, Category::Credential),
    (RULE_PERSON, Category::Person),
    (RULE_ADDRESS, Category::Address),
    (address_cues::RULE_CUE, Category::Address),
];

struct RuleEntry {
    id: String,
    category: &'static str,
    source: &'static str,
    locked: bool,
}

/// All rules, sorted by id.
fn collect(custom: &[CustomRuleSpec]) -> Vec<RuleEntry> {
    let mut list: Vec<RuleEntry> = BUILTIN
        .iter()
        .map(|(id, category)| RuleEntry {
            id: (*id).to_string(),
            category: category.as_str(),
            source: "builtin",
            locked: *id == known::RULE_ID,
        })
        .collect();
    list.extend(catalog::catalog().rules.iter().map(|rule| RuleEntry {
        id: format!("{CATALOG_PREFIX}{}", rule.id),
        category: Category::Secret.as_str(),
        source: "catalog",
        locked: false,
    }));
    list.extend(custom.iter().map(|spec| RuleEntry {
        id: format!("{CUSTOM_PREFIX}{}", spec.id),
        category: spec.category.as_str(),
        source: "custom",
        locked: false,
    }));
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

fn build_response(custom: &[CustomRuleSpec]) -> Value {
    let rules: Vec<Value> = collect(custom)
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "category": r.category,
                "source": r.source,
                "locked": r.locked,
            })
        })
        .collect();
    json!({ "rules": rules })
}

pub(crate) async fn privacy_rules_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    match state.privacy_active().await {
        Ok(active) => (
            StatusCode::OK,
            Json(build_response(&active.policy.custom_rules)),
        )
            .into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}
