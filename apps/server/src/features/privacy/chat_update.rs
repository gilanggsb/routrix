//! The `privacy_update` change from the dashboard chat: which fields it may touch, what it
//! would do, and the merge that runs when the user allows it. Nothing here writes.

use std::fmt;

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{
    chat_update_rules::{OP_KEYS, RuleDetail, SampleResult, edit_rules, rule_change},
    policy::{GuardFailure, PrivacyPolicy, SETTINGS_KEY},
    types::Category,
};
use crate::{features::usage::chat_approval::to_hex, shared::db_core::Database};

pub(crate) const UPDATE_TOOL: &str = "privacy_update";
const ELSEWHERE: &str = "only mode, categories.<id>.action, onGuardFailure and custom rule changes (addRule, setRuleEnabled, removeRule) can be made from chat; change this on the Privacy page";
const NO_OFF: &str =
    "turning the firewall off is not possible from chat; change this on the Privacy page";
const BAD_STORED: &str = "saved privacy settings are invalid, save them on the Privacy page";

#[derive(Debug, PartialEq)]
pub(crate) enum UpdateError {
    /// Not allowed from chat, or not a valid setting.
    Rejected(&'static str),
    /// A new rule did not behave as its samples say.
    SampleMiss {
        id: String,
        samples: Vec<SampleResult>,
    },
    /// The settings are no longer the ones the user saw.
    Conflict,
    Unavailable,
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected(why) => f.write_str(why),
            Self::SampleMiss { id, samples } => write!(
                f,
                "rule '{id}' failed its sample test, nothing was proposed: {}",
                json!(samples)
            ),
            Self::Conflict => f.write_str("settings changed, ask again"),
            Self::Unavailable => f.write_str("privacy settings are unavailable"),
        }
    }
}

/// One field of the diff the user is asked to approve.
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Change {
    pub(crate) field: String,
    pub(crate) before: String,
    pub(crate) after: String,
    pub(crate) weakens: bool,
    /// Set for a custom rule change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) rule: Option<RuleDetail>,
}

pub(crate) struct Proposal {
    pub(crate) patch: Value,
    pub(crate) base_hash: String,
    pub(crate) changes: Vec<Change>,
}

fn require_string(value: &Value) -> Result<&str, UpdateError> {
    value
        .as_str()
        .ok_or(UpdateError::Rejected("expected a string value"))
}

fn check_categories(value: &Value) -> Result<(), UpdateError> {
    let categories = value
        .as_object()
        .ok_or(UpdateError::Rejected("categories must be an object"))?;
    for entry in categories.values() {
        let fields = entry
            .as_object()
            .ok_or(UpdateError::Rejected("a category must be an object"))?;
        if fields.keys().any(|key| key != "action") {
            return Err(UpdateError::Rejected(ELSEWHERE));
        }
        require_string(fields.get("action").unwrap_or(&Value::Null))?;
    }
    Ok(())
}

/// The tool arguments, when they touch whitelisted fields only.
fn parse_patch(args_json: &str) -> Result<Value, UpdateError> {
    let Ok(Value::Object(args)) = serde_json::from_str(args_json) else {
        return Err(UpdateError::Rejected("arguments must be a JSON object"));
    };
    for (key, value) in &args {
        match key.as_str() {
            "mode" if require_string(value)? == "off" => {
                return Err(UpdateError::Rejected(NO_OFF));
            }
            "mode" => {}
            "onGuardFailure" => {
                require_string(value)?;
            }
            "categories" => check_categories(value)?,
            // Checked when the operations are made: see `chat_update_rules`.
            key if OP_KEYS.contains(&key) => {}
            _ => return Err(UpdateError::Rejected(ELSEWHERE)),
        }
    }
    Ok(Value::Object(args))
}

/// `base` with the patch applied, without the rule operations. Categories keep the form they are stored in.
fn merge(base: &Value, patch: &Value) -> Value {
    let mut merged = base.clone();
    for key in ["mode", "onGuardFailure"] {
        if let Some(value) = patch.get(key) {
            merged[key] = value.clone();
        }
    }
    if let Some(categories) = patch.get("categories").and_then(Value::as_object) {
        if merged["categories"].is_null() {
            merged["categories"] = Value::Object(Map::new());
        }
        if let Some(stored) = merged["categories"].as_object_mut() {
            for (id, entry) in categories {
                stored.insert(id.clone(), entry["action"].clone());
            }
        }
    }
    merged
}

