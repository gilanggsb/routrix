//! Vendored Betterleaks rule catalog (embedded, parsed once per process).

mod detect;
pub(crate) mod expr;
mod load;
mod prepare;
pub(crate) mod token_ratio;

pub(crate) use detect::{RULE_ID_PREFIX, is_log_only, scan_text};

#[cfg(test)]
mod cases_tests;
#[cfg(test)]
mod detect_tests;
#[cfg(test)]
mod suite_tests;
#[cfg(test)]
mod tests;

use std::sync::OnceLock;

/// One catalog rule, reduced to the fields the detector needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CatalogRule {
    pub id: String,
    /// Lowercase keywords for the prefilter.
    pub keywords: Vec<String>,
    /// Go-flavored regex source. Empty for path-only rules (never match prompt text).
    pub regex_src: String,
    /// Capture group holding the secret (0 = whole match).
    pub value_group: usize,
    pub filter_src: Option<String>,
    /// Multi-part rule (`components`); not supported yet, runs as log-only.
    pub has_components: bool,
    /// Helper rule that upstream never reports alone (a part of a multi-part rule); runs as
    /// log-only.
    pub skip_report: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Catalog {
    pub rules: Vec<CatalogRule>,
    global_filter_src: Option<String>,
    /// Malformed entries as `id: reason`. The server keeps running.
    pub parse_errors: Vec<String>,
}

impl Catalog {
    pub(crate) fn global_filter_src(&self) -> Option<&str> {
        self.global_filter_src.as_deref()
    }
}

static CATALOG: OnceLock<Catalog> = OnceLock::new();

/// The shared catalog, loaded lazily from the embedded TOML.
pub(crate) fn catalog() -> &'static Catalog {
    CATALOG.get_or_init(|| load::parse(include_str!("../../../../assets/privacy/betterleaks.toml")))
}
