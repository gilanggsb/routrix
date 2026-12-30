//! Privacy tools for the dashboard chat. The read tools run here. Output lists the user's
//! custom rules. Allowlist entries and rule overrides are counts only, never their text or ids.
//! `privacy_update` is only defined here: see `chat_update`.

use std::fmt;

use serde_json::{Map, Value, json};

use super::{
    chat_update::UPDATE_TOOL,
    custom_rules::rules_to_value,
    policy::{Action, PrivacyPolicy},
};
use crate::{features::usage::chat_tool::ToolDef, shared::db_core::Database};

const GUIDE: &str = include_str!("chat_guide.md");
/// Each topic is a `## <topic>` section of the guide.
const TOPICS: [&str; 7] = [
    "modes",
    "categories",
    "actions",
    "onGuardFailure",
    "try-it",
    "findings",
    "how-to-set",
];

#[derive(Debug, PartialEq)]
pub(crate) enum PrivacyToolError {
    UnknownTool,
    BadArgs(&'static str),
    Db,
    BadPolicy,
}

impl fmt::Display for PrivacyToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTool => f.write_str("unknown tool"),
            Self::BadArgs(why) => write!(f, "invalid arguments: {why}"),
            Self::Db => f.write_str("privacy settings are unavailable"),
            Self::BadPolicy => {
                f.write_str("saved privacy settings are invalid, save them on the Privacy page")
            }
        }
    }
}

pub(crate) fn privacy_tool_definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "privacy_guide",
            description: "Explains the privacy firewall settings in plain words and where to change them. Without a topic it lists the topics.",
            parameters: json!({"type": "object", "properties": {
                "topic": {"type": "string", "enum": TOPICS}
            }}),
        },
        ToolDef {
            name: "privacy_settings",
            description: "The current privacy firewall settings, with the user's custom rules. Allowed values and rule overrides are counts only.",
            parameters: json!({"type": "object", "properties": {}}),
        },
        update_definition(),
    ]
}

/// The custom rule operations, in the shape `chat_update_rules` accepts.
fn rule_op_properties() -> Value {
    let ops = |properties: Value, required: &[&str]| {
        json!({"type": "array", "maxItems": 3, "items": {"type": "object",
            "properties": properties, "required": required, "additionalProperties": false}})
    };
    let id = json!({"type": "string", "description": "Lowercase letters, digits, '-' or '_', at most 40"});
    let texts = json!({"type": "array", "minItems": 1, "maxItems": 5,
        "items": {"type": "string", "description": "At most 500 bytes"}});
    let categories: Vec<_> = PrivacyPolicy::default()
        .categories
        .into_keys()
        .map(|category| category.as_str())
        .collect();
    let rule = json!({
        "id": id,
        "keywords": {"type": "array", "minItems": 1, "maxItems": 20, "items": {"type": "string",
            "description": "3 to 100 characters. The regex only runs when a keyword is in the text"}},
        "regex": {"type": "string", "description": "At most 500 bytes, must not match empty text"},
        "category": {"type": "string", "enum": categories},
        "enabled": {"type": "boolean"},
        "samples": {"type": "object", "properties": {"match": texts, "noMatch": texts},
            "required": ["match", "noMatch"], "additionalProperties": false}
    });
    json!({
        "addRule": ops(rule, &["id", "keywords", "regex", "category", "samples"]),
        "setRuleEnabled": ops(
            json!({"id": id, "enabled": {"type": "boolean"}}), &["id", "enabled"]),
        "removeRule": ops(json!({"id": id}), &["id"])
    })
}

fn update_definition() -> ToolDef {
    let action = json!({"type": "string", "enum": ["log_only", "redact", "block"]});
    let mut properties = rule_op_properties();
    properties["mode"] = action.clone();
    properties["categories"] = json!({"type": "object", "additionalProperties": {
        "type": "object", "properties": {"action": action}, "required": ["action"]}});
    properties["onGuardFailure"] = json!({"type": "string", "enum": ["fail_closed", "fail_open"]});
    ToolDef {
        name: UPDATE_TOOL,
        description: "Proposes a change to the privacy settings. Nothing is saved until the user allows it. Category ids: email, phone, nik, card, ip, person, address, credential, secret. A mode change does not change a category that has its own action, so set those in categories too. Make one call with all the changes. It can also add, enable, disable or remove custom rules, at most 3 rule changes per call; to edit a rule, remove it and add it under a new id. Read privacy_guide topic how-to-set before adding a rule. If a call is refused, never say the change was or will be made.",
        parameters: json!({"type": "object", "properties": properties}),
    }
}

fn topic_arg(args_json: &str) -> Result<Option<String>, PrivacyToolError> {
    if args_json.trim().is_empty() {
        return Ok(None);
    }
    let args = match serde_json::from_str::<Value>(args_json) {
        Ok(Value::Object(map)) => map,
        Ok(Value::Null) => Map::new(),
        _ => return Err(PrivacyToolError::BadArgs("arguments must be a JSON object")),
    };
    match args.get("topic") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(topic)) => Ok(Some(topic.clone())),
        Some(_) => Err(PrivacyToolError::BadArgs("expected a string")),
    }
}

fn guide_section(topic: &str) -> Option<&'static str> {
    GUIDE.split("\n## ").skip(1).find_map(|section| {
        let (title, body) = section.split_once('\n')?;
        (title.trim() == topic).then(|| body.trim())
    })
}

fn guide_json(args_json: &str) -> Result<Value, PrivacyToolError> {
    let topic = topic_arg(args_json)?;
    let found = topic
        .as_deref()
        .and_then(|topic| Some((topic, guide_section(topic)?)));
    Ok(match found {
        Some((topic, text)) => json!({"topic": topic, "text": text}),
        None => json!({"topics": TOPICS}),
    })
}

/// Action per category as the gateway applies it. In mode `off` nothing is checked.
fn category_actions(policy: &PrivacyPolicy) -> Map<String, Value> {
    PrivacyPolicy::default()
        .categories
        .into_keys()
        .map(|category| {
            let action = policy.action_for(category).map_or("off", Action::as_str);
            (category.as_str().to_owned(), Value::from(action))
        })
        .collect()
}

async fn settings_json(db: &Database) -> Result<Value, PrivacyToolError> {
    let settings = db
        .get_settings_projected()
        .await
        .map_err(|_| PrivacyToolError::Db)?;
    let (policy, _) = PrivacyPolicy::from_settings_lenient(&settings)
        .map_err(|()| PrivacyToolError::BadPolicy)?;
    Ok(json!({
        "mode": policy.mode.as_str(),
        "categories": category_actions(&policy),
        "onGuardFailure": policy.on_guard_failure.as_str(),
        "nerEnabled": policy.ner.enabled,
        "customRulesCount": policy.custom_rules.len(),
        "customRules": rules_to_value(&policy.custom_rules),
        "allowlistCounts": {
            "literals": policy.controls.allowlist.literals.len(),
            "regex": policy.controls.allowlist.regex.len(),
        },
        "disabledRulesCount": policy.controls.disabled_rules.len(),
        "ruleActionsCount": policy.controls.rule_actions.len(),
    }))
}

pub(crate) async fn run_privacy_tool(
    db: &Database,
    name: &str,
    args_json: &str,
) -> Result<Value, PrivacyToolError> {
    match name {
        "privacy_guide" => guide_json(args_json),
        "privacy_settings" => settings_json(db).await,
        _ => Err(PrivacyToolError::UnknownTool),
    }
}
