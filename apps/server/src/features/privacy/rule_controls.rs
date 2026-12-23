//! Per-rule controls of the privacy policy: `disabledRules`, `allowlist`, `ruleActions`.
//!
//! Errors name a field and a fixed reason, never an entry text. Entry values are never logged.

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde_json::{Map, Value, json};

use super::catalog;
use super::custom_rules::{RuleError, compile_regex};
use super::pii::TextHit;
use super::policy::Action;
use super::types::Category;

/// Rule id of the credentials known to Routrix. It can never be disabled or relaxed.
const RESERVED_RULE_ID: &str = "routrix-known-credential";
/// Catalog rules that fire on ordinary code too. They log only until a rule action says more.
const NOISY_RULES: [&str; 1] = ["generic-api-key"];
const MAX_RULE_IDS: usize = 200;
const MAX_ID_BYTES: usize = 80;
const MAX_LITERALS: usize = 200;
const MAX_REGEXES: usize = 100;
const MAX_ENTRY_BYTES: usize = 500;

/// Values that must not be reported: exact literals and regexes (searched, not anchored).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowlist {
    pub literals: Vec<String>,
    pub regex: Vec<String>,
}

/// Rule controls as stored in the policy. Ordered containers keep the policy version stable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleControls {
    pub disabled_rules: BTreeSet<String>,
    pub allowlist: Allowlist,
    pub rule_actions: BTreeMap<String, Action>,
}

/// JSON keys of the controls inside `privacyFirewall`.
pub const FIELDS: [&str; 3] = ["disabledRules", "allowlist", "ruleActions"];

fn bad(field: &'static str, reason: &'static str) -> RuleError {
    RuleError::field(field, reason)
}

fn strings(
    value: Option<&Value>,
    field: &'static str,
    max: usize,
    max_bytes: usize,
) -> Result<Vec<String>, RuleError> {
    let items = match value {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(bad(field, "must be a list of strings")),
    };
    if items.len() > max {
        return Err(bad(field, "too many entries"));
    }
    items
        .iter()
        .map(|item| match item.as_str() {
            Some(text) if !text.is_empty() && text.len() <= max_bytes => Ok(text.to_owned()),
            _ => Err(bad(
                field,
                "entries must be non-empty strings of limited length",
            )),
        })
        .collect()
}

fn parse_disabled(value: Option<&Value>) -> Result<BTreeSet<String>, RuleError> {
    let ids = strings(value, "disabledRules", MAX_RULE_IDS, MAX_ID_BYTES)?;
    if ids.iter().any(|id| id == RESERVED_RULE_ID) {
        return Err(bad("disabledRules", "credential rules cannot be disabled"));
    }
    Ok(ids.into_iter().collect())
}

fn parse_allowlist(value: Option<&Value>) -> Result<Allowlist, RuleError> {
    let object = match value {
        None | Some(Value::Null) => return Ok(Allowlist::default()),
        Some(Value::Object(object)) => object,
        Some(_) => return Err(bad("allowlist", "must be an object")),
    };
    if object.keys().any(|k| k != "literals" && k != "regex") {
        return Err(bad("allowlist", "unknown allowlist field"));
    }
    let literals = strings(
        object.get("literals"),
        "allowlist.literals",
        MAX_LITERALS,
        MAX_ENTRY_BYTES,
    )?;
    let regex = strings(
        object.get("regex"),
        "allowlist.regex",
        MAX_REGEXES,
        MAX_ENTRY_BYTES,
    )?;
    if regex.iter().any(|pattern| compile_regex(pattern).is_none()) {
        return Err(bad("allowlist.regex", "invalid regex"));
    }
    Ok(Allowlist { literals, regex })
}

