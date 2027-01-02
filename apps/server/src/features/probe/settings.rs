use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::shared::{db_core::DbError, security::validate_url_literal};

use super::reference::{
    ReferenceError,
    download::{DEFAULT_DUBIAS_URL, JSDMIRROR_DUBIAS_URL, ReferenceSource},
};

pub const PROBE_SETTINGS_KEY: &str = "probeModel";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeSourceKind {
    #[default]
    Ikale,
    Jsdmirror,
    Custom,
    Local,
}

impl ProbeSourceKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "ikale" => Some(Self::Ikale),
            "jsdmirror" => Some(Self::Jsdmirror),
            "custom" => Some(Self::Custom),
            "local" => Some(Self::Local),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ikale => "ikale",
            Self::Jsdmirror => "jsdmirror",
            Self::Custom => "custom",
            Self::Local => "local",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeModelSettings {
    pub enabled: bool,
    pub daily_check: bool,
    pub source: ProbeSourceKind,
    pub custom_source_url: String,
    pub local_dir: String,
}

impl Default for ProbeModelSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            daily_check: true,
            source: ProbeSourceKind::Ikale,
            custom_source_url: String::new(),
            local_dir: String::new(),
        }
    }
}

pub fn extract_probe_model_settings(settings: &Value) -> ProbeModelSettings {
    let mut cfg = ProbeModelSettings::default();
    let Some(obj) = settings.get(PROBE_SETTINGS_KEY).and_then(Value::as_object) else {
        return cfg;
    };
    if let Some(enabled) = obj.get("enabled").and_then(Value::as_bool) {
        cfg.enabled = enabled;
    }
    if let Some(daily_check) = obj.get("dailyCheck").and_then(Value::as_bool) {
        cfg.daily_check = daily_check;
    }
    if let Some(source) = obj
        .get("source")
        .and_then(Value::as_str)
        .and_then(ProbeSourceKind::parse)
    {
        cfg.source = source;
    }
    if let Some(url) = obj.get("customSourceUrl").and_then(Value::as_str) {
        cfg.custom_source_url = url.trim().to_owned();
    }
    if let Some(dir) = obj.get("localDir").and_then(Value::as_str) {
        cfg.local_dir = dir.trim().to_owned();
    }
    cfg
}

pub fn resolve_reference_source(
    cfg: &ProbeModelSettings,
) -> Result<ReferenceSource, ReferenceError> {
    match cfg.source {
        ProbeSourceKind::Ikale => Ok(ReferenceSource::Url(DEFAULT_DUBIAS_URL.to_owned())),
        ProbeSourceKind::Jsdmirror => Ok(ReferenceSource::Url(JSDMIRROR_DUBIAS_URL.to_owned())),
        ProbeSourceKind::Custom => {
            let trimmed = cfg.custom_source_url.trim();
            if trimmed.is_empty() {
                return Err(ReferenceError::InvalidBundle(
                    "custom reference source URL is empty".to_owned(),
                ));
            }
            validate_url_literal(trimmed)
                .map_err(|e| ReferenceError::InvalidBundle(e.to_string()))?;
            Ok(ReferenceSource::Url(trimmed.to_owned()))
        }
        ProbeSourceKind::Local => {
            let trimmed = cfg.local_dir.trim();
            if trimmed.is_empty() {
                return Err(ReferenceError::LocalDirMissing(
                    "local reference directory is empty".to_owned(),
                ));
            }
            Ok(ReferenceSource::LocalDir(PathBuf::from(trimmed)))
        }
    }
}

pub fn validate_probe_model_settings_patch(patch: &Map<String, Value>) -> Result<(), DbError> {
    let Some(raw) = patch.get(PROBE_SETTINGS_KEY) else {
        return Ok(());
    };
    let obj = raw.as_object().ok_or(DbError::InvalidInput)?;

    if let Some(enabled) = obj.get("enabled")
        && !enabled.is_boolean()
    {
        return Err(DbError::InvalidInput);
    }
    if let Some(daily_check) = obj.get("dailyCheck")
        && !daily_check.is_boolean()
    {
        return Err(DbError::InvalidInput);
    }

    let source = match obj.get("source") {
        Some(val) => val
            .as_str()
            .and_then(ProbeSourceKind::parse)
            .ok_or(DbError::InvalidInput)?,
        None => ProbeSourceKind::Ikale,
    };

    let custom_url = match obj.get("customSourceUrl") {
        Some(Value::Null) | None => "",
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                validate_url_literal(trimmed).map_err(|_| DbError::InvalidInput)?;
            }
            trimmed
        }
        Some(_) => return Err(DbError::InvalidInput),
    };

    let local_dir = match obj.get("localDir") {
        Some(Value::Null) | None => "",
        Some(Value::String(s)) => {
            if s.contains('\0') {
                return Err(DbError::InvalidInput);
            }
            s.trim()
        }
        Some(_) => return Err(DbError::InvalidInput),
    };

    if source == ProbeSourceKind::Custom && custom_url.is_empty() {
        return Err(DbError::InvalidInput);
    }
    if source == ProbeSourceKind::Local && local_dir.is_empty() {
        return Err(DbError::InvalidInput);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn patch_of(val: Value) -> Map<String, Value> {
        Map::from_iter([(PROBE_SETTINGS_KEY.to_owned(), val)])
    }

    #[test]
    fn validates_valid_probe_model_settings() {
        assert!(
            validate_probe_model_settings_patch(&patch_of(json!({
                "enabled": true,
                "dailyCheck": true,
                "source": "ikale",
                "customSourceUrl": "",
                "localDir": ""
            })))
            .is_ok()
        );
        assert!(
            validate_probe_model_settings_patch(&patch_of(json!({
                "enabled": false,
                "dailyCheck": false,
                "source": "custom",
                "customSourceUrl": "https://mirror.example.com/dubias/"
            })))
            .is_ok()
        );
        assert!(
            validate_probe_model_settings_patch(&patch_of(json!({
                "enabled": true,
                "source": "local",
                "localDir": "/opt/dubias-data"
            })))
            .is_ok()
        );
    }

    #[test]
    fn rejects_invalid_source_url_or_missing_targets() {
        assert!(
            validate_probe_model_settings_patch(&patch_of(json!({
                "source": "unknown"
            })))
            .is_err()
        );
        assert!(
            validate_probe_model_settings_patch(&patch_of(json!({
                "source": "custom",
                "customSourceUrl": ""
            })))
            .is_err()
        );
        assert!(
            validate_probe_model_settings_patch(&patch_of(json!({
                "source": "custom",
                "customSourceUrl": "http://127.0.0.1:8080/data/"
            })))
            .is_err()
        );
        assert!(
            validate_probe_model_settings_patch(&patch_of(json!({
                "source": "custom",
                "customSourceUrl": "ftp://example.com/data/"
            })))
            .is_err()
        );
        assert!(
            validate_probe_model_settings_patch(&patch_of(json!({
                "source": "local",
                "localDir": ""
            })))
            .is_err()
        );
    }
}
