//! Detects credentials that Routrix itself knows: provider secrets of active
//! connections (matched by value) and gateway keys (matched by format, then
//! confirmed by hash because only hashes are stored).
//!
//! Build one `KnownCredentials` per request and drop it with the request.

use std::collections::HashSet;
use std::sync::OnceLock;

use aho_corasick::{AhoCorasick, MatchKind};
use regex::Regex;

use super::pii::TextHit;
use super::types::{Category, Finding};
use super::walk::walk_request;
use crate::features::models::candidate_repo::DecryptedConnection;
use crate::shared::db_core::{Database, DbError, helpers::gateway_key_hash};
use crate::shared::security::zeroize_bytes;
use crate::shared::storage::for_each_sensitive_string;
use crate::translate::NormalizedChatRequest;

pub const RULE_ID: &str = "routrix-known-credential";
/// Secrets shorter than this are skipped: too many false positives.
pub const MIN_SECRET_LEN: usize = 12;
/// Upper bound of database lookups for gateway key candidates per request.
const MAX_GATEWAY_LOOKUPS: usize = 16;

fn gateway_key_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"sk-[0-9a-f]{12}-[0-9a-f]{12}-[0-9a-f]{12}")
            .expect("static privacy pattern must compile")
    })
}

/// A secret string that is overwritten with zeros when dropped.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct SecretString(pub(super) String);

impl Drop for SecretString {
    fn drop(&mut self) {
        // SAFETY: zeros are valid UTF-8, and the string is dropped right after.
        zeroize_bytes(unsafe { self.0.as_bytes_mut() });
    }
}

/// Well-formed gateway key candidates in `text`, as byte ranges.
fn gateway_key_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = text.as_bytes();
    gateway_key_regex()
        .find_iter(text)
        .map(|m| m.range())
        .filter(|range| {
            let before_ok = range.start == 0 || !is_token_byte(bytes[range.start - 1]);
            let after_ok = range.end == bytes.len() || !is_token_byte(bytes[range.end]);
            before_ok && after_ok
        })
        .collect()
}

fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// Cloning is cheap: the matcher is shared. The secret values are not kept after build.
#[derive(Default, Clone)]
pub struct KnownCredentials {
    secrets: Option<AhoCorasick>,
    /// SHA-256 hashes of gateway keys found in the request that exist in the database.
    confirmed_gateway_hashes: HashSet<String>,
}

impl KnownCredentials {
    /// Builds a matcher over the sensitive field values of the given active connections.
    /// The values are wiped from this function's copies before it returns.
    pub(crate) fn from_connections(connections: &[DecryptedConnection]) -> Self {
        let mut values: Vec<SecretString> = Vec::new();
        for connection in connections {
            for_each_sensitive_string(&connection.data, &mut |secret| {
                if secret.len() >= MIN_SECRET_LEN && !values.iter().any(|v| v.0 == secret) {
                    values.push(SecretString(secret.to_owned()));
                }
            });
        }
        if values.is_empty() {
            return Self::default();
        }
        let secrets = AhoCorasick::builder()
            .match_kind(MatchKind::LeftmostLongest)
            .build(values.iter().map(|v| v.0.as_bytes()))
            .ok();
        Self {
            secrets,
            confirmed_gateway_hashes: HashSet::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.secrets.is_none() && self.confirmed_gateway_hashes.is_empty()
    }

    /// Looks up `sk-` key candidates of the request by hash. Call once per request,
    /// before `scan_request`. Only the hashes of confirmed keys are kept.
    pub async fn confirm_gateway_keys(
        &mut self,
        db: &Database,
        req: &NormalizedChatRequest,
    ) -> Result<(), DbError> {
        let mut hashes: Vec<String> = Vec::new();
        walk_request(req, &mut |_, text| {
            if !text.contains("sk-") {
                return;
            }
            for range in gateway_key_ranges(text) {
                let hash = gateway_key_hash(&text[range]);
                if hashes.len() < MAX_GATEWAY_LOOKUPS && !hashes.contains(&hash) {
                    hashes.push(hash);
                }
            }
        });
        for hash in hashes {
            if db.api_key_hash_exists(&hash).await? {
                self.confirmed_gateway_hashes.insert(hash);
            }
        }
        Ok(())
    }

    /// Hits sorted by start position. Never returns the matched value.
    pub fn scan_text(&self, text: &str) -> Vec<TextHit> {
        let mut hits = Vec::new();
        if let Some(secrets) = &self.secrets {
            for m in secrets.find_iter(text) {
                if text.is_char_boundary(m.start()) && text.is_char_boundary(m.end()) {
                    hits.push(hit(m.start()..m.end()));
                }
            }
        }
        if !self.confirmed_gateway_hashes.is_empty() && text.contains("sk-") {
            for range in gateway_key_ranges(text) {
                if self
                    .confirmed_gateway_hashes
                    .contains(&gateway_key_hash(&text[range.clone()]))
                {
                    hits.push(hit(range));
                }
            }
        }
        hits.sort_by_key(|h| h.range.start);
        hits
    }

    /// Findings for every text field of the request, in request order.
    pub fn scan_request(&self, req: &NormalizedChatRequest) -> Vec<Finding> {
        let mut findings = Vec::new();
        if self.is_empty() {
            return findings;
        }
        walk_request(req, &mut |field, text| {
            for h in self.scan_text(text) {
                findings.push(Finding {
                    category: h.category,
                    rule_id: h.rule_id,
                    field: field.clone(),
                    range: h.range,
                });
            }
        });
        findings
    }
}

fn hit(range: std::ops::Range<usize>) -> TextHit {
    TextHit {
        category: Category::Credential,
        rule_id: RULE_ID.into(),
        range,
    }
}
