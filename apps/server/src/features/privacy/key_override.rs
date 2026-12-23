//! Shape check for the per-key privacy override stored in `apiKeys.privacyPolicy`.
//!
//! The override holds only the fields a key may change. The allowlist and the custom
//! rules stay global. `onGuardFailure` is checked here as a plain string until the
//! policy type gets its own field.

use serde_json::{Map, Value};

use super::{custom_rules::RuleError, policy::PrivacyPolicy};

/// Fields a per-key override may carry.
pub const KEY_OVERRIDE_FIELDS: [&str; 5] = [
    "mode",
    "categories",
    "disabledRules",
    "ruleActions",
    "onGuardFailure",
];

const GUARD_FAILURE_VALUES: [&str; 2] = ["fail_closed", "fail_open"];

fn shape(reason: &'static str) -> RuleError {
    RuleError {
        rule_id: None,
        reason,
        field: None,
    }
}

/// Strict check of one override object. `Ok` means every present field is valid.
pub fn validate_key_override(value: &Value) -> Result<(), RuleError> {
    let object = value
        .as_object()
        .ok_or_else(|| shape("privacyPolicy must be an object"))?;
    if object
        .keys()
        .any(|k| !KEY_OVERRIDE_FIELDS.contains(&k.as_str()))
    {
        return Err(shape("unknown privacyPolicy field"));
    }
    let mut probe: Map<String, Value> = object.clone();
    if let Some(guard) = probe.remove("onGuardFailure") {
        let valid = guard
            .as_str()
            .is_some_and(|text| GUARD_FAILURE_VALUES.contains(&text));
        if !valid {
            return Err(shape("unknown onGuardFailure"));
        }
    }
    // The shared parser requires a mode; an override may leave it out.
    probe
        .entry("mode")
        .or_insert_with(|| Value::String("log_only".to_owned()));
    PrivacyPolicy::from_value_checked(&Value::Object(probe)).map(|_| ())
}
