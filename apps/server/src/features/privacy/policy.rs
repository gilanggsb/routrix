use std::collections::HashMap;

use serde_json::{Map, Value};

use super::custom_rules::{self, CustomRuleSpec, RuleError};
use super::rule_controls::{self, RuleControls};
use super::types::Category;
use crate::shared::db_core::DbError;

/// Settings JSON key that holds the global policy.
pub const SETTINGS_KEY: &str = "privacyFirewall";

const ALL_CATEGORIES: [Category; 7] = [
    Category::Email,
    Category::Phone,
    Category::Nik,
    Category::Card,
    Category::Ip,
    Category::Credential,
    Category::Secret,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Off,
    LogOnly,
    Block,
    Redact,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::LogOnly => "log_only",
            Self::Block => "block",
            Self::Redact => "redact",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "off" => Some(Self::Off),
            "redact" => Some(Self::Redact),
            "log_only" => Some(Self::LogOnly),
            "block" => Some(Self::Block),
            _ => None,
        }
    }
}

/// What to do with a finding of one category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    LogOnly,
    Block,
    /// Replace the value with a placeholder before the request leaves Routrix.
    /// It does not block. It applies in every mode except `off`.
    Redact,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LogOnly => "log_only",
            Self::Block => "block",
            Self::Redact => "redact",
        }
    }

    pub(super) fn parse(text: &str) -> Option<Self> {
        match text {
            "log_only" => Some(Self::LogOnly),
            "block" => Some(Self::Block),
            "redact" => Some(Self::Redact),
            _ => None,
        }
    }
}

