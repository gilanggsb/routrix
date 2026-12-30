//! Filter expression language of the Betterleaks catalog (a subset of expr-lang).
//!
//! `Expr::parse` turns the source text into a tree and compiles every regex once.
//! Anything outside the supported subset is `Unsupported`, never a panic. The
//! caller then runs the rule as log-only. `Expr::eval` returns `true` when the
//! filter says "drop this finding". A runtime error (type mismatch, index out of
//! range, too deep) returns `false`, so the finding is kept and redacted.

mod ast;
mod calls;
mod eval;
mod funcs;
mod lexer;
mod parser;
mod pattern;

#[cfg(test)]
mod slice_tests;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

/// Compiled size limit per catalog regex, in bytes (same as the catalog tests).
pub(crate) const REGEX_SIZE_LIMIT: usize = 10 * 1024 * 1024;
/// Longest filter source accepted, in bytes.
const MAX_SOURCE_BYTES: usize = 256 * 1024;

/// Why a filter cannot run. The text is for logs and tests, never the secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unsupported(pub String);

impl Unsupported {
    pub(super) fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Counts model tokens for `tokenRatio`. T4 supplies the cl100k implementation.
pub(crate) trait Tokenizer {
    fn count(&self, s: &str) -> usize;
}

/// The `finding` map a filter sees. `attributes[...]` is always empty (prompts have no path).
#[derive(Debug, Clone, Default)]
pub(crate) struct FindingCtx {
    /// `finding["secret"]`
    pub secret: String,
    /// `finding["match"]`
    pub matched: String,
    /// `finding["line"]`
    pub line: String,
    /// `finding["captures"][name]`
    pub captures: HashMap<String, String>,
    /// `finding["fragment_raw"]`: the scanned text around the match (a bounded window).
    pub fragment_raw: Arc<str>,
    /// `finding["match_start_idx"]` and `match_end_idx`, in characters of `fragment_raw`.
    pub match_start: usize,
    pub match_end: usize,
    /// `finding["match_line_start_idx"]` and `match_line_end_idx`, same unit.
    pub line_start: usize,
    pub line_end: usize,
}

/// A parsed filter, ready to run many times.
#[derive(Debug)]
pub(crate) struct Expr {
    root: ast::Node,
}

impl Expr {
    pub(crate) fn parse(src: &str) -> Result<Self, Unsupported> {
        if src.len() > MAX_SOURCE_BYTES {
            return Err(Unsupported::new("filter source too long"));
        }
        Ok(Self {
            root: parser::parse(src)?,
        })
    }

    /// `true` when the filter reads `fragment_raw` or a match offset.
    pub(crate) fn needs_fragment(&self) -> bool {
        ast::reads_fragment(&self.root)
    }

    /// `true` means the filter drops the finding. Any runtime error gives `false`.
    pub(crate) fn eval(&self, ctx: &FindingCtx, tokenizer: &dyn Tokenizer) -> bool {
        eval::run(&self.root, ctx, tokenizer)
    }
}
