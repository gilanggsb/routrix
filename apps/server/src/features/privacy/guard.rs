//! Request-side guards. They run after redaction and before anything leaves Routrix.
//! If one fails, the request is rejected: a redaction bug must never send a private value
//! upstream, and must never send a request that cannot be restored.
//!
//! Checks, in order (the first failure wins):
//! 1. `render_invalid`: the request renders to valid JSON for every provider format.
//! 2. `tool_args_invalid`: tool arguments that were valid JSON before are still valid.
//! 3. `rescan_found_value`: scanning the redacted request finds nothing in a redacted category.
//! 4. `roundtrip_mismatch`: restoring every field gives back the original text.
//!
//! A failure carries a stage, a reason, a safe field path, and a category. It never carries
//! a value, so it can go to logs and request details as is.

use std::fmt::Write as _;

use serde_json::{Value, json};

use super::detector::ScanOpts;
use super::known::KnownCredentials;
use super::ner::labels::model_redacts;
use super::policy::{Action, PrivacyPolicy};
use super::redact::{RedactionMap, add_system_hint};
use super::types::{Category, FieldPath, Segment};
use super::walk::walk_request;
use super::{RuleSet, try_scan_findings};
use crate::features::gateway::translate::{FormatLabel, render_request};
use crate::translate::NormalizedChatRequest;

/// Why a guard failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardReason {
    RenderInvalid,
    RescanFoundValue,
    RoundtripMismatch,
    ToolArgsInvalid,
    ScanPanic,
    /// A fallible detector (the NER model) could not scan: timeout or model error.
    DetectorFailed,
}

impl GuardReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RenderInvalid => "render_invalid",
            Self::RescanFoundValue => "rescan_found_value",
            Self::RoundtripMismatch => "roundtrip_mismatch",
            Self::ToolArgsInvalid => "tool_args_invalid",
            Self::ScanPanic => "scan_panic",
            Self::DetectorFailed => "detector_failed",
        }
    }
}

/// A guard failure. Holds no value from the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardError {
    /// Where it failed: `scan`, `redact`, or `guard`.
    pub stage: &'static str,
    pub reason: GuardReason,
    /// Field path with user-controlled keys hidden, or empty when no field applies.
    pub field: String,
    pub category: Option<Category>,
}

impl GuardError {
    pub fn new(stage: &'static str, reason: GuardReason) -> Self {
        Self {
            stage,
            reason,
            field: String::new(),
            category: None,
        }
    }

    fn at(mut self, field: &FieldPath) -> Self {
        self.field = safe_path(field);
        self
    }

    fn in_category(mut self, category: Category) -> Self {
        self.category = Some(category);
        self
    }

    /// The `guardError` object of a request detail.
    pub fn to_json(&self) -> Value {
        json!({
            "stage": self.stage,
            "reason": self.reason.as_str(),
            "field": self.field,
            "category": self.category.map(Category::as_str),
        })
    }

    /// One line for the console log: names only, never a value.
    pub fn summary(&self) -> String {
        format!(
            "stage={} reason={} field={} category={}",
            self.stage,
            self.reason.as_str(),
            if self.field.is_empty() {
                "-"
            } else {
                &self.field
            },
            self.category.map_or("-", Category::as_str),
        )
    }
}

/// Keys that belong to the request structure. Any other key comes from the client (for
/// example a key inside tool arguments) and could itself hold a private value.
const STRUCTURAL_KEYS: [&str; 11] = [
    "system",
    "messages",
    "content",
    "reasoning_content",
    "tool_calls",
    "id",
    "name",
    "arguments",
    "tools",
    "description",
    "parameters",
];

/// Renders a field path with client-controlled keys replaced by `*`.
fn safe_path(path: &FieldPath) -> String {
    let mut out = String::new();
    for (i, segment) in path.segments().iter().enumerate() {
        match segment {
            Segment::Key(key) => {
                if i > 0 {
                    out.push('.');
                }
                out.push_str(if STRUCTURAL_KEYS.contains(&key.as_str()) {
                    key
                } else {
                    "*"
                });
            }
            Segment::Index(index) => {
                let _ = write!(out, "[{index}]");
            }
        }
    }
    out
}

/// Every text leaf of a request, in walk order.
fn leaves(req: &NormalizedChatRequest) -> Vec<(FieldPath, String)> {
    let mut out = Vec::new();
    walk_request(req, &mut |field, text| {
        out.push((field.clone(), text.to_owned()));
    });
    out
}

/// Checks a redacted request. `original` is the request before redaction, and `policy`
/// decides which categories must be gone.
pub fn check(
    original: &NormalizedChatRequest,
    redacted: &NormalizedChatRequest,
    map: &RedactionMap,
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
) -> Result<(), GuardError> {
    check_until(
        original,
        redacted,
        map,
        policy,
        rules,
        known,
        ScanOpts::default(),
    )
}

