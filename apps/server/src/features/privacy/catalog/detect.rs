//! Catalog detector: keyword prefilter, lazy regex, filters, then findings.
//!
//! The finding range is the secret (value group), cut on UTF-8 character boundaries. Filters
//! can only drop a finding. A rule that cannot run its filter reports as log-only.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use aho_corasick::AhoCorasick;
use regex::bytes::Captures;

use super::expr::{Expr, FindingCtx};
use super::prepare::Prepared;
use super::token_ratio::Cl100k;
use super::{CatalogRule, catalog};
use crate::features::privacy::pii::TextHit;
use crate::features::privacy::types::Category;

/// Rule id of a catalog finding is this prefix plus the catalog id.
pub(crate) const RULE_ID_PREFIX: &str = "catalog-";
/// Most findings one text can produce, so a hostile text cannot grow memory without bound.
const MAX_HITS_PER_TEXT: usize = 4096;
/// Most bytes of line context given to a filter on each side of a match.
const LINE_CONTEXT_BYTES: usize = 2048;
/// Most bytes of text given to a filter as `fragment_raw` on each side of a match. The
/// catalog filters read at most 8192 bytes around a match.
const FRAGMENT_WINDOW_BYTES: usize = 16 * 1024;

struct Entry {
    rule: &'static CatalogRule,
    rule_id: Arc<str>,
    prepared: OnceLock<Prepared>,
}

struct Detector {
    keywords: Option<AhoCorasick>,
    /// Keyword pattern index to the entry index.
    owner: Vec<usize>,
    /// Entries without keywords run on every text.
    always: Vec<usize>,
    entries: Vec<Entry>,
    by_rule_id: HashMap<Arc<str>, usize>,
    global: Option<Expr>,
}

fn detector() -> &'static Detector {
    static DETECTOR: OnceLock<Detector> = OnceLock::new();
    DETECTOR.get_or_init(Detector::build)
}

/// Hits of every catalog rule in one text. Not sorted.
pub(crate) fn scan_text(text: &str) -> Vec<TextHit> {
    detector().scan(text)
}

/// `true` when the rule id belongs to a catalog rule that may only report.
pub(crate) fn is_log_only(rule_id: &str) -> bool {
    let d = detector();
    d.by_rule_id
        .get(rule_id)
        .is_some_and(|&i| d.prepared(i).log_only)
}

impl Detector {
    fn build() -> Self {
        let cat = catalog();
        let global = cat.global_filter_src().and_then(|s| Expr::parse(s).ok());
        let mut d = Self {
            keywords: None,
            owner: Vec::new(),
            always: Vec::new(),
            entries: Vec::new(),
            by_rule_id: HashMap::new(),
            global,
        };
        let mut patterns: Vec<&str> = Vec::new();
        for rule in cat.rules.iter().filter(|r| !r.regex_src.is_empty()) {
            let index = d.entries.len();
            let rule_id: Arc<str> = format!("{RULE_ID_PREFIX}{}", rule.id).into();
            d.by_rule_id.insert(rule_id.clone(), index);
            d.entries.push(Entry {
                rule,
                rule_id,
                prepared: OnceLock::new(),
            });
            if rule.keywords.is_empty() {
                d.always.push(index);
            }
            for keyword in rule.keywords.iter().filter(|k| !k.is_empty()) {
                patterns.push(keyword);
                d.owner.push(index);
            }
        }
        d.keywords = aho_corasick::AhoCorasickBuilder::new()
            .ascii_case_insensitive(true)
            .build(&patterns)
            .ok();
        d
    }

    fn prepared(&self, index: usize) -> &Prepared {
        let entry = &self.entries[index];
        entry
            .prepared
            .get_or_init(|| Prepared::build(entry.rule, self.global_supported()))
    }

    /// With no global filter the catalog still works, but nothing can be trusted to redact.
    fn global_supported(&self) -> bool {
        self.global.is_some() || catalog().global_filter_src().is_none()
    }

    fn scan(&self, text: &str) -> Vec<TextHit> {
        let mut seen = vec![false; self.entries.len()];
        for &index in &self.always {
            seen[index] = true;
        }
        if let Some(keywords) = &self.keywords {
            for found in keywords.find_overlapping_iter(text) {
                seen[self.owner[found.pattern().as_usize()]] = true;
            }
        }
        let mut hits = Vec::new();
        for index in (0..self.entries.len()).filter(|&i| seen[i]) {
            if hits.len() >= MAX_HITS_PER_TEXT {
                break;
            }
            self.scan_rule(index, text, &mut hits);
        }
        hits
    }

