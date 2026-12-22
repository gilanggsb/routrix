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

use super::policy::PrivacyPolicy;
use super::types::Finding;
use super::walk::walk_request_mut;
use crate::translate::NormalizedChatRequest;

mod builder;
mod map;

use builder::{MapBuilder, literal_placeholders, spans_by_field};
pub use map::{RedactionMap, Restored};

/// Appended to `system` when anything was redacted. It names no concrete placeholder,
/// so it can never match a map entry.
pub const SYSTEM_HINT: &str = "Text shaped like <RTX_TYPE_n> is a placeholder for a private value. \
Copy it exactly as written and do not guess the value.";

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