fn parse_actions(value: Option<&Value>) -> Result<BTreeMap<String, Action>, RuleError> {
    let map = match value {
        None | Some(Value::Null) => return Ok(BTreeMap::new()),
        Some(Value::Object(map)) => map,
        Some(_) => return Err(bad("ruleActions", "must be an object")),
    };
    if map.len() > MAX_RULE_IDS {
        return Err(bad("ruleActions", "too many entries"));
    }
    let mut actions = BTreeMap::new();
    for (id, action) in map {
        if id.is_empty() || id.len() > MAX_ID_BYTES || id == RESERVED_RULE_ID {
            return Err(bad("ruleActions", "invalid rule id"));
        }
        let action = action
            .as_str()
            .and_then(Action::parse)
            .ok_or_else(|| bad("ruleActions", "unknown action"))?;
        actions.insert(id.clone(), action);
    }
    Ok(actions)
}

/// Rule id without the catalog prefix, so `generic-api-key` and `catalog-generic-api-key`
/// both name the catalog rule.
fn short_id(rule_id: &str) -> &str {
    rule_id
        .strip_prefix(catalog::RULE_ID_PREFIX)
        .unwrap_or(rule_id)
}

impl RuleControls {
    /// Reads the controls from a `privacyFirewall` object. Missing fields give empty controls.
    pub fn parse(object: &Map<String, Value>) -> Result<Self, RuleError> {
        Ok(Self {
            disabled_rules: parse_disabled(object.get("disabledRules"))?,
            allowlist: parse_allowlist(object.get("allowlist"))?,
            rule_actions: parse_actions(object.get("ruleActions"))?,
        })
    }

    pub fn to_value(&self) -> Map<String, Value> {
        let actions: Map<String, Value> = self
            .rule_actions
            .iter()
            .map(|(id, action)| (id.clone(), Value::String(action.as_str().to_owned())))
            .collect();
        let mut out = Map::new();
        out.insert("disabledRules".into(), json!(self.disabled_rules));
        out.insert(
            "allowlist".into(),
            json!({ "literals": self.allowlist.literals, "regex": self.allowlist.regex }),
        );
        out.insert("ruleActions".into(), Value::Object(actions));
        out
    }

    /// Explicit action of a rule, else the noisy default (`log_only`), else `None`.
    pub fn rule_action(&self, rule_id: &str) -> Option<Action> {
        let short = short_id(rule_id);
        self.rule_actions
            .get(rule_id)
            .or_else(|| self.rule_actions.get(short))
            .copied()
            .or_else(|| NOISY_RULES.contains(&short).then_some(Action::LogOnly))
    }
}

/// The controls ready for scanning: allowlist regexes compiled once per rule set.
#[derive(Default)]
pub struct CompiledControls {
    disabled: BTreeSet<String>,
    literals: BTreeSet<String>,
    regexes: Vec<Regex>,
}

impl CompiledControls {
    pub fn build(controls: &RuleControls) -> Self {
        Self {
            disabled: controls.disabled_rules.clone(),
            literals: controls.allowlist.literals.iter().cloned().collect(),
            regexes: controls
                .allowlist
                .regex
                .iter()
                .filter_map(|pattern| compile_regex(pattern))
                .collect(),
        }
    }

    /// Drops hits of disabled rules and hits whose value is allowlisted. Credential hits stay.
    pub fn retain(&self, text: &str, hits: &mut Vec<TextHit>) {
        if self.disabled.is_empty() && self.literals.is_empty() && self.regexes.is_empty() {
            return;
        }
        hits.retain(|hit| hit.category == Category::Credential || !self.drops(text, hit));
    }

    fn drops(&self, text: &str, hit: &TextHit) -> bool {
        if self.disabled.contains(&*hit.rule_id) || self.disabled.contains(short_id(&hit.rule_id)) {
            return true;
        }
        text.get(hit.range.clone())
            .is_some_and(|value| self.literals.contains(value) || self.allows_by_regex(value))
    }

    fn allows_by_regex(&self, value: &str) -> bool {
        self.regexes.iter().any(|regex| regex.is_match(value))
    }
}
