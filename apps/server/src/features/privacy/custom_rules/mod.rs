//! Custom detection rules stored in the privacy policy.
//!
//! A rule is `{id, keywords[], regex, category, enabled}`. A keyword scan (Aho-Corasick) runs
//! first, and a rule's regex only runs on a text that holds one of its keywords. Errors name
//! the rule id and a fixed reason, never the keyword or regex text.

use regex::{Regex, RegexBuilder};

use super::types::Category;

mod compiled;
mod parse;

pub use compiled::CompiledRules;
pub use parse::{parse_rule, parse_rules, parse_rules_lenient, rules_to_value};

pub const MAX_RULES: usize = 50;
pub const MAX_KEYWORDS: usize = 20;
pub const MIN_KEYWORD_CHARS: usize = 3;
const MAX_KEYWORD_BYTES: usize = 100;
const MAX_REGEX_BYTES: usize = 500;
const MAX_ID_BYTES: usize = 40;
const REGEX_SIZE_LIMIT: usize = 1 << 20;
const REGEX_DFA_SIZE_LIMIT: usize = 4 << 20;
/// Prefix of the rule id on a finding, so a custom hit is told apart from a built-in one.
pub const RULE_ID_PREFIX: &str = "custom-";

/// One rule as stored in the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomRuleSpec {
    pub id: String,
    pub keywords: Vec<String>,
    pub regex: String,
    pub category: Category,
    pub enabled: bool,
}

/// Why a rule or the rule list is invalid. `reason` is a fixed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleError {
    /// Rule id when it is known and safe to show.
    pub rule_id: Option<String>,
    pub reason: &'static str,
    /// Policy field that is invalid, set for errors outside the custom rules.
    pub field: Option<&'static str>,
}

impl RuleError {
    fn new(rule_id: Option<&str>, reason: &'static str) -> Self {
        Self {
            rule_id: rule_id.map(str::to_owned),
            reason,
            field: None,
        }
    }

    /// An invalid policy field (for example `allowlist.regex`) with a fixed reason.
    pub fn field(field: &'static str, reason: &'static str) -> Self {
        Self {
            rule_id: None,
            reason,
            field: Some(field),
        }
    }

    /// Short text for logs and API errors.
    pub fn message(&self) -> String {
        match (&self.rule_id, self.field) {
            (Some(id), _) => format!("custom rule '{id}': {}", self.reason),
            (None, Some(field)) => format!("{field}: {}", self.reason),
            (None, None) => format!("custom rules: {}", self.reason),
        }
    }
}

/// Compiles a rule regex with the size limits. ASCII mode first; a pattern that needs
/// Unicode (for example `.`) is compiled in Unicode mode, still under the size limits.
pub(crate) fn compile_regex(pattern: &str) -> Option<Regex> {
    let build = |unicode: bool| {
        RegexBuilder::new(pattern)
            .unicode(unicode)
            .size_limit(REGEX_SIZE_LIMIT)
            .dfa_size_limit(REGEX_DFA_SIZE_LIMIT)
            .build()
            .ok()
    };
    build(false).or_else(|| build(true))
}
