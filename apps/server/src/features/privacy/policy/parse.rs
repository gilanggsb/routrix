//! Reading and writing the `privacyFirewall` JSON value.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::super::custom_rules::{self, RuleError};
use super::super::rule_controls::{self, RuleControls};
use super::super::types::Category;
use super::{
    ALL_CATEGORIES, Action, GuardFailure, Mode, PrivacyPolicy, SETTINGS_KEY, parse_category,
};

const OWN_FIELDS: [&str; 4] = ["mode", "categories", "customRules", "onGuardFailure"];
/// Keys of removed features that stored settings and backups still carry. Any value is
/// accepted and ignored, and `to_value` never writes them: rejecting one would make the
/// gateway reject every request.
const IGNORED_FIELDS: [&str; 1] = ["ner"];

fn shape(reason: &'static str) -> RuleError {
    RuleError {
        rule_id: None,
        reason,
        field: None,
    }
}

impl PrivacyPolicy {
    /// Strict parse of the `privacyFirewall` value. `Err` means the shape is invalid.
    #[allow(clippy::result_unit_err)]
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
    #[allow(clippy::result_unit_err)]
    pub fn from_value_lenient(value: &Value) -> Result<(Self, Vec<RuleError>), ()> {
        Self::parse(value, true).map_err(|_| ())
    }

    fn parse(value: &Value, lenient: bool) -> Result<(Self, Vec<RuleError>), RuleError> {
        let object = value
            .as_object()
            .ok_or_else(|| shape("privacyFirewall must be an object"))?;
        let known = |k: &str| {
            OWN_FIELDS.contains(&k)
                || IGNORED_FIELDS.contains(&k)
                || rule_controls::FIELDS.contains(&k)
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
            categories: parse_categories(object.get("categories"))?,
            custom_rules: Vec::new(),
            controls: RuleControls::parse(object)?,
            on_guard_failure: parse_guard_failure(object.get("onGuardFailure"))?,
        };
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
                self.categories
                    .get(&c)
                    .map(|a| (c.as_str().to_owned(), Value::String(a.as_str().to_owned())))
            })
            .collect();
        let mut value = serde_json::json!({
            "mode": self.mode.as_str(),
            "categories": categories,
            "customRules": custom_rules::rules_to_value(&self.custom_rules),
            "onGuardFailure": self.on_guard_failure.as_str(),
        });
        if let Some(object) = value.as_object_mut() {
            object.extend(self.controls.to_value());
        }
        value
    }

    /// Reads the policy from a settings object. A missing key gives the default.
    /// A present but invalid value returns `Err`.
    #[allow(clippy::result_unit_err)]
    pub fn from_settings(settings: &Value) -> Result<Self, ()> {
        match settings.get(SETTINGS_KEY) {
            None => Ok(Self::default()),
            Some(value) => Self::from_value(value),
        }
    }

    /// Like `from_settings`, but an invalid custom rule is skipped and returned.
    #[allow(clippy::result_unit_err)]
    pub fn from_settings_lenient(settings: &Value) -> Result<(Self, Vec<RuleError>), ()> {
        match settings.get(SETTINGS_KEY) {
            None => Ok((Self::default(), Vec::new())),
            Some(value) => Self::from_value_lenient(value),
        }
    }
}

fn parse_categories(value: Option<&Value>) -> Result<HashMap<Category, Action>, RuleError> {
    let mut categories = HashMap::new();
    match value {
        None | Some(Value::Null) => {}
        Some(Value::Object(map)) => {
            for (key, action) in map {
                let category = parse_category(key).ok_or_else(|| shape("unknown category"))?;
                let action = action
                    .as_str()
                    .and_then(Action::parse)
                    .ok_or_else(|| shape("unknown action"))?;
                categories.insert(category, action);
            }
        }
        Some(_) => return Err(shape("categories must be an object")),
    }
    Ok(categories)
}

/// A missing or null value is the default `fail_closed`.
fn parse_guard_failure(value: Option<&Value>) -> Result<GuardFailure, RuleError> {
    match value {
        None | Some(Value::Null) => Ok(GuardFailure::default()),
        Some(Value::String(text)) => GuardFailure::parse(text)
            .ok_or_else(|| RuleError::field("onGuardFailure", "unknown value")),
        Some(_) => Err(RuleError::field("onGuardFailure", "unknown value")),
    }
}
