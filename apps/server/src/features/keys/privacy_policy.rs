//! `privacyPolicy` field of the keys API: the per-key privacy override.
//!
//! `null` clears the override (the key follows the global policy). An object sets it. The
//! object is checked like the global policy, and a bad one gives the same 400 shape. The
//! response never echoes a value.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};

use crate::features::privacy::{custom_rules::RuleError, key_override::validate_key_override};

/// Reads the optional `privacyPolicy` field of a request body.
/// `Ok(None)`: the field is absent, keep the stored value.
/// `Ok(Some(None))`: clear the override. `Ok(Some(Some(text)))`: store this JSON text.
pub(super) fn parse_privacy_policy_field(
    obj: &Map<String, Value>,
) -> Result<Option<Option<String>>, RuleError> {
    match obj.get("privacyPolicy") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(value) => {
            validate_key_override(value)?;
            let text = serde_json::to_string(value)
                .map_err(|_| RuleError::field("privacyPolicy", "privacyPolicy is not valid"))?;
            Ok(Some(Some(text)))
        }
    }
}

/// 400 with the privacy error shape: rule id, field and a fixed reason, no value.
pub(super) fn invalid_policy_response(error: RuleError) -> Response {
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