    fn scan_rule(&self, index: usize, text: &str, hits: &mut Vec<TextHit>) {
        let prepared = self.prepared(index);
        let Some(regex) = &prepared.regex else {
            return;
        };
        let entry = &self.entries[index];
        for caps in regex.captures_iter(text.as_bytes()) {
            if hits.len() >= MAX_HITS_PER_TEXT {
                return;
            }
            let Some(range) = secret_range(&caps, entry.rule.value_group, text) else {
                continue;
            };
            let with_fragment = self.needs_fragment(prepared);
            let ctx = finding_ctx(regex, &caps, &range, text, with_fragment);
            if self.dropped(prepared, &ctx) {
                continue;
            }
            hits.push(TextHit {
                category: Category::Secret,
                rule_id: entry.rule_id.clone(),
                range,
            });
        }
    }

    fn needs_fragment(&self, prepared: &Prepared) -> bool {
        let global = self.global.iter().any(Expr::needs_fragment);
        global || prepared.filter.iter().any(Expr::needs_fragment)
    }

    /// Global filter first, then the rule's own. `true` means the finding is dropped.
    fn dropped(&self, prepared: &Prepared, ctx: &FindingCtx) -> bool {
        let tokenizer = Cl100k;
        self.global.iter().any(|e| e.eval(ctx, &tokenizer))
            || prepared.filter.iter().any(|e| e.eval(ctx, &tokenizer))
    }
}

/// Byte range of the secret on char boundaries. Group 0 asks for the first non-empty
/// group (the whole match when the regex has none), like Gitleaks.
fn secret_range(caps: &Captures, value_group: usize, text: &str) -> Option<Range<usize>> {
    let m = if value_group > 0 {
        caps.get(value_group)?
    } else {
        (1..caps.len())
            .filter_map(|i| caps.get(i))
            .find(|m| !m.is_empty())
            .or_else(|| caps.get(0))?
    };
    if m.is_empty() {
        return None;
    }
    Some(widen(text, m.range()))
}

fn finding_ctx(
    regex: &regex::bytes::Regex,
    caps: &Captures,
    secret: &Range<usize>,
    text: &str,
    with_fragment: bool,
) -> FindingCtx {
    let whole = caps
        .get(0)
        .map_or(secret.clone(), |m| widen(text, m.range()));
    let line_start = line_edge(text, whole.start, false);
    let line_end = line_edge(text, whole.end, true);
    let mut captures = HashMap::new();
    for name in regex.capture_names().flatten() {
        if let Some(m) = caps.name(name) {
            captures.insert(name.to_string(), text[widen(text, m.range())].to_string());
        }
    }
    let mut ctx = FindingCtx {
        secret: text[secret.clone()].to_string(),
        matched: text[whole.clone()].to_string(),
        line: text[line_start..line_end].to_string(),
        captures,
        ..FindingCtx::default()
    };
    if with_fragment {
        set_fragment(
            &mut ctx,
            text,
            [whole.start, whole.end, line_start, line_end],
        );
    }
    ctx
}

/// Fills `fragment_raw` and the four offsets from `[match start, match end, line start,
/// line end]` (byte offsets in `text`). The fragment is a window of `text` on char
/// boundaries, and the offsets are character counts inside that window.
fn set_fragment(ctx: &mut FindingCtx, text: &str, at: [usize; 4]) {
    let from = at[0].saturating_sub(FRAGMENT_WINDOW_BYTES).min(at[2]);
    let to = (at[1] + FRAGMENT_WINDOW_BYTES).max(at[3]).min(text.len());
    let window = widen(text, from..to);
    let fragment = &text[window.clone()];
    let chars = |byte: usize| fragment[..byte - window.start].chars().count();
    ctx.match_start = chars(at[0]);
    ctx.match_end = chars(at[1]);
    ctx.line_start = chars(at[2]);
    ctx.line_end = chars(at[3]);
    ctx.fragment_raw = fragment.into();
}

/// Grows a byte range outward to the nearest char boundaries. A match that starts or ends
/// inside a multibyte character takes the whole character, so no byte of it is left behind.
pub(super) fn widen(text: &str, range: Range<usize>) -> Range<usize> {
    let mut start = range.start.min(text.len());
    let mut end = range.end.min(text.len());
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    while !text.is_char_boundary(end) {
        end += 1;
    }
    start..end
}

/// Start (`forward == false`) or end of the line around `at`, at most `LINE_CONTEXT_BYTES` away.
fn line_edge(text: &str, at: usize, forward: bool) -> usize {
    let bytes = text.as_bytes();
    let edge = if forward {
        let limit = (at + LINE_CONTEXT_BYTES).min(bytes.len());
        bytes[at..limit]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(limit, |p| at + p)
    } else {
        let limit = at.saturating_sub(LINE_CONTEXT_BYTES);
        bytes[limit..at]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(limit, |p| limit + p + 1)
    };
    widen(text, edge..edge).start
}
