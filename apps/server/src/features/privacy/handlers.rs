//! Dashboard "test text" endpoint: `POST /api/privacy/scan`.
//!
//! The text is scanned in memory and dropped. It is never logged, traced, stored in
//! `requestDetails`, or echoed back in an error. The response holds positions, rule ids,
//! categories and actions only.

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::{
    custom_rules,
    detector::{DetectorFailure, ScanOpts},
    inference_gate::InferenceGate,
    known::KnownCredentials,
    ner::NerManager,
    ner_fallback,
    policy::{Action, PrivacyPolicy},
    rules::RuleSet,
    types::{FieldPath, Finding},
};
use crate::shared::http::{
    ApiError, ProductionState, authorize_mutation, map_db_error, request_json_limited,
};

/// Longest text the endpoint scans, in bytes of UTF-8.
pub const MAX_SCAN_TEXT_BYTES: usize = 64 * 1024;
/// Body limit: the text plus room for up to 50 unsaved custom rules.
const MAX_SCAN_BODY_BYTES: usize = 256 * 1024;

fn action_name(action: Option<Action>) -> &'static str {
    match action {
        Some(Action::LogOnly) => "log_only",
        Some(Action::Block) => "block",
        Some(Action::Redact) => "redact",
        None => "off",
    }
}

/// Offset table: `table[byte_index]` is the UTF-16 code unit index of that byte position
/// (only meaningful on char boundaries, which is where every finding starts and ends).
fn utf16_offsets(text: &str) -> Vec<u32> {
    let mut table = vec![0u32; text.len() + 1];
    let mut units = 0u32;
    for (byte, ch) in text.char_indices() {
        table[byte] = units;
        units += u32::try_from(ch.len_utf16()).unwrap_or(2);
    }
    table[text.len()] = units;
    table
}

/// Why the preview has no result. Neither case ever turns into "no findings". A model failure
/// alone is not here: the preview then answers with the regex result and `nerPartial: true`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PreviewError {
    /// Every inference permit is taken (gateway requests or other previews).
    Busy,
    /// The scan failed even without the model.
    Failed,
}

impl IntoResponse for PreviewError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::Busy => (
                StatusCode::TOO_MANY_REQUESTS,
                "ner_busy",
                "NER busy, try again in a moment.",
            ),
            Self::Failed => (
                StatusCode::BAD_GATEWAY,
                "ner_failed",
                "The model could not scan this text. Nothing was checked, try again.",
            ),
        };
        (status, Json(json!({"error": message, "code": code}))).into_response()
    }
}

/// Runs the preview like the gateway does. A rule set with a model takes a permit of the shared
/// gate without waiting (none free: `Busy`) and scans on a blocking thread, then frees it. If the
/// model fails or the budget runs out, the regex result comes back with `nerPartial: true`.
pub(crate) async fn run_preview(
    gate: &InferenceGate,
    text: &str,
    policy: Arc<PrivacyPolicy>,
    rules: Arc<RuleSet>,
    known: KnownCredentials,
) -> Result<Value, PreviewError> {
    if !rules.runs_inference() {
        return scan_preview(text, &policy, &rules, &known).map_err(|_| PreviewError::Failed);
    }
    // A text the cache already knows needs no model and no permit, like the gateway path.
    if rules.is_cached(text)
        && let Ok(result) = scan_preview_with(text, &policy, &rules, &known, cache_only_opts())
    {
        return Ok(result);
    }
    let permit = gate.try_acquire().ok_or(PreviewError::Busy)?;
    let text = text.to_owned();
    tokio::task::spawn_blocking(move || {
        let _permit = permit; // dropped with the closure, even on a panic
        // Like the gateway: a model failure or a spent budget keeps the regex result, marked
        // `nerPartial`. Only a failing regex scan is an error.
        scan_preview(&text, &policy, &rules, &known)
            .or_else(|_| scan_preview_with(&text, &policy, &rules, &known, ner_fallback::opts()))
    })
    .await
    .map_err(|_| PreviewError::Failed)?
    .map_err(|_| PreviewError::Failed)
}

fn cache_only_opts() -> ScanOpts {
    ScanOpts {
        cache_only: true,
        ..ScanOpts::default()
    }
}

/// Rules built from an unsaved policy, with the same model detector as the saved rules, so the
/// preview matches the gateway.
pub(crate) fn unsaved_rules(ner: &Arc<NerManager>, policy: &PrivacyPolicy) -> RuleSet {
    RuleSet::from_policy_with_ner(policy, ner.detector(&policy.ner))
}

