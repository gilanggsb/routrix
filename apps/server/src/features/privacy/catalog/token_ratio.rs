//! cl100k tokenizer for the catalog `tokenRatio` filter.
//!
//! The vocabulary is embedded in the `tiktoken-rs` crate, so init needs no network.
//! The ratio itself (bytes per token) lives in `expr::funcs`; this file only counts.

use std::sync::OnceLock;

use tiktoken_rs::CoreBPE;

use super::expr::Tokenizer;

/// Ordinary cl100k tokens (special tokens in the text are plain text). Lazy init.
pub(crate) struct Cl100k;

static BPE: OnceLock<Option<CoreBPE>> = OnceLock::new();

fn bpe() -> Option<&'static CoreBPE> {
    BPE.get_or_init(|| tiktoken_rs::cl100k_base().ok()).as_ref()
}

impl Tokenizer for Cl100k {
    /// Token count. If the vocabulary cannot load, 0 (ratio 0, so the finding is kept).
    fn count(&self, s: &str) -> usize {
        bpe().map_or(0, |bpe| bpe.encode_ordinary(s).len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::privacy::catalog::expr::{Expr, FindingCtx};

    /// Runs `tokenRatio(secret) >= 2.5` (the catalog drop rule) with the real tokenizer.
    fn dropped(secret: &str) -> bool {
        let expr = Expr::parse(r#"tokenRatio(finding["secret"]) >= 2.5"#).unwrap();
        let ctx = FindingCtx {
            secret: secret.to_string(),
            ..FindingCtx::default()
        };
        expr.eval(&ctx, &Cl100k)
    }

    fn ratio(secret: &str) -> f64 {
        secret.len() as f64 / Cl100k.count(secret) as f64
    }

    #[test]
    fn token_ratio_matches_docs_table() {
        let github = "ghp_1a2b3c4d5e6f7g8h9i0j1k2l3m4n5o6p7q8r";
        let rows = [
            ("your_api_key_here", 4.25, true),
            ("changeme_password_example", 6.25, true),
            ("AKIAIOSFODNN7EXAMPLE", 2.50, true),
            ("a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6", 1.00, false),
            (github, 1.03, false),
        ];
        for (s, want, drop) in rows {
            let got = ratio(s);
            assert!((got - want).abs() < 0.01, "{s}: ratio {got}, want {want}");
            assert_eq!(dropped(s), drop, "{s}: drop decision");
        }
    }

    #[test]
    fn empty_text_has_zero_tokens() {
        assert_eq!(Cl100k.count(""), 0);
        assert!(!dropped(""));
    }
}
