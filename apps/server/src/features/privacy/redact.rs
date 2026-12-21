//! Reversible redaction. A detected value is replaced by a placeholder such as
//! `<RTX_EMAIL_1>` before the request leaves Routrix. The `RedactionMap` remembers the
//! original values so the response can be restored.
//!
//! Rules that keep this predictable:
//! - The same value (same category) always gets the same placeholder.
//! - Numbers follow first appearance (system, then messages in order), so the same
//!   conversation produces the same prompt text and provider prompt caching still hits.
//! - A number that already appears literally in the input is skipped, so a placeholder
//!   in the response can never be confused with text the client wrote.
//! - NIK and card placeholders end with the last 4 digits: `<RTX_CARD_1_4321>`.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use super::known::SecretString;
use super::policy::{Action, PrivacyPolicy};
use super::types::{Category, FieldPath, Finding};
use super::walk::{walk_request, walk_request_mut};
use crate::translate::NormalizedChatRequest;

/// Appended to `system` when anything was redacted. It names no concrete placeholder,
/// so it can never match a map entry.
pub const SYSTEM_HINT: &str = "Text shaped like <RTX_TYPE_n> is a placeholder for a private value. \
Copy it exactly as written and do not guess the value.";

/// Captures: 1 = type, 2 = number. The optional `_dddd` is the visible last 4 digits.
fn placeholder_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"<RTX_([A-Z]+)_([0-9]+)(?:_[0-9]{4})?>")
            .expect("static placeholder pattern must compile")
    })
}

/// Original values by placeholder. Values are zeroized when the map is dropped.
#[derive(Default)]
pub struct RedactionMap {
    values: HashMap<String, SecretString>,
    /// How many spans in the request were replaced (a repeated value counts each time).
    redacted: u32,
}

impl std::fmt::Debug for RedactionMap {
    // Never print values.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedactionMap")
            .field("placeholders", &self.values.len())
            .field("redacted", &self.redacted)
            .finish()
    }
}

/// Result of putting values back into a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub text: String,
    /// Placeholders replaced by their value.
    pub restored: u32,
    /// Placeholder-shaped text that is not in this request's map. It is left as is.
    pub unresolved: u32,
}

impl RedactionMap {
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Number of replaced spans in the request.
    pub fn redacted_count(&self) -> u32 {
        self.redacted
    }

    /// Restores into plain text: the raw value is inserted.
    pub fn restore_text(&self, text: &str) -> Restored {
        self.restore_with(text, placeholder_regex(), |value| value.to_owned())
    }

    /// Restores into the inside of a JSON string literal (no surrounding quotes), such as
    /// a tool call `arguments` text: the value is JSON-escaped when inserted. A placeholder
    /// whose `<` or `>` is written as `\u003c` / `\u003e` (some providers escape HTML
    /// characters) is restored too.
    pub fn restore_json_text(&self, text: &str) -> Restored {
        self.restore_with(text, json_placeholder_regex(), json_escape)
    }

    fn restore_with(&self, text: &str, regex: &Regex, render: impl Fn(&str) -> String) -> Restored {
        let mut out = String::with_capacity(text.len());
        let (mut restored, mut unresolved) = (0u32, 0u32);
        let mut cursor = 0usize;
        // One pass over the original text: an inserted value is never scanned again.
        for found in regex.find_iter(text) {
            out.push_str(&text[cursor..found.start()]);
            cursor = found.end();
            if starts_with_escaped_backslash(text, found.start()) {
                // `\\u003c...`: the backslash is itself escaped, so this is literal text.
                out.push_str(found.as_str());
                continue;
            }
            match self
                .values
                .get(canonical_placeholder(found.as_str()).as_ref())
            {
                Some(value) => {
                    out.push_str(&render(&value.0));
                    restored += 1;
                }
                None => {
                    out.push_str(found.as_str());
                    unresolved += 1;
                }
            }
        }
        out.push_str(&text[cursor..]);
        Restored {
            text: out,
            restored,
            unresolved,
        }
    }
}

