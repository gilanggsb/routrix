//! The custom rule operations of `privacy_update`: add, enable or disable, and remove a user
//! rule. Built-in rules are not in `customRules`, so no operation can reach them.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::{
    chat_update::{Change, UpdateError},
    custom_rules::{CustomRuleSpec, RULE_ID_PREFIX, compile_regex, parse_rule, rules_to_value},
    policy::PrivacyPolicy,
    rules::RuleSet,
};

pub(super) const OP_KEYS: [&str; 3] = ["addRule", "setRuleEnabled", "removeRule"];
const MAX_RULE_OPS: usize = 3;
const MAX_SAMPLES: usize = 5;
const MAX_SAMPLE_BYTES: usize = 500;
const BAD_OP: &str = "a rule change has a missing, unknown or invalid field";
const BAD_SAMPLES: &str =
    "samples need 1 to 5 'match' and 1 to 5 'noMatch' texts of at most 500 bytes each";
const NO_RULE: &str = "no custom rule with this id; built-in rules cannot be changed from chat";

/// What the user sees of the rule a change is about.
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct RuleDetail {
    keywords: Vec<String>,
    regex: String,
    category: &'static str,
    samples: Vec<SampleResult>,
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct SampleResult {
    text: String,
    /// Whether the rule should match this text.
    expected: bool,
    matched: bool,
}

/// Texts to test a new rule with. They are never stored.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Samples {
    #[serde(rename = "match")]
    hits: Vec<String>,
    #[serde(rename = "noMatch")]
    misses: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Toggle {
    id: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Removal {
    id: String,
}

enum RuleOp {
    Add(CustomRuleSpec, Samples),
    SetEnabled(Toggle),
    Remove(Removal),
}

impl RuleOp {
    fn id(&self) -> &str {
        match self {
            Self::Add(spec, _) => &spec.id,
            Self::SetEnabled(toggle) => &toggle.id,
            Self::Remove(removal) => &removal.id,
        }
    }
}

/// A rule operation already made on the merged settings, still to be tested and shown.
pub(super) struct Edit {
    spec: CustomRuleSpec,
    before: &'static str,
    after: &'static str,
    weakens: bool,
    samples: Option<Samples>,
}

fn typed<T: DeserializeOwned>(value: &Value, reason: &'static str) -> Result<T, UpdateError> {
    T::deserialize(value).map_err(|_| UpdateError::Rejected(reason))
}

fn parse_add(value: &Value) -> Result<RuleOp, UpdateError> {
    let mut rule = value.clone();
    let samples = rule
        .as_object_mut()
        .and_then(|object| object.remove("samples"))
        .unwrap_or_default();
    let spec = parse_rule(&rule).map_err(|error| UpdateError::Rejected(error.reason))?;
    if compile_regex(&spec.regex).is_some_and(|regex| regex.is_match("")) {
        return Err(UpdateError::Rejected("regex must not match empty text"));
    }
    let samples: Samples = typed(&samples, BAD_SAMPLES)?;
    let bounded = |list: &[String]| {
        (1..=MAX_SAMPLES).contains(&list.len())
            && list.iter().all(|text| text.len() <= MAX_SAMPLE_BYTES)
    };
    if !bounded(&samples.hits) || !bounded(&samples.misses) {
        return Err(UpdateError::Rejected(BAD_SAMPLES));
    }
    Ok(RuleOp::Add(spec, samples))
}

/// The operations of a patch. Each key holds one operation or a list of them.
fn parse_ops(patch: &Value) -> Result<Vec<RuleOp>, UpdateError> {
    let mut ops: Vec<RuleOp> = Vec::new();
    for key in OP_KEYS {
        let Some(value) = patch.get(key) else {
            continue;
        };
        let items = value
            .as_array()
            .map_or(std::slice::from_ref(value), Vec::as_slice);
        for item in items {
            let op = match key {
                "addRule" => parse_add(item)?,
                "setRuleEnabled" => RuleOp::SetEnabled(typed(item, BAD_OP)?),
                _ => RuleOp::Remove(typed(item, BAD_OP)?),
            };
            if ops.iter().any(|other| other.id() == op.id()) {
                return Err(UpdateError::Rejected(
                    "only one change per rule in one proposal",
                ));
            }
            ops.push(op);
        }
    }
    if ops.len() > MAX_RULE_OPS {
        return Err(UpdateError::Rejected(
            "at most 3 rule changes in one proposal",
        ));
    }
    Ok(ops)
}

fn state(enabled: bool) -> &'static str {
    if enabled { "enabled" } else { "disabled" }
}

fn position(list: &[Value], id: &str) -> Result<usize, UpdateError> {
    list.iter()
        .position(|rule| rule["id"] == id)
        .ok_or(UpdateError::Rejected(NO_RULE))
}

fn stored_spec(rule: &Value) -> Result<CustomRuleSpec, UpdateError> {
    parse_rule(rule).map_err(|error| UpdateError::Rejected(error.reason))
}

/// Makes one operation on the rule list. `None` when the rule is already that way.
fn run_op(list: &mut Vec<Value>, op: RuleOp) -> Result<Option<Edit>, UpdateError> {
    let edit = match op {
        RuleOp::Add(spec, samples) => {
            list.push(rules_to_value(std::slice::from_ref(&spec))[0].take());
            Edit {
                before: "absent",
                after: state(spec.enabled),
                weakens: false,
                samples: Some(samples),
                spec,
            }
        }
        RuleOp::SetEnabled(Toggle { id, enabled }) => {
            let index = position(list, &id)?;
            let spec = stored_spec(&list[index])?;
            if spec.enabled == enabled {
                return Ok(None);
            }
            list[index]["enabled"] = enabled.into();
            Edit {
                before: state(spec.enabled),
                after: state(enabled),
                weakens: !enabled,
                samples: None,
                spec,
            }
        }
        RuleOp::Remove(Removal { id }) => {
            let spec = stored_spec(&list.remove(position(list, &id)?))?;
            Edit {
                before: state(spec.enabled),
                after: "removed",
                weakens: true,
                samples: None,
                spec,
            }
        }
    };
    Ok(Some(edit))
}

/// Makes the patch's rule operations on `merged`, whose stored rule list already passed the
/// strict parse. The caller checks the resulting policy.
pub(super) fn edit_rules(merged: &mut Value, patch: &Value) -> Result<Vec<Edit>, UpdateError> {
    let ops = parse_ops(patch)?;
    if ops.is_empty() {
        return Ok(Vec::new());
    }
    let mut list = merged
        .get("customRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut edits = Vec::new();
    for op in ops {
        edits.extend(run_op(&mut list, op)?);
    }
    merged["customRules"] = json!(list);
    Ok(edits)
}

/// Runs the samples through the matcher of `/api/privacy/scan`, with `spec` as the only
/// custom rule, so a disabled rule is tested too and no other rule can hide a hit.
fn test_samples(
    policy: &PrivacyPolicy,
    spec: &CustomRuleSpec,
    samples: Samples,
) -> Vec<SampleResult> {
    let mut candidate = policy.clone();
    candidate.custom_rules = vec![CustomRuleSpec {
        enabled: true,
        ..spec.clone()
    }];
    let rules = RuleSet::from_policy(&candidate);
    let rule_id = format!("{RULE_ID_PREFIX}{}", spec.id);
    let hits = samples.hits.into_iter().map(|text| (text, true));
    let misses = samples.misses.into_iter().map(|text| (text, false));
    hits.chain(misses)
        .map(|(text, expected)| {
            // Uncached: a sample must not stay in the scan cache.
            let matched = rules
                .scan_text_uncached(&text)
                .iter()
                .any(|hit| *hit.rule_id == *rule_id);
            SampleResult {
                text,
                expected,
                matched,
            }
        })
        .collect()
}

/// The diff entry of an edit. A new rule must pass all its samples under `policy`.
pub(super) fn rule_change(edit: Edit, policy: &PrivacyPolicy) -> Result<Change, UpdateError> {
    let samples = match edit.samples {
        Some(samples) => test_samples(policy, &edit.spec, samples),
        None => Vec::new(),
    };
    if samples
        .iter()
        .any(|sample| sample.matched != sample.expected)
    {
        return Err(UpdateError::SampleMiss {
            id: edit.spec.id,
            samples,
        });
    }
    Ok(Change {
        field: format!("customRules.{}", edit.spec.id),
        before: edit.before.to_owned(),
        after: edit.after.to_owned(),
        weakens: edit.weakens,
        rule: Some(RuleDetail {
            keywords: edit.spec.keywords,
            regex: edit.spec.regex,
            category: edit.spec.category.as_str(),
            samples,
        }),
    })
}
