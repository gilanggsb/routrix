use std::collections::HashMap;

use serde_json::{Map, Value};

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
    fn parse(text: &str) -> Option<Self> {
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
}

impl Default for PrivacyPolicy {
    fn default() -> Self {
        Self {
            mode: Mode::LogOnly,
            categories: ALL_CATEGORIES
                .into_iter()
                .map(|c| (c, Action::LogOnly))
                .collect(),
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

    /// Action for one finding. Same as `action_for`, except heuristic hits never block: a
    /// guess is redacted, not rejected.
    pub fn action_for_finding(&self, finding: &super::types::Finding) -> Option<Action> {
        let action = self.action_for(finding.category)?;
        if action == Action::Block && finding.rule_id == super::heuristic::RULE_ID {
            return Some(Action::Redact);
        }
        Some(action)
    }

    /// Strict parse of the `privacyFirewall` value. `Err` means the shape is invalid.
    pub fn from_value(value: &Value) -> Result<Self, ()> {
        let object = value.as_object().ok_or(())?;
        if object.keys().any(|k| k != "mode" && k != "categories") {
            return Err(());
        }
        let mode = match object.get("mode") {
            Some(Value::String(text)) => Mode::parse(text).ok_or(())?,
            _ => return Err(()),
        };
        // Start empty: a category the stored value leaves out follows `mode`.
        let mut policy = Self {
            mode,
            categories: HashMap::new(),
        };
        match object.get("categories") {
            None | Some(Value::Null) => {}
            Some(Value::Object(map)) => {
                for (key, action) in map {
                    let category = parse_category(key).ok_or(())?;
                    let action = action.as_str().and_then(Action::parse).ok_or(())?;
                    policy.categories.insert(category, action);
                }
            }
            Some(_) => return Err(()),
        }
        Ok(policy)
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
        serde_json::json!({"mode": self.mode.as_str(), "categories": categories})
    }

    /// Reads the policy from a settings object. A missing key gives the default.
    /// A present but invalid value returns `Err`.
    pub fn from_settings(settings: &Value) -> Result<Self, ()> {
        match settings.get(SETTINGS_KEY) {
            None => Ok(Self::default()),
            Some(value) => Self::from_value(value),
        }
    }
}

/// Rejects a settings PATCH whose `privacyFirewall` has the wrong shape.
pub fn validate_settings_patch(patch: &Map<String, Value>) -> Result<(), DbError> {
    match patch.get(SETTINGS_KEY) {
        None => Ok(()),
        Some(value) => PrivacyPolicy::from_value(value)
            .map(|_| ())
            .map_err(|_| DbError::InvalidInput),
    }
}
