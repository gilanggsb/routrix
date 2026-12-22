use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::super::known::SecretString;
use super::super::policy::{Action, PrivacyPolicy};
use super::super::types::{Category, FieldPath, Finding};
use super::super::walk::walk_request;
use super::map::{RedactionMap, placeholder_regex};
use crate::translate::NormalizedChatRequest;

/// A region to replace: one finding, or several overlapping findings merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Span {
    range: Range<usize>,
    /// Category of the longest finding in the region.
    category: Category,
}

/// Findings to redact, grouped by field, with overlaps already merged.
pub(super) fn spans_by_field(
    findings: &[Finding],
    policy: &PrivacyPolicy,
) -> HashMap<FieldPath, Vec<Span>> {
    let mut grouped: HashMap<FieldPath, Vec<(Range<usize>, Category)>> = HashMap::new();
    for finding in findings {
        if policy.action_for_finding(finding) == Some(Action::Redact) {
            grouped
                .entry(finding.field.clone())
                .or_default()
                .push((finding.range.clone(), finding.category));
        }
    }
    grouped
        .into_iter()
        .map(|(field, hits)| (field, merge_overlaps(hits)))
        .collect()
}

/// Merges overlapping ranges into their union, so no fragment of a value stays in the
/// text. The category is the one of the longest finding. Ties are broken the same way
/// whatever the input order: the earliest start wins, then the lowest `Category` order.
/// Ranges that only touch (end == start) stay separate.
fn merge_overlaps(mut hits: Vec<(Range<usize>, Category)>) -> Vec<Span> {
    hits.sort_by_key(|(range, category)| (range.start, std::cmp::Reverse(range.end), *category));
    let mut spans: Vec<Span> = Vec::new();
    let mut longest = 0usize;
    for (range, category) in hits {
        if let Some(last) = spans.last_mut()
            && range.start < last.range.end
        {
            last.range.end = last.range.end.max(range.end);
            if range.len() > longest {
                longest = range.len();
                last.category = category;
            }
            continue;
        }
        longest = range.len();
        spans.push(Span { range, category });
    }
    spans
}

/// `(type, number)` of placeholders the client already wrote in the request.
pub(super) fn literal_placeholders(req: &NormalizedChatRequest) -> HashSet<(String, u32)> {
    let mut used = HashSet::new();
    walk_request(req, &mut |_, text| {
        for caps in placeholder_regex().captures_iter(text) {
            if let Ok(number) = caps[2].parse::<u32>() {
                used.insert((caps[1].to_owned(), number));
            }
        }
    });
    used
}

/// Hands out placeholders while the request is rewritten.
pub(super) struct MapBuilder {
    literal: HashSet<(String, u32)>,
    /// Last number given per type.
    counters: HashMap<&'static str, u32>,
    placeholder_of: HashMap<(Category, SecretString), String>,
    map: RedactionMap,
}

impl MapBuilder {
    pub(super) fn new(literal: HashSet<(String, u32)>) -> Self {
        Self {
            literal,
            counters: HashMap::new(),
            placeholder_of: HashMap::new(),
            map: RedactionMap::default(),
        }
    }

    /// Rewrites one text. `spans` are sorted, non-overlapping byte ranges. A span that is
    /// out of bounds or not on a char boundary is left untouched. Returns `None` when no
    /// span was applied, so the caller can tell the text did not change.
    pub(super) fn redact_text(&mut self, text: &str, spans: &[Span]) -> Option<String> {
        let mut applied = false;
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0usize;
        for span in spans {
            let Range { start, end } = span.range;
            let valid = cursor <= start
                && start < end
                && end <= text.len()
                && text.is_char_boundary(start)
                && text.is_char_boundary(end);
            if !valid {
                continue;
            }
            out.push_str(&text[cursor..start]);
            out.push_str(&self.placeholder_for(span.category, &text[start..end]));
            self.map.redacted += 1;
            applied = true;
            cursor = end;
        }
        out.push_str(&text[cursor..]);
        applied.then_some(out)
    }

    fn placeholder_for(&mut self, category: Category, value: &str) -> String {
        let key = (category, SecretString(value.to_owned()));
        if let Some(existing) = self.placeholder_of.get(&key) {
            return existing.clone();
        }
        let placeholder = self.new_placeholder(category, value);
        self.map
            .values
            .insert(placeholder.clone(), SecretString(value.to_owned()));
        self.placeholder_of.insert(key, placeholder.clone());
        placeholder
    }

    fn new_placeholder(&mut self, category: Category, value: &str) -> String {
        let kind = category.placeholder_type();
        let counter = self.counters.entry(kind).or_insert(0);
        loop {
            *counter += 1;
            // Skip numbers the client already wrote literally.
            if !self.literal.contains(&(kind.to_owned(), *counter)) {
                break;
            }
        }
        match last_four_digits(category, value) {
            Some(tail) => format!("<RTX_{kind}_{counter}_{tail}>"),
            None => format!("<RTX_{kind}_{counter}>"),
        }
    }

    pub(super) fn finish(self) -> RedactionMap {
        self.map
    }
}

/// NIK and card placeholders show the last 4 digits, so the user and the model can tell
/// values apart. Other categories, and values with fewer than 4 digits, show nothing.
fn last_four_digits(category: Category, value: &str) -> Option<String> {
    if !matches!(category, Category::Nik | Category::Card) {
        return None;
    }
    let digits: Vec<char> = value.chars().filter(char::is_ascii_digit).collect();
    let tail = digits.get(digits.len().checked_sub(4)?..)?;
    Some(tail.iter().collect())
}
