//! The `ner` object of the global privacy policy: on or off, and one threshold per label.
//!
//! Thresholds are stored in thousandths so the policy can stay `Eq` and hashable. The model
//! is loaded with a floor of 0.1 (`ner_engine::SCORE_FLOOR`), so a threshold below that
//! would have no effect and is refused.

use serde_json::{Map, Value, json};

use super::super::custom_rules::RuleError;

const MIN_MILLI: u16 = 100;
const MAX_MILLI: u16 = 1000;
/// Defaults from the T1 spike: Indonesian addresses score low, so they need a lower bar.
const DEFAULT_PERSON_MILLI: u16 = 500;
const DEFAULT_ADDRESS_MILLI: u16 = 300;

/// Inference runs allowed at once. Shared with the request limiter (O4); intra-op threads of
/// one run are the cores divided by this.
pub const NER_CONCURRENCY_LIMIT: usize = 2;
const MAX_INTRA_THREADS: usize = 4;

/// Intra-op threads of one run: cores / concurrency limit, from 1 to 4.
pub fn intra_threads() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    (cores / NER_CONCURRENCY_LIMIT).clamp(1, MAX_INTRA_THREADS)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NerThresholds {
    pub person_milli: u16,
    pub address_milli: u16,
}

impl Default for NerThresholds {
    fn default() -> Self {
        Self {
            person_milli: DEFAULT_PERSON_MILLI,
            address_milli: DEFAULT_ADDRESS_MILLI,
        }
    }
}

impl NerThresholds {
    pub fn person(&self) -> f32 {
        f32::from(self.person_milli) / 1000.0
    }

    pub fn address(&self) -> f32 {
        f32::from(self.address_milli) / 1000.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct NerConfig {
    pub enabled: bool,
    pub thresholds: NerThresholds,
}

fn milli(value: &Value, field: &'static str) -> Result<u16, RuleError> {
    let bad = || RuleError::field(field, "must be a number from 0.1 to 1");
    let number = value.as_f64().filter(|n| n.is_finite()).ok_or_else(bad)?;
    let rounded = (number * 1000.0).round();
    if !(f64::from(MIN_MILLI)..=f64::from(MAX_MILLI)).contains(&rounded) {
        return Err(bad());
    }
    Ok(rounded as u16)
}

fn parse_thresholds(value: &Value) -> Result<NerThresholds, RuleError> {
    let object = value
        .as_object()
        .ok_or_else(|| RuleError::field("ner.thresholds", "must be an object"))?;
    if object.keys().any(|k| k != "person" && k != "address") {
        return Err(RuleError::field("ner.thresholds", "unknown field"));
    }
    let mut out = NerThresholds::default();
    if let Some(v) = object.get("person").filter(|v| !v.is_null()) {
        out.person_milli = milli(v, "ner.thresholds.person")?;
    }
    if let Some(v) = object.get("address").filter(|v| !v.is_null()) {
        out.address_milli = milli(v, "ner.thresholds.address")?;
    }
    Ok(out)
}

impl NerConfig {
    /// A missing or null value is the default: off.
    pub fn parse(value: Option<&Value>) -> Result<Self, RuleError> {
        let object: &Map<String, Value> = match value {
            None | Some(Value::Null) => return Ok(Self::default()),
            Some(Value::Object(object)) => object,
            Some(_) => return Err(RuleError::field("ner", "must be an object")),
        };
        if object.keys().any(|k| k != "enabled" && k != "thresholds") {
            return Err(RuleError::field("ner", "unknown field"));
        }
        let enabled = match object.get("enabled") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => return Err(RuleError::field("ner.enabled", "must be true or false")),
        };
        let thresholds = match object.get("thresholds") {
            None | Some(Value::Null) => NerThresholds::default(),
            Some(value) => parse_thresholds(value)?,
        };
        Ok(Self {
            enabled,
            thresholds,
        })
    }

    pub fn to_value(self) -> Value {
        json!({
            "enabled": self.enabled,
            "thresholds": {
                "person": self.thresholds.person(),
                "address": self.thresholds.address(),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intra_threads_stay_in_range() {
        assert!((1..=MAX_INTRA_THREADS).contains(&intra_threads()));
    }

    #[test]
    fn missing_ner_is_off_with_default_thresholds() {
        let config = NerConfig::parse(None).unwrap();
        assert!(!config.enabled);
        assert_eq!(config.thresholds.person(), 0.5);
        assert_eq!(config.thresholds.address(), 0.3);
    }

    #[test]
    fn round_trips_through_json() {
        let value = json!({"enabled": true, "thresholds": {"person": 0.45, "address": 0.15}});
        let config = NerConfig::parse(Some(&value)).unwrap();
        assert!(config.enabled);
        assert_eq!(config.thresholds.person_milli, 450);
        assert_eq!(NerConfig::parse(Some(&config.to_value())), Ok(config));
    }

    #[test]
    fn bad_shapes_are_refused() {
        for bad in [
            json!("on"),
            json!({"enabled": "yes"}),
            json!({"enabled": true, "extra": 1}),
            json!({"thresholds": {"person": 0.05}}),
            json!({"thresholds": {"person": 1.5}}),
            json!({"thresholds": {"address": "low"}}),
            json!({"thresholds": {"other": 0.5}}),
            json!({"thresholds": 0.5}),
        ] {
            assert!(NerConfig::parse(Some(&bad)).is_err(), "{bad}");
        }
    }
}
