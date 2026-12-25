//! The labels asked of the model, and how a score becomes a finding category.

use std::sync::Arc;

use ner_engine::LabelSet;

use super::address_cues::RULE_CUE;
use super::config::NerThresholds;
use crate::features::privacy::{
    policy::{Action, PrivacyPolicy},
    types::{Category, FieldPath, Finding},
};

/// Words the model was trained on (chosen in the T1 spike).
pub const LABEL_PERSON: &str = "person name";
pub const LABEL_ADDRESS: &str = "full address";

pub const RULE_PERSON: &str = "ner-person";
pub const RULE_ADDRESS: &str = "ner-address";

pub fn label_set() -> LabelSet {
    LabelSet::new([LABEL_PERSON, LABEL_ADDRESS])
}

/// Every rule id NER can produce, with its category. The address cues need no model, but
/// they are NER rules to the admin, so they count here.
const NER_RULES: [(Category, &str); 3] = [
    (Category::Person, RULE_PERSON),
    (Category::Address, RULE_ADDRESS),
    (Category::Address, RULE_CUE),
];

/// What `policy` does with a hit of this rule. `None` for a disabled rule (it never reports).
fn resolved_action(policy: &PrivacyPolicy, category: Category, rule: &str) -> Option<Action> {
    if policy.controls.disabled_rules.contains(rule) {
        return None;
    }
    let finding = Finding {
        category,
        rule_id: Arc::from(rule),
        field: FieldPath::new(),
        range: 0..0,
    };
    policy.action_for_finding(&finding)
}

/// True when a rule the model produces resolves to `redact` under `policy`. The guard rescan
/// runs the model only then; the address cues need no model.
pub fn model_redacts(policy: &PrivacyPolicy) -> bool {
    NER_RULES[..2]
        .iter()
        .any(|(category, rule)| resolved_action(policy, *category, rule) == Some(Action::Redact))
}

/// True when every NER rule resolves to `log_only` or off under this request's effective
/// policy (key override, `ruleActions` and category). A NER failure then never lowers the
/// protection of the request, so it continues with the regex result.
pub fn ner_best_effort(policy: &PrivacyPolicy) -> bool {
    NER_RULES.iter().all(|(category, rule)| {
        !matches!(
            resolved_action(policy, *category, rule),
            Some(Action::Redact | Action::Block)
        )
    })
}

/// Category and rule id of a model label whose score reaches the threshold of that label.
pub fn classify(
    label: &str,
    score: f32,
    thresholds: &NerThresholds,
) -> Option<(Category, Arc<str>)> {
    match label {
        LABEL_PERSON if score >= thresholds.person() => {
            Some((Category::Person, Arc::from(RULE_PERSON)))
        }
        LABEL_ADDRESS if score >= thresholds.address() => {
            Some((Category::Address, Arc::from(RULE_ADDRESS)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_map_to_categories_with_their_own_threshold() {
        let t = NerThresholds::default();
        assert_eq!(
            classify(LABEL_PERSON, 0.5, &t).map(|(c, _)| c),
            Some(Category::Person)
        );
        assert_eq!(classify(LABEL_PERSON, 0.49, &t), None);
        assert_eq!(
            classify(LABEL_ADDRESS, 0.3, &t).map(|(c, _)| c),
            Some(Category::Address)
        );
        assert_eq!(classify(LABEL_ADDRESS, 0.29, &t), None);
        assert_eq!(classify("other", 0.99, &t), None);
    }
}
