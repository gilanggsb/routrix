//! Per-model capabilities, family and last test result, kept as JSON in the `kv`
//! table under the `model_meta` scope and keyed by the routed model ID.

use serde_json::{Map, Value, json};
use sqlx::Row;

use crate::shared::db_core::{Database, DbError};

const SCOPE: &str = "model_meta";

/// Every capability, in display order.
pub(crate) const CAPABILITIES: [&str; 5] = ["chat", "reasoning", "vision", "audio", "embedding"];

/// The model ID without its provider or vendor segments, lowercased.
fn base_name(model: &str) -> String {
    model
        .rsplit('/')
        .next()
        .unwrap_or(model)
        .to_ascii_lowercase()
}

fn is_o_series(name: &str) -> bool {
    ["o1", "o3", "o4"].iter().any(|series| {
        name.strip_prefix(series)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    })
}

/// Capabilities guessed from the model ID.
pub(crate) fn capabilities_from_id(model: &str) -> Vec<&'static str> {
    let name = base_name(model);
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| name.starts_with(prefix));
    if starts(&["embedding", "text-embedding"]) {
        vec!["embedding"]
    } else if starts(&["whisper", "tts"]) || name.contains("audio") {
        vec!["audio"]
    } else if is_o_series(&name)
        || starts(&["deepseek-r"])
        || name.contains("reasoning")
        || name.contains("thinking")
    {
        vec!["chat", "reasoning"]
    } else if starts(&["gpt-4o", "gpt-4.1", "claude-", "gemini-"]) {
        vec!["chat", "vision"]
    } else {
        vec!["chat"]
    }
}

/// Capabilities stated by one upstream `/models` item (OpenRouter and Gemini
/// shapes). `None` when the item says nothing about them.
pub(crate) fn capabilities_from_metadata(item: &Value) -> Option<Vec<&'static str>> {
    let list = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_ascii_lowercase)
                    .collect()
            })
            .unwrap_or_default()
    };
    let inputs = list(&item["architecture"]["input_modalities"]);
    let outputs = list(&item["architecture"]["output_modalities"]);
    let parameters = list(&item["supported_parameters"]);
    let methods = list(&item["supportedGenerationMethods"]);

    if !methods.is_empty() {
        if methods.iter().any(|method| method == "generatecontent") {
            // Gemini says nothing about modalities, so the ID rules fill them in.
            return None;
        }
        return methods
            .iter()
            .any(|method| method.starts_with("embed"))
            .then(|| vec!["embedding"]);
    }
    if inputs.is_empty() && outputs.is_empty() && parameters.is_empty() {
        return None;
    }
    if outputs.iter().any(|kind| kind.starts_with("embedding")) {
        return Some(vec!["embedding"]);
    }
    let has = |kinds: &[String], kind: &str| kinds.iter().any(|item| item == kind);
    let mut found = vec!["chat"];
    if parameters
        .iter()
        .any(|name| name == "reasoning" || name == "include_reasoning")
    {
        found.push("reasoning");
    }
    if has(&inputs, "image") {
        found.push("vision");
    }
    if has(&inputs, "audio") || has(&outputs, "audio") {
        found.push("audio");
    }
    Some(found)
}

/// The group a model is listed under.
pub(crate) fn family_from_id(model: &str) -> String {
    let name = base_name(model);
    if name.starts_with("claude") {
        "Claude".to_owned()
    } else if name.starts_with("gpt-") || name == "gpt" || is_o_series(&name) {
        "GPT".to_owned()
    } else if name.starts_with("gemini") {
        "Gemini".to_owned()
    } else if name.starts_with("deepseek") {
        "DeepSeek".to_owned()
    } else if name.starts_with("glm") {
        "GLM".to_owned()
    } else if name.starts_with("kimi") || name.starts_with("moonshot") {
        "Kimi".to_owned()
    } else {
        "Others".to_owned()
    }
}