fn parse_category(text: &str) -> Option<Category> {
    ALL_CATEGORIES.into_iter().find(|c| c.as_str() == text)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyPolicy {
    pub mode: Mode,
    pub categories: HashMap<Category, Action>,
    pub custom_rules: Vec<CustomRuleSpec>,
    pub controls: RuleControls,
}

impl Default for PrivacyPolicy {
    fn default() -> Self {
        Self {
            mode: Mode::LogOnly,
            categories: ALL_CATEGORIES
                .into_iter()
                .map(|c| (c, Action::LogOnly))
                .collect(),
            custom_rules: Vec::new(),
            controls: RuleControls::default(),
        }
    }
}

impl PrivacyPolicy {
    /// Credentials block, personal data is redacted, IPs are logged.
    pub fn recommended() -> Self {
        let mut policy = Self::default();
        policy
            .categories
            .insert(Category::Credential, Action::Block);
        policy.categories.insert(Category::Secret, Action::Redact);
        for category in [
            Category::Nik,
            Category::Card,
            Category::Email,
            Category::Phone,
        ] {
            policy.categories.insert(category, Action::Redact);
        }
        policy
    }

    /// Action for one category. `None` means the firewall is off.
    /// A category missing from the map falls back to the mode.
    pub fn action_for(&self, category: Category) -> Option<Action> {
        match self.mode {
            Mode::Off => None,
            Mode::LogOnly | Mode::Block | Mode::Redact => Some(
                self.categories
                    .get(&category)
                    .copied()
                    .unwrap_or(match self.mode {
                        Mode::Block => Action::Block,
                        Mode::Redact => Action::Redact,
                        _ => Action::LogOnly,
                    }),
            ),
        }
    }

    /// Action for one finding. Same as `action_for`, except heuristic hits never block (a
    /// guess is redacted, not rejected) and a catalog rule that cannot run in full only
    /// reports.
    pub fn action_for_finding(&self, finding: &super::types::Finding) -> Option<Action> {
        let action = self.action_for(finding.category)?;
        if super::catalog::is_log_only(&finding.rule_id) {
            return Some(Action::LogOnly);
        }
        let action = self
            .controls
            .rule_action(&finding.rule_id)
            .unwrap_or(action);
        if action == Action::Block && &*finding.rule_id == super::heuristic::RULE_ID {
            return Some(Action::Redact);
        }
        Some(action)
    }

    /// Strict parse of the `privacyFirewall` value. `Err` means the shape is invalid.
    pub fn from_value(value: &Value) -> Result<Self, ()> {
        Self::parse(value, false)
            .map(|(policy, _)| policy)
            .map_err(|_| ())
    }

    /// Strict parse that says which custom rule is invalid. A shape error outside the
    /// custom rules has no rule id.
    pub fn from_value_checked(value: &Value) -> Result<Self, RuleError> {
        Self::parse(value, false).map(|(policy, _)| policy)
    }

    /// Parse for stored settings: an invalid custom rule is skipped and returned in the
    /// second part, and the rest of the policy is kept. Other shape errors are still `Err`.
    pub fn from_value_lenient(value: &Value) -> Result<(Self, Vec<RuleError>), ()> {
        Self::parse(value, true).map_err(|_| ())
    }

    fn parse(value: &Value, lenient: bool) -> Result<(Self, Vec<RuleError>), RuleError> {
        let shape = |reason| RuleError {
            rule_id: None,
            reason,
            field: None,
        };
        let object = value
            .as_object()
            .ok_or_else(|| shape("privacyFirewall must be an object"))?;
        let known = |k: &str| {
            ["mode", "categories", "customRules"].contains(&k) || rule_controls::FIELDS.contains(&k)
        };
        if object.keys().any(|k| !known(k)) {
            return Err(shape("unknown privacyFirewall field"));
        }
        let mode = match object.get("mode") {
            Some(Value::String(text)) => Mode::parse(text).ok_or_else(|| shape("unknown mode"))?,
            _ => return Err(shape("mode is required")),
        };
        // Start empty: a category the stored value leaves out follows `mode`.
        let mut policy = Self {
            mode,
            categories: HashMap::new(),
            custom_rules: Vec::new(),
            controls: RuleControls::parse(object)?,
        };
        match object.get("categories") {
            None | Some(Value::Null) => {}
            Some(Value::Object(map)) => {
                for (key, action) in map {
                    let category = parse_category(key).ok_or_else(|| shape("unknown category"))?;
                    let action = action
                        .as_str()
                        .and_then(Action::parse)
                        .ok_or_else(|| shape("unknown action"))?;
                    policy.categories.insert(category, action);
                }
            }
            Some(_) => return Err(shape("categories must be an object")),
        }
        let mut skipped = Vec::new();
        match object.get("customRules") {
            None | Some(Value::Null) => {}
            Some(rules) if lenient => {
                (policy.custom_rules, skipped) = custom_rules::parse_rules_lenient(rules);
            }
            Some(rules) => policy.custom_rules = custom_rules::parse_rules(rules)?,
        }
        Ok((policy, skipped))
    }

    pub fn to_value(&self) -> Value {
        let categories: Map<String, Value> = ALL_CATEGORIES
            .into_iter()
            .filter_map(|c| {
                self.categories.get(&c).map(|a| {
                    let text = match a {
                        Action::LogOnly => "log_only",
                        Action::Block => "block",
                        Action::Redact => "redact",
                    };
                    (c.as_str().to_owned(), Value::String(text.to_owned()))
                })
            })
            .collect();
        let mut value = serde_json::json!({
            "mode": self.mode.as_str(),
            "categories": categories,
            "customRules": custom_rules::rules_to_value(&self.custom_rules),
        });
        if let Some(object) = value.as_object_mut() {
            object.extend(self.controls.to_value());
        }
        value
    }

    /// Reads the policy from a settings object. A missing key gives the default.
    /// A present but invalid value returns `Err`.
    pub fn from_settings(settings: &Value) -> Result<Self, ()> {
        match settings.get(SETTINGS_KEY) {
            None => Ok(Self::default()),
            Some(value) => Self::from_value(value),
        }
    }

    /// Like `from_settings`, but an invalid custom rule is skipped and returned.
    pub fn from_settings_lenient(settings: &Value) -> Result<(Self, Vec<RuleError>), ()> {
        match settings.get(SETTINGS_KEY) {
            None => Ok((Self::default(), Vec::new())),
            Some(value) => Self::from_value_lenient(value),
        }
    }
}

/// Rejects a settings PATCH whose `privacyFirewall` has the wrong shape.
pub fn validate_settings_patch(patch: &Map<String, Value>) -> Result<(), DbError> {
    validate_settings_patch_detail(patch).map_err(|_| DbError::InvalidInput)
}

/// Same check, but the error says which custom rule is invalid (if one is).
pub fn validate_settings_patch_detail(patch: &Map<String, Value>) -> Result<(), RuleError> {
    match patch.get(SETTINGS_KEY) {
        None => Ok(()),
        Some(value) => PrivacyPolicy::from_value_checked(value).map(|_| ()),
    }
}
