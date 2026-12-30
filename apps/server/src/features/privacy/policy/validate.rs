//! Check of a settings PATCH before it is stored.

use serde_json::{Map, Value};

use super::super::custom_rules::RuleError;
use super::{PrivacyPolicy, SETTINGS_KEY};
use crate::shared::db_core::DbError;

/// Rejects a settings PATCH whose `privacyFirewall` has the wrong shape.
pub fn validate_settings_patch(patch: &Map<String, Value>) -> Result<(), DbError> {
    validate_settings_patch_detail(patch).map_err(|_| DbError::InvalidInput)
}

/// Same check, but the error says which custom rule is invalid (if one is).
pub fn validate_settings_patch_detail(patch: &Map<String, Value>) -> Result<(), RuleError> {
    match patch.get(SETTINGS_KEY) {
        None => Ok(()),
        Some(value) => PrivacyPolicy::from_value_checked(value).map(|_| ()),
    }
}