/// Placeholders inside JSON text: `<` and `>` may be written as `\u003c` / `\u003e`
/// (any hex case, mixed with the plain character).
fn json_placeholder_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?:<|\\u003[cC])RTX_([A-Z]+)_([0-9]+)(?:_[0-9]{4})?(?:>|\\u003[eE])")
            .expect("static json placeholder pattern must compile")
    })
}

/// The map key of a matched placeholder: plain `<` and `>`.
fn canonical_placeholder(found: &str) -> std::borrow::Cow<'_, str> {
    if !found.contains('\\') {
        return std::borrow::Cow::Borrowed(found);
    }
    let lowered = found.replace("\\u003c", "<").replace("\\u003C", "<");
    std::borrow::Cow::Owned(lowered.replace("\\u003e", ">").replace("\\u003E", ">"))
}

/// True when the match begins with a `\` that an odd number of backslashes before it makes
/// part of an escaped backslash (`\\` + `u003c`), not the start of a `\u` escape.
fn starts_with_escaped_backslash(text: &str, start: usize) -> bool {
    if !text[start..].starts_with('\\') {
        return false;
    }
    let before = text.as_bytes()[..start]
        .iter()
        .rev()
        .take_while(|byte| **byte == b'\\')
        .count();
    before % 2 == 1
}

fn json_escape(value: &str) -> String {
    let quoted = serde_json::to_string(value).unwrap_or_default();
    quoted
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or_default()
        .to_owned()
}

/// Replaces every finding whose category the policy redacts, in place, and returns the
/// map needed to restore the response. Adds `SYSTEM_HINT` when anything was replaced.
/// `findings` must come from scanning this same request.
pub fn redact_request(
    req: &mut NormalizedChatRequest,
    findings: &[Finding],
    policy: &PrivacyPolicy,
) -> RedactionMap {
    let spans = spans_by_field(findings, policy);
    if spans.is_empty() {
        return RedactionMap::default();
    }
    let mut builder = MapBuilder::new(literal_placeholders(req));
    walk_request_mut(req, &mut |field, text| match spans.get(field) {
        Some(field_spans) => {
            // Report a change only when a span was really applied.
            match builder.redact_text(text, field_spans) {
                Some(redacted) => {
                    *text = redacted;
                    true
                }
                None => false,
            }
        }
        None => false,
    });
    let map = builder.finish();
    if !map.is_empty() {
        add_system_hint(req);
    }
    map
}

pub(super) fn add_system_hint(req: &mut NormalizedChatRequest) {
    match &mut req.system {
        Some(system) if system.contains(SYSTEM_HINT) => {}
        Some(system) if system.is_empty() => *system = SYSTEM_HINT.to_owned(),
        Some(system) => {
            system.push_str("\n\n");
            system.push_str(SYSTEM_HINT);
        }
        None => req.system = Some(SYSTEM_HINT.to_owned()),
    }
}

/// A region to replace: one finding, or several overlapping findings merged.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Span {
    range: Range<usize>,
    /// Category of the longest finding in the region.
    category: Category,
}

/// Findings to redact, grouped by field, with overlaps already merged.
fn spans_by_field(findings: &[Finding], policy: &PrivacyPolicy) -> HashMap<FieldPath, Vec<Span>> {
    let mut grouped: HashMap<FieldPath, Vec<(Range<usize>, Category)>> = HashMap::new();
    for finding in findings {
        if policy.action_for(finding.category) == Some(Action::Redact) {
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
fn literal_placeholders(req: &NormalizedChatRequest) -> HashSet<(String, u32)> {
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
struct MapBuilder {
    literal: HashSet<(String, u32)>,
    /// Last number given per type.
    counters: HashMap<&'static str, u32>,
    placeholder_of: HashMap<(Category, SecretString), String>,
    map: RedactionMap,
}

impl MapBuilder {
    fn new(literal: HashSet<(String, u32)>) -> Self {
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
    fn redact_text(&mut self, text: &str, spans: &[Span]) -> Option<String> {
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

    fn finish(self) -> RedactionMap {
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
