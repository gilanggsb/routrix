//! Shape check for the per-key privacy override stored in `apiKeys.privacyPolicy`.
//!
//! The override holds only the fields a key may change. The allowlist and the custom
//! rules stay global. Every field is checked by the shared policy parser.

use serde_json::{Map, Value};

use super::{
    custom_rules::RuleError,
    policy::{Action, PrivacyPolicy},
    types::Category,
};

/// Fields a per-key override may carry.
pub const KEY_OVERRIDE_FIELDS: [&str; 5] = [
    "mode",
    "categories",
    "disabledRules",
    "ruleActions",
    "onGuardFailure",
];

fn shape(reason: &'static str) -> RuleError {
    RuleError {
        rule_id: None,
        reason,
        field: None,
    }
}

/// Strict parse of one override object. The result holds the override fields only; a field
/// the override leaves out has its default value (see `apply_key_override`).
fn parse_override(value: &Value) -> Result<(&Map<String, Value>, PrivacyPolicy), RuleError> {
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
    // The shared parser requires a mode; an override may leave it out.
    probe
        .entry("mode")
        .or_insert_with(|| Value::String("log_only".to_owned()));
    let parsed = PrivacyPolicy::from_value_checked(&Value::Object(probe))?;
    Ok((object, parsed))
}

/// Strict check of one override object. `Ok` means every present field is valid.
pub fn validate_key_override(value: &Value) -> Result<(), RuleError> {
    let (_, parsed) = parse_override(value)?;
    // Credentials always block: an override cannot relax them. `apply_key_override` forces
    // the block as well, for a text stored without this check.
    if parsed
        .categories
        .get(&Category::Credential)
        .is_some_and(|action| *action != Action::Block)
    {
        return Err(RuleError::field(
            "categories.credential",
            "credential must be block",
        ));
    }
    Ok(())
}

/// The global policy with the stored override of one key applied, field by field.
/// An absent (or null) field inherits the global value. A present field is applied:
/// `mode` replaces the mode; `categories` entries are put on top of the global category
/// actions (a category the key leaves out keeps the global action, or follows the mode as in
/// any policy); `disabledRules` and `ruleActions` replace the global lists;
/// `onGuardFailure` replaces the global value. The allowlist and the custom rules always
/// stay global. The credential category is forced to block, whatever the stored text says.
/// `Err` means the stored text is not a valid override.
pub fn apply_key_override(global: &PrivacyPolicy, raw: &str) -> Result<PrivacyPolicy, RuleError> {
    let value: Value =
        serde_json::from_str(raw).map_err(|_| shape("privacyPolicy is not valid JSON"))?;
    let (object, parsed) = parse_override(&value)?;
    let has = |field: &str| object.get(field).is_some_and(|v| !v.is_null());
    let mut policy = global.clone();
    if has("mode") {
        policy.mode = parsed.mode;
    }
    if has("categories") {
        policy.categories.extend(parsed.categories);
    }
    if has("disabledRules") {
        policy.controls.disabled_rules = parsed.controls.disabled_rules;
    }
    if has("ruleActions") {
        policy.controls.rule_actions = parsed.controls.rule_actions;
    }
    if has("onGuardFailure") {
        policy.on_guard_failure = parsed.on_guard_failure;
    }
    policy
        .categories
        .insert(Category::Credential, Action::Block);
    Ok(policy)
}
