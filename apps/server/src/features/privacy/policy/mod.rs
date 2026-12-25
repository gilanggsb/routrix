//! The privacy policy: types and decisions here, JSON in `parse`, PATCH check in `validate`.

use std::collections::HashMap;

use super::custom_rules::CustomRuleSpec;
use super::ner::config::NerConfig;
use super::rule_controls::RuleControls;
use super::types::Category;

mod parse;
mod validate;

pub use validate::{validate_settings_patch, validate_settings_patch_detail};

/// Settings JSON key that holds the global policy.
pub const SETTINGS_KEY: &str = "privacyFirewall";

const ALL_CATEGORIES: [Category; 9] = [
    Category::Email,
    Category::Phone,
    Category::Nik,
    Category::Card,
    Category::Ip,
    Category::Person,
    Category::Address,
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

/// What to do when a runtime guard fails (the rescan finds leftovers, the round trip
/// does not match). It never applies to a policy that cannot be loaded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GuardFailure {
    /// Reject the request.
    #[default]
    FailClosed,
    /// Send the original request and log a warning.
    FailOpen,
}

impl GuardFailure {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FailClosed => "fail_closed",
            Self::FailOpen => "fail_open",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "fail_closed" => Some(Self::FailClosed),
            "fail_open" => Some(Self::FailOpen),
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
    pub on_guard_failure: GuardFailure,
    /// Optional name and address detection. Global only: a key override cannot change it.
    pub ner: NerConfig,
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
            on_guard_failure: GuardFailure::default(),
            ner: NerConfig::default(),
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
}