fn parse_policy(value: &Value) -> Result<PrivacyPolicy, UpdateError> {
    PrivacyPolicy::from_value_checked(value).map_err(|error| UpdateError::Rejected(error.reason))
}

/// off < log_only < redact < block.
fn strength(level: &str) -> u8 {
    match level {
        "log_only" => 1,
        "redact" => 2,
        "block" => 3,
        _ => 0,
    }
}

fn level_change(field: String, before: &str, after: &str) -> Change {
    Change {
        field,
        before: before.to_owned(),
        after: after.to_owned(),
        weakens: strength(after) < strength(before),
        rule: None,
    }
}

/// The stored action of a category, else the mode it follows. Unlike `action_for`, this
/// also shows a stored action that has no effect while the mode is off.
fn configured(policy: &PrivacyPolicy, category: Category) -> &'static str {
    policy
        .categories
        .get(&category)
        .map_or(policy.mode.as_str(), |action| action.as_str())
}

fn diff(before: &PrivacyPolicy, after: &PrivacyPolicy) -> Vec<Change> {
    let mut changes = vec![level_change(
        "mode".to_owned(),
        before.mode.as_str(),
        after.mode.as_str(),
    )];
    for category in PrivacyPolicy::default().categories.into_keys() {
        let field = format!("categories.{}.action", category.as_str());
        changes.push(level_change(
            field,
            configured(before, category),
            configured(after, category),
        ));
    }
    changes.push(Change {
        field: "onGuardFailure".to_owned(),
        before: before.on_guard_failure.as_str().to_owned(),
        after: after.on_guard_failure.as_str().to_owned(),
        weakens: before.on_guard_failure == GuardFailure::FailClosed
            && after.on_guard_failure == GuardFailure::FailOpen,
        rule: None,
    });
    changes.retain(|change| change.before != change.after);
    changes
}

/// The new `privacyFirewall` value and its diff. `current` is the stored value.
fn change_of(current: Option<&Value>, patch: &Value) -> Result<(Value, Vec<Change>), UpdateError> {
    let base = current
        .cloned()
        .unwrap_or_else(|| PrivacyPolicy::default().to_value());
    let before = parse_policy(&base).map_err(|_| UpdateError::Rejected(BAD_STORED))?;
    let mut merged = merge(&base, patch);
    let edits = edit_rules(&mut merged, patch)?;
    let after = parse_policy(&merged)?;
    let mut changes = diff(&before, &after);
    for edit in edits {
        changes.push(rule_change(edit, &after)?);
    }
    changes.sort_by(|a, b| a.field.cmp(&b.field));
    Ok((merged, changes))
}

/// Identifies the stored value. Object keys are sorted, so equal values hash the same.
fn firewall_hash(current: Option<&Value>) -> String {
    let encoded = json!(current).to_string();
    to_hex(ring::digest::digest(&ring::digest::SHA256, encoded.as_bytes()).as_ref())
}

fn build_proposal(current: Option<&Value>, args_json: &str) -> Result<Proposal, UpdateError> {
    let patch = parse_patch(args_json)?;
    let (_, changes) = change_of(current, &patch)?;
    if changes.is_empty() {
        return Err(UpdateError::Rejected("these settings are already in place"));
    }
    Ok(Proposal {
        patch,
        base_hash: firewall_hash(current),
        changes,
    })
}

/// Validates the tool arguments against the stored settings. Never writes.
pub(crate) async fn propose(db: &Database, args_json: &str) -> Result<Proposal, UpdateError> {
    let settings = db
        .get_settings_projected()
        .await
        .map_err(|_| UpdateError::Unavailable)?;
    build_proposal(settings.get(SETTINGS_KEY), args_json)
}

/// The value to store for an allowed patch, only if `current` still matches `base_hash`.
pub(crate) fn apply(
    current: Option<&Value>,
    base_hash: &str,
    patch: &Value,
) -> Result<(Value, Vec<Change>), UpdateError> {
    if firewall_hash(current) != base_hash {
        return Err(UpdateError::Conflict);
    }
    change_of(current, patch)
}
