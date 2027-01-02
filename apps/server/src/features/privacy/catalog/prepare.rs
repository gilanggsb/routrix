//! One catalog rule made ready to run: its regex and filter, compiled on first use.

use regex::bytes::{Regex, RegexBuilder};

use super::CatalogRule;
use super::expr::{Expr, REGEX_SIZE_LIMIT};

/// A rule's compiled parts. `log_only` is set when the rule cannot be trusted to redact:
/// a multi-part rule or its helper, or a filter outside the supported subset. Such a rule still reports,
/// but its findings never redact or block.
pub(super) struct Prepared {
    /// `None` when the rule has no regex (path-only) or the regex does not compile.
    pub regex: Option<Regex>,
    pub filter: Option<Expr>,
    /// The filter reads the text around a match. Fixed per rule, so it is worked out once.
    pub needs_fragment: bool,
    pub log_only: bool,
}

impl Prepared {
    pub(super) fn build(rule: &CatalogRule, global_supported: bool) -> Self {
        let regex = if rule.regex_src.is_empty() {
            None
        } else {
            // ASCII mode keeps the scan linear and lets a match start inside a character.
            RegexBuilder::new(&rule.regex_src)
                .unicode(false)
                .size_limit(REGEX_SIZE_LIMIT)
                .build()
                .ok()
        };
        let mut log_only = rule.has_components || rule.skip_report || !global_supported;
        let filter = match rule.filter_src.as_deref() {
            None => None,
            Some(src) => match Expr::parse(src) {
                Ok(expr) => Some(expr),
                Err(_) => {
                    log_only = true;
                    None
                }
            },
        };
        Self {
            regex,
            needs_fragment: filter.as_ref().is_some_and(Expr::needs_fragment),
            filter,
            log_only,
        }
    }
}