/// Scans `text` with `rules` (model included) and reports each finding under `policy`.
///
/// Offsets are UTF-16 code units, so `text.slice(start, end)` in JavaScript gives the match.
/// Overlapping findings are merged like the gateway does. Provider secrets of active
/// connections are matched through `known`. Gateway keys are not: they need a database
/// lookup per request. A model failure is an `Err`, never an empty result (`run_preview` then
/// falls back to regex).
pub fn scan_preview(
    text: &str,
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
) -> Result<Value, DetectorFailure> {
    let opts = ScanOpts {
        deadline: rules.begin_inference()?,
        regex_only: false,
        cache_only: false,
    };
    scan_preview_with(text, policy, rules, known, opts)
}

/// Scans with `opts`. `cache_only`: answer from the scan cache without loading the model (a miss
/// is an `Err`). `regex_only`: the NER fallback; the body says `nerPartial: true`.
fn scan_preview_with(
    text: &str,
    policy: &PrivacyPolicy,
    rules: &RuleSet,
    known: &KnownCredentials,
    opts: ScanOpts,
) -> Result<Value, DetectorFailure> {
    let field = FieldPath::new();
    let ner_partial = opts.regex_only;
    let findings: Vec<Finding> = rules
        .try_scan_text_with(text, opts)?
        .into_iter()
        .chain(known.scan_text(text))
        .map(|hit| Finding {
            category: hit.category,
            rule_id: hit.rule_id,
            field: field.clone(),
            range: hit.range,
        })
        .collect();
    let mut findings = rules.dedupe(findings);
    findings.sort_by_key(|f| (f.range.start, f.range.end));
    let table = utf16_offsets(text);
    let mut by_category: BTreeMap<&'static str, u32> = BTreeMap::new();
    let items: Vec<Value> = findings
        .iter()
        .filter(|f| f.range.end <= text.len())
        .map(|f| {
            *by_category.entry(f.category.as_str()).or_insert(0) += 1;
            json!({
                "category": f.category.as_str(),
                "ruleId": &*f.rule_id,
                "start": table[f.range.start],
                "end": table[f.range.end],
                "action": action_name(policy.action_for_finding(f)),
            })
        })
        .collect();
    Ok(json!({
        "findings": items,
        "counts": { "total": items.len(), "byCategory": by_category },
        "offsets": "utf16",
        "nerPartial": ner_partial,
    }))
}

/// 400 for unsaved rules that fail validation. It names the rule id and a fixed reason,
/// never keyword, regex or text.
fn invalid_rules_response(error: custom_rules::RuleError) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({
            "error": "invalid privacy policy",
            "ruleId": error.rule_id,
            "field": error.field,
            "reason": error.reason,
        })),
    )
        .into_response()
}

pub(crate) async fn privacy_scan_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let result = async {
        let value = request_json_limited(request, MAX_SCAN_BODY_BYTES).await?;
        let object = value.as_object().ok_or(ApiError::InvalidInput)?;
        if object.keys().any(|k| k != "text" && k != "rules") {
            return Err(ApiError::InvalidInput);
        }
        let text = object
            .get("text")
            .and_then(Value::as_str)
            .ok_or(ApiError::InvalidInput)?;
        if text.len() > MAX_SCAN_TEXT_BYTES {
            return Err(ApiError::TooLarge);
        }
        let active = state.privacy_active().await.map_err(map_db_error)?;
        let known = state.known_credentials().await.map_err(map_db_error)?;
        let gate = InferenceGate::global();
        let body = match object.get("rules") {
            None | Some(Value::Null) => {
                let (policy, rules) = (active.policy.clone(), active.rules.clone());
                run_preview(gate, text, policy, rules, known).await
            }
            Some(raw) => {
                // Unsaved rules, validated like a settings PATCH.
                let specs = match custom_rules::parse_rules(raw) {
                    Ok(specs) => specs,
                    Err(error) => return Ok(invalid_rules_response(error)),
                };
                let mut policy = (*active.policy).clone();
                policy.custom_rules = specs;
                let rules = unsaved_rules(&state.ner, &policy);
                run_preview(gate, text, Arc::new(policy), Arc::new(rules), known).await
            }
        };
        Ok::<Response, ApiError>(match body {
            Ok(body) => (StatusCode::OK, Json(body)).into_response(),
            Err(error) => error.into_response(),
        })
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}