/// `check` with the scan options of the request: the deadline for the model rescan, and
/// `regex_only` after a NER failure (the model is not asked again).
pub fn check_until(
    original: &NormalizedChatRequest,
    redacted: &NormalizedChatRequest,
    map: &RedactionMap,
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    opts: ScanOpts,
) -> Result<(), GuardError> {
    #[cfg(test)]
    forced_failure(redacted)?;
    check_render(redacted)?;
    check_tool_arguments(original, redacted)?;
    check_rescan(redacted, policy, rules, known, opts)?;
    check_roundtrip(original, redacted, map)
}

/// Test hook: a request that contains the marker fails the guard.
#[cfg(test)]
fn forced_failure(redacted: &NormalizedChatRequest) -> Result<(), GuardError> {
    for (field, text) in leaves(redacted) {
        if text.contains("__force_privacy_guard_failure__") {
            return Err(GuardError::new("guard", GuardReason::RoundtripMismatch).at(&field));
        }
    }
    Ok(())
}

fn check_render(redacted: &NormalizedChatRequest) -> Result<(), GuardError> {
    for format in [
        FormatLabel::OpenAi,
        FormatLabel::Claude,
        FormatLabel::OpenAiResponses,
    ] {
        let valid = serde_json::to_vec(&render_request(format, redacted))
            .ok()
            .is_some_and(|bytes| serde_json::from_slice::<Value>(&bytes).is_ok());
        if !valid {
            return Err(GuardError::new("guard", GuardReason::RenderInvalid));
        }
    }
    Ok(())
}

/// Tool arguments that were valid JSON must stay valid JSON: a provider rejects, or
/// worse, misreads, arguments that do not parse.
fn check_tool_arguments(
    original: &NormalizedChatRequest,
    redacted: &NormalizedChatRequest,
) -> Result<(), GuardError> {
    if original.messages.len() != redacted.messages.len() {
        return Err(GuardError::new("guard", GuardReason::RoundtripMismatch));
    }
    for (i, (before, after)) in original.messages.iter().zip(&redacted.messages).enumerate() {
        if before.tool_calls.len() != after.tool_calls.len() {
            let field = FieldPath::new().key("messages").index(i).key("tool_calls");
            return Err(GuardError::new("guard", GuardReason::RoundtripMismatch).at(&field));
        }
        for (j, (old, new)) in before.tool_calls.iter().zip(&after.tool_calls).enumerate() {
            let was_valid = serde_json::from_str::<Value>(&old.arguments).is_ok();
            if was_valid && serde_json::from_str::<Value>(&new.arguments).is_err() {
                let field = FieldPath::new()
                    .key("messages")
                    .index(i)
                    .key("tool_calls")
                    .index(j)
                    .key("arguments");
                return Err(GuardError::new("guard", GuardReason::ToolArgsInvalid).at(&field));
            }
        }
    }
    Ok(())
}

/// No finding of a redacted category may remain. The model runs again only when a model rule
/// resolves to `redact` for this policy; otherwise the rescan uses the regex detectors.
fn check_rescan(
    redacted: &NormalizedChatRequest,
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    opts: ScanOpts,
) -> Result<(), GuardError> {
    let opts = ScanOpts {
        regex_only: opts.regex_only || !model_redacts(policy),
        ..opts
    };
    let findings = try_scan_findings(redacted, rules, known, opts)
        .map_err(|_| GuardError::new("guard", GuardReason::DetectorFailed))?;
    match findings
        .iter()
        .find(|f| policy.action_for_finding(f) == Some(Action::Redact))
    {
        Some(found) => Err(GuardError::new("guard", GuardReason::RescanFoundValue)
            .at(&found.field)
            .in_category(found.category)),
        None => Ok(()),
    }
}

/// Restoring each field must give the original text. The only allowed difference is the
/// system hint that redaction adds.
fn check_roundtrip(
    original: &NormalizedChatRequest,
    redacted: &NormalizedChatRequest,
    map: &RedactionMap,
) -> Result<(), GuardError> {
    let mut expected_request = original.clone();
    if !map.is_empty() {
        add_system_hint(&mut expected_request);
    }
    let expected = leaves(&expected_request);
    let actual = leaves(redacted);
    if expected.len() != actual.len() {
        return Err(GuardError::new("guard", GuardReason::RoundtripMismatch));
    }
    for ((want_path, want), (got_path, got)) in expected.iter().zip(&actual) {
        if want_path != got_path || map.restore_text(got).text != *want {
            return Err(GuardError::new("guard", GuardReason::RoundtripMismatch).at(got_path));
        }
    }
    Ok(())
}