/// The stored record of `model`, with missing fields derived from the ID.
/// `family` is always recomputed so older cached group labels stay current.
fn complete(model: &str, stored: Option<Value>) -> Value {
    let mut record = match stored {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    record
        .entry("capabilities")
        .or_insert_with(|| json!(capabilities_from_id(model)));
    record.insert("family".to_owned(), json!(family_from_id(model)));
    record.entry("lastTest").or_insert(Value::Null);
    Value::Object(record)
}

impl Database {
    /// Meta of every model in `models`, keyed by model ID.
    pub(crate) async fn model_meta_for(
        &self,
        models: impl IntoIterator<Item = &str>,
    ) -> Result<Map<String, Value>, DbError> {
        let rows = sqlx::query("SELECT key, value FROM kv WHERE scope = ?")
            .bind(SCOPE)
            .fetch_all(&self.pool)
            .await?;
        let mut stored: std::collections::HashMap<String, Value> = rows
            .into_iter()
            .filter_map(|row| {
                let value = serde_json::from_str(&row.get::<String, _>("value")).ok()?;
                Some((row.get::<String, _>("key"), value))
            })
            .collect();
        let mut out = Map::new();
        for model in models {
            if !out.contains_key(model) {
                out.insert(model.to_owned(), complete(model, stored.remove(model)));
            }
        }
        Ok(out)
    }

    /// Writes `fields` over the record of `model`, keeping its other fields.
    async fn merge_model_meta(&self, model: &str, fields: Value) -> Result<(), DbError> {
        // `json_patch` merges in one statement, so parallel writes cannot drop a field.
        let encoded = serde_json::to_string(&complete(model, None).as_object().map(|derived| {
            let mut record = derived.clone();
            record.remove("lastTest");
            if let Some(fields) = fields.as_object() {
                record.extend(fields.clone());
            }
            record
        }))
        .map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT INTO kv (scope, key, value) VALUES (?, ?, ?)
             ON CONFLICT (scope, key) DO UPDATE SET value = json_patch(value, ?)",
        )
        .bind(SCOPE)
        .bind(model)
        .bind(encoded)
        .bind(fields.to_string())
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub(crate) async fn set_model_capabilities(
        &self,
        model: &str,
        capabilities: &[&str],
    ) -> Result<(), DbError> {
        self.merge_model_meta(model, json!({ "capabilities": capabilities }))
            .await
    }

    /// Records a test of a registered model. Unknown model IDs are ignored.
    pub(crate) async fn record_model_test(
        &self,
        model: &str,
        at: &str,
        error: Option<&str>,
    ) -> Result<(), DbError> {
        let known = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM kv WHERE (scope IN ('model_aliases', 'custom_models') AND key = ?)
             OR (scope = 'model_aliases' AND value = ?)",
        )
        .bind(model)
        .bind(model)
        .fetch_one(&self.pool)
        .await?;
        if known == 0 {
            return Ok(());
        }
        let test = json!({ "ok": error.is_none(), "at": at, "error": error.unwrap_or_default() });
        self.merge_model_meta(model, json!({ "lastTest": test }))
            .await
    }

    pub(crate) async fn delete_model_meta(&self, model: &str) -> Result<(), DbError> {
        sqlx::query("DELETE FROM kv WHERE scope = ? AND key = ?")
            .bind(SCOPE)
            .bind(model)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_follow_the_id_rules() {
        let cases: [(&str, &[&str]); 8] = [
            ("oa/text-embedding-3-large", &["embedding"]),
            ("whisper-1", &["audio"]),
            ("gpt-4o-audio-preview", &["audio"]),
            ("oa/o3-mini", &["chat", "reasoning"]),
            ("deepseek-r1", &["chat", "reasoning"]),
            ("openrouter/openai/gpt-4.1", &["chat", "vision"]),
            ("claude-sonnet-4-20250514", &["chat", "vision"]),
            ("llama-3.3-70b", &["chat"]),
        ];
        for (model, expected) in cases {
            assert_eq!(capabilities_from_id(model), expected, "{model}");
        }
    }

    #[test]
    fn metadata_wins_over_the_id() {
        let openrouter = json!({
            "architecture": { "input_modalities": ["text", "image", "audio"] },
            "supported_parameters": ["reasoning"]
        });
        assert_eq!(
            capabilities_from_metadata(&openrouter),
            Some(vec!["chat", "reasoning", "vision", "audio"])
        );
        let embed = json!({ "supportedGenerationMethods": ["embedContent"] });
        assert_eq!(capabilities_from_metadata(&embed), Some(vec!["embedding"]));
        let gemini = json!({ "supportedGenerationMethods": ["generateContent"] });
        assert_eq!(capabilities_from_metadata(&gemini), None);
        assert_eq!(capabilities_from_metadata(&json!({ "id": "x" })), None);
    }

    #[test]
    fn families_group_by_base_name() {
        for (model, family) in [
            ("oa/gpt-4.1-mini", "GPT"),
            ("gpt-4o-2024-08-06", "GPT"),
            ("openrouter/openai/gpt-5", "GPT"),
            ("o4-mini", "GPT"),
            ("o3-mini", "GPT"),
            ("claude-3-5-haiku-20241022", "Claude"),
            ("google/gemini-2.5-pro", "Gemini"),
            ("deepseek/deepseek-r1", "DeepSeek"),
            ("zhipu/glm-4.5", "GLM"),
            ("moonshotai/kimi-k2", "Kimi"),
            ("moonshot-v1-8k", "Kimi"),
            ("text-embedding-3-large", "Others"),
            ("llama-3.3-70b", "Others"),
        ] {
            assert_eq!(family_from_id(model), family, "{model}");
        }
    }
}
