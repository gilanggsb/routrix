//! Strict and lenient parse of stored rules, and the way back to JSON.

use serde_json::{Map, Value};

use super::super::types::Category;
use super::{
    CustomRuleSpec, MAX_ID_BYTES, MAX_KEYWORD_BYTES, MAX_KEYWORDS, MAX_REGEX_BYTES, MAX_RULES,
    MIN_KEYWORD_CHARS, RuleError, compile_regex,
};

fn valid_slug(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_ID_BYTES
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
}

fn category_from(text: &str) -> Option<Category> {
    [
        Category::Email,
        Category::Phone,
        Category::Nik,
        Category::Card,
        Category::Ip,
        Category::Person,
        Category::Address,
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
    let id = parse_id(object)?;
    let fail = |reason| RuleError::new(Some(id), reason);
    if object.keys().any(|k| {
        !matches!(
            k.as_str(),
            "id" | "keywords" | "regex" | "category" | "enabled"
        )
    }) {
        return Err(fail("unknown field"));
    }
    let keywords = parse_keywords(object).map_err(fail)?;
    let regex = parse_regex(object).map_err(fail)?;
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

fn parse_id(object: &Map<String, Value>) -> Result<&str, RuleError> {
    match object.get("id") {
        Some(Value::String(id)) if valid_slug(id) => Ok(id.as_str()),
        Some(Value::String(_)) => Err(RuleError::new(
            None,
            "id must be a slug of lowercase letters, digits, '-' or '_' (max 40)",
        )),
        _ => Err(RuleError::new(None, "id is required")),
    }
}

fn parse_keywords(object: &Map<String, Value>) -> Result<Vec<String>, &'static str> {
    let Some(Value::Array(raw_keywords)) = object.get("keywords") else {
        return Err("keywords must be a list");
    };
    if raw_keywords.is_empty() || raw_keywords.len() > MAX_KEYWORDS {
        return Err("keywords must hold 1 to 20 entries");
    }
    let mut keywords = Vec::with_capacity(raw_keywords.len());
    for keyword in raw_keywords {
        let Some(text) = keyword.as_str().map(str::trim) else {
            return Err("keywords must be strings");
        };
        if text.chars().count() < MIN_KEYWORD_CHARS || text.len() > MAX_KEYWORD_BYTES {
            return Err("each keyword needs 3 to 100 characters");
        }
        keywords.push(text.to_owned());
    }
    Ok(keywords)
}

fn parse_regex(object: &Map<String, Value>) -> Result<String, &'static str> {
    let regex = match object.get("regex") {
        Some(Value::String(pattern)) if !pattern.is_empty() && pattern.len() <= MAX_REGEX_BYTES => {
            pattern.clone()
        }
        _ => return Err("regex must be 1 to 500 characters"),
    };
    if compile_regex(&regex).is_none() {
        return Err("regex does not compile or is too large");
    }
    Ok(regex)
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
