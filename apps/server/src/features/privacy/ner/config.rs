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

/// Default and largest number of inference runs at once. The live value is the `concurrency`
/// setting, applied to the gate; intra-op threads of one run are the cores divided by this
/// largest value.
pub const NER_CONCURRENCY_LIMIT: usize = 2;
/// Accepted values of `ner.concurrency`.
pub const CONCURRENCY_OPTIONS: [u32; 2] = [1, 2];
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

/// Minutes of no scan before the model is dropped from RAM. Only these values are accepted.
pub const IDLE_UNLOAD_OPTIONS: [u32; 6] = [1, 3, 5, 15, 30, 60];
const DEFAULT_IDLE_UNLOAD_MINUTES: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NerConfig {
    pub enabled: bool,
    pub thresholds: NerThresholds,
    pub idle_unload_minutes: u32,
    pub concurrency: u32,
}

impl Default for NerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            thresholds: NerThresholds::default(),
            idle_unload_minutes: DEFAULT_IDLE_UNLOAD_MINUTES,
            concurrency: NER_CONCURRENCY_LIMIT as u32,
        }
    }
}

fn idle_minutes(value: &Value) -> Result<u32, RuleError> {
    value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| IDLE_UNLOAD_OPTIONS.contains(n))
        .ok_or_else(|| {
            RuleError::field(
                "ner.idleUnloadMinutes",
                "must be one of 1, 3, 5, 15, 30, 60",
            )
        })
}

fn concurrency(value: &Value) -> Result<u32, RuleError> {
    value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| CONCURRENCY_OPTIONS.contains(n))
        .ok_or_else(|| RuleError::field("ner.concurrency", "must be 1 or 2"))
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
        if object.keys().any(|k| {
            !["enabled", "thresholds", "idleUnloadMinutes", "concurrency"].contains(&k.as_str())
        }) {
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
        let idle_unload_minutes = match object.get("idleUnloadMinutes") {
            None => DEFAULT_IDLE_UNLOAD_MINUTES,
            Some(value) => idle_minutes(value)?,
        };
        let concurrency = match object.get("concurrency") {
            None => NER_CONCURRENCY_LIMIT as u32,
            Some(value) => concurrency(value)?,
        };
        Ok(Self {
            enabled,
            thresholds,
            idle_unload_minutes,
            concurrency,
        })
    }

    pub fn to_value(self) -> Value {
        json!({
            "enabled": self.enabled,
            "thresholds": {
                "person": self.thresholds.person(),
                "address": self.thresholds.address(),
            },
            "idleUnloadMinutes": self.idle_unload_minutes,
            "concurrency": self.concurrency,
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
    fn idle_minutes_default_is_five() {
        let config = NerConfig::parse(Some(&json!({"enabled": true}))).unwrap();
        assert_eq!(config.idle_unload_minutes, 5);
        assert_eq!(NerConfig::parse(None).unwrap().idle_unload_minutes, 5);
        assert_eq!(config.to_value()["idleUnloadMinutes"], 5);
    }

    #[test]
    fn idle_minutes_accepts_each_listed_value() {
        for minutes in IDLE_UNLOAD_OPTIONS {
            let value = json!({"idleUnloadMinutes": minutes});
            let config = NerConfig::parse(Some(&value)).unwrap();
            assert_eq!(config.idle_unload_minutes, minutes);
        }
    }

    #[test]
    fn idle_minutes_rejects_unlisted() {
        for bad in [
            json!(2),
            json!(0),
            json!(61),
            json!("5"),
            json!(null),
            json!(5.5),
        ] {
            let value = json!({"idleUnloadMinutes": bad});
            assert!(NerConfig::parse(Some(&value)).is_err(), "{bad}");
        }
    }

    #[test]
    fn concurrency_defaults_to_two_and_accepts_one_or_two() {
        assert_eq!(NerConfig::parse(None).unwrap().concurrency, 2);
        let old = NerConfig::parse(Some(&json!({"enabled": true}))).unwrap();
        assert_eq!(old.concurrency, 2);
        for n in CONCURRENCY_OPTIONS {
            let config = NerConfig::parse(Some(&json!({"concurrency": n}))).unwrap();
            assert_eq!(config.concurrency, n);
            assert_eq!(config.to_value()["concurrency"], n);
        }
    }

    #[test]
    fn concurrency_rejects_other_values() {
        for bad in [json!(0), json!(3), json!("2"), json!(null), json!(1.5)] {
            let value = json!({"concurrency": bad});
            assert!(NerConfig::parse(Some(&value)).is_err(), "{bad}");
        }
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
