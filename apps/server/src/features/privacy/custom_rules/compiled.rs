//! Compiled enabled rules and the text scan.

use std::ops::Range;
use std::sync::Arc;

use aho_corasick::AhoCorasick;
use regex::Regex;

use super::super::pii::TextHit;
use super::super::types::Category;
use super::{CustomRuleSpec, RULE_ID_PREFIX, compile_regex};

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
