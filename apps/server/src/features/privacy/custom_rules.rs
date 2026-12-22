//! Custom detection rules stored in the privacy policy.
//!
//! A rule is `{id, keywords[], regex, category, enabled}`. A keyword scan (Aho-Corasick) runs
//! first, and a rule's regex only runs on a text that holds one of its keywords. Errors name
//! the rule id and a fixed reason, never the keyword or regex text.

use std::ops::Range;
use std::sync::Arc;

use aho_corasick::AhoCorasick;
use regex::{Regex, RegexBuilder};
use serde_json::{Map, Value};

use super::pii::TextHit;
use super::types::Category;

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
}

impl RuleError {
    fn new(rule_id: Option<&str>, reason: &'static str) -> Self {
        Self {
            rule_id: rule_id.map(str::to_owned),
            reason,
        }
    }

    /// Short text for logs and API errors.
    pub fn message(&self) -> String {
        match &self.rule_id {
            Some(id) => format!("custom rule '{id}': {}", self.reason),
            None => format!("custom rules: {}", self.reason),
        }
    }
}

fn valid_slug(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_ID_BYTES
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
}

/// Compiles a rule regex with the size limits. ASCII mode first; a pattern that needs
/// Unicode (for example `.`) is compiled in Unicode mode, still under the size limits.
fn compile_regex(pattern: &str) -> Option<Regex> {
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

fn category_from(text: &str) -> Option<Category> {
    [
        Category::Email,
        Category::Phone,
        Category::Nik,
        Category::Card,
        Category::Ip,
        Category::Credential,
        Category::Secret,
    ]
    .into_iter()
    .find(|c| c.as_str() == text)
}

/// Strict parse and validation of one rule object.
pub fn parse_rule(value: &Value) -> Result<CustomRuleSpec, RuleError> {
    let object = value
        .as_object()
        .ok_or_else(|| RuleError::new(None, "rule must be an object"))?;
    let id = match object.get("id") {
        Some(Value::String(id)) if valid_slug(id) => id.as_str(),
        Some(Value::String(_)) => {
            return Err(RuleError::new(
                None,
                "id must be a slug of lowercase letters, digits, '-' or '_' (max 40)",
            ));
        }
        _ => return Err(RuleError::new(None, "id is required")),
    };
    let fail = |reason| RuleError::new(Some(id), reason);
    if object.keys().any(|k| {
        !matches!(
            k.as_str(),
            "id" | "keywords" | "regex" | "category" | "enabled"
        )
    }) {
        return Err(fail("unknown field"));
    }
    let Some(Value::Array(raw_keywords)) = object.get("keywords") else {
        return Err(fail("keywords must be a list"));
    };
    if raw_keywords.is_empty() || raw_keywords.len() > MAX_KEYWORDS {
        return Err(fail("keywords must hold 1 to 20 entries"));
    }
    let mut keywords = Vec::with_capacity(raw_keywords.len());
    for keyword in raw_keywords {
        let Some(text) = keyword.as_str().map(str::trim) else {
            return Err(fail("keywords must be strings"));
        };
        if text.chars().count() < MIN_KEYWORD_CHARS || text.len() > MAX_KEYWORD_BYTES {
            return Err(fail("each keyword needs 3 to 100 characters"));
        }
        keywords.push(text.to_owned());
    }
    let regex = match object.get("regex") {
        Some(Value::String(pattern)) if !pattern.is_empty() && pattern.len() <= MAX_REGEX_BYTES => {
            pattern.clone()
        }
        _ => return Err(fail("regex must be 1 to 500 characters")),
    };
    if compile_regex(&regex).is_none() {
        return Err(fail("regex does not compile or is too large"));
    }
    let category = match object.get("category") {
        Some(Value::String(text)) => category_from(text).ok_or_else(|| fail("unknown category"))?,
        _ => return Err(fail("category is required")),
    };
    let enabled = match object.get("enabled") {
        None => true,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err(fail("enabled must be true or false")),
    };
    Ok(CustomRuleSpec {
        id: id.to_owned(),
        keywords,
        regex,
        category,
        enabled,
    })
}

/// Strict parse of the whole list: every rule valid, ids unique, at most 50 rules.
pub fn parse_rules(value: &Value) -> Result<Vec<CustomRuleSpec>, RuleError> {
    let Some(list) = value.as_array() else {
        return Err(RuleError::new(None, "customRules must be a list"));
    };
    if list.len() > MAX_RULES {
        return Err(RuleError::new(None, "at most 50 rules"));
    }
    let mut rules: Vec<CustomRuleSpec> = Vec::with_capacity(list.len());
    for item in list {
        let rule = parse_rule(item)?;
        if rules.iter().any(|r| r.id == rule.id) {
            return Err(RuleError::new(Some(&rule.id), "duplicate id"));
        }
        rules.push(rule);
    }
    Ok(rules)
}

/// Lenient parse for stored settings: a bad rule is skipped and reported, the rest is kept.
pub fn parse_rules_lenient(value: &Value) -> (Vec<CustomRuleSpec>, Vec<RuleError>) {
    let Some(list) = value.as_array() else {
        return (
            Vec::new(),
            vec![RuleError::new(None, "customRules must be a list")],
        );
    };
    let mut rules: Vec<CustomRuleSpec> = Vec::new();
    let mut skipped = Vec::new();
    for (index, item) in list.iter().enumerate() {
        if rules.len() >= MAX_RULES {
            skipped.push(RuleError::new(
                None,
                "more than 50 rules, extra rules skipped",
            ));
            break;
        }
        match parse_rule(item) {
            Ok(rule) if rules.iter().any(|r| r.id == rule.id) => {
                skipped.push(RuleError::new(Some(&rule.id), "duplicate id"));
            }
            Ok(rule) => rules.push(rule),
            Err(mut error) => {
                if error.rule_id.is_none() {
                    // The id is not usable, so name the position instead.
                    error.reason = "rule at this position is invalid";
                    error.rule_id = Some(format!("#{index}"));
                }
                skipped.push(error);
            }
        }
    }
    (rules, skipped)
}

pub fn rules_to_value(rules: &[CustomRuleSpec]) -> Value {
    Value::Array(
        rules
            .iter()
            .map(|rule| {
                let mut object = Map::new();
                object.insert("id".into(), rule.id.clone().into());
                object.insert("keywords".into(), rule.keywords.clone().into());
                object.insert("regex".into(), rule.regex.clone().into());
                object.insert("category".into(), rule.category.as_str().into());
                object.insert("enabled".into(), rule.enabled.into());
                Value::Object(object)
            })
            .collect(),
    )
}

struct CompiledRule {
    rule_id: Arc<str>,
    category: Category,
    regex: Regex,
}

/// Compiled enabled rules with one keyword automaton for all of them.
#[derive(Default)]
pub struct CompiledRules {
    keywords: Option<AhoCorasick>,
    /// Keyword pattern index to the rule index.
    owner: Vec<usize>,
    rules: Vec<CompiledRule>,
}

impl CompiledRules {
    /// Compiles the enabled rules. A rule that fails to compile is left out.
    pub fn build(specs: &[CustomRuleSpec]) -> Self {
        let mut compiled = Self::default();
        let mut patterns: Vec<&str> = Vec::new();
        for spec in specs.iter().filter(|s| s.enabled) {
            let Some(regex) = compile_regex(&spec.regex) else {
                continue;
            };
            let index = compiled.rules.len();
            compiled.rules.push(CompiledRule {
                rule_id: format!("{RULE_ID_PREFIX}{}", spec.id).into(),
                category: spec.category,
                regex,
            });
            for keyword in &spec.keywords {
                patterns.push(keyword);
                compiled.owner.push(index);
            }
        }
        if !patterns.is_empty() {
            compiled.keywords = aho_corasick::AhoCorasickBuilder::new()
                .ascii_case_insensitive(true)
                .build(&patterns)
                .ok();
            if compiled.keywords.is_none() {
                compiled.rules.clear();
            }
        }
        compiled
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Hits of every rule whose keyword is in the text, in no fixed order.
    pub fn scan_text(&self, text: &str) -> Vec<TextHit> {
        let Some(keywords) = &self.keywords else {
            return Vec::new();
        };
        let mut seen = vec![false; self.rules.len()];
        for found in keywords.find_overlapping_iter(text) {
            seen[self.owner[found.pattern().as_usize()]] = true;
        }
        let mut hits = Vec::new();
        for (rule, _) in self.rules.iter().zip(&seen).filter(|(_, hit)| **hit) {
            for m in rule.regex.find_iter(text) {
                let range: Range<usize> = m.range();
                if range.is_empty() {
                    continue;
                }
                hits.push(TextHit {
                    category: rule.category,
                    rule_id: rule.rule_id.clone(),
                    range,
                });
            }
        }
        hits
    }
}
