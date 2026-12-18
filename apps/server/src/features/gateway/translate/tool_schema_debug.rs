//! Opt-in local allowlist-only tracing for tool schema and tool-call argument presence.
//!
//! Enabled only when `ROUTRIX_DEBUG_TOOL_SCHEMA=1`. Never logs prompts, headers,
//! credentials, raw payloads, actual session IDs, or argument values, and never mutates
//! requests or responses.

use serde_json::{Value, json};

use crate::stream::SseFrame;

use super::{FormatLabel, NormalizedChatRequest, NormalizedTool};

pub const DEBUG_TOOL_SCHEMA_ENV: &str = "ROUTRIX_DEBUG_TOOL_SCHEMA";

const ALLOWLIST_TOOL_NAMES: &[&str] = &["subagent", "task", "explore", "researcher"];
const ALLOWLIST_PARAM_FIELDS: &[&str] = &["agent", "description", "prompt", "model", "sessionID"];
const MAX_SSE_ARG_BYTES: usize = 64 * 1024;

pub(crate) fn is_enabled() -> bool {
    is_enabled_from_value(std::env::var(DEBUG_TOOL_SCHEMA_ENV).ok().as_deref())
}

fn is_enabled_from_value(raw: Option<&str>) -> bool {
    raw == Some("1")
}

fn format_name(fmt: FormatLabel) -> &'static str {
    match fmt {
        FormatLabel::OpenAi => "chat",
        FormatLabel::Claude => "claude",
        FormatLabel::OpenAiResponses => "responses",
    }
}

fn allowlisted_tool_label(name: &str) -> &'static str {
    ALLOWLIST_TOOL_NAMES
        .iter()
        .copied()
        .find(|allowed| *allowed == name)
        .unwrap_or("other")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StrictStatus {
    Absent,
    False,
    True,
}

impl StrictStatus {
    fn from_option(val: Option<bool>) -> Self {
        match val {
            Some(true) => Self::True,
            Some(false) => Self::False,
            None => Self::Absent,
        }
    }

    fn from_value(val: Option<&Value>) -> Self {
        Self::from_option(val.and_then(Value::as_bool))
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::False => "false",
            Self::True => "true",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolSchemaSummary {
    pub(crate) tool_label: &'static str,
    pub(crate) strict: StrictStatus,
    pub(crate) required: Vec<&'static str>,
    pub(crate) optional: Vec<&'static str>,
    pub(crate) session_id_pattern_present: bool,
}

impl ToolSchemaSummary {
    fn to_json(&self) -> Value {
        json!({
            "tool": self.tool_label,
            "strict": self.strict.as_str(),
            "required": self.required,
            "optional": self.optional,
            "sessionID_pattern_present": self.session_id_pattern_present,
        })
    }
}

fn should_trace_tool(name: &str, params: &Value) -> bool {
    if ALLOWLIST_TOOL_NAMES.contains(&name) {
        return true;
    }
    params
        .get("properties")
        .and_then(Value::as_object)
        .is_some_and(|props| props.contains_key("model") || props.contains_key("sessionID"))
}

fn summarize_tool_schema(
    name: &str,
    strict: StrictStatus,
    params: &Value,
) -> Option<ToolSchemaSummary> {
    if !should_trace_tool(name, params) {
        return None;
    }
    let props = params.get("properties").and_then(Value::as_object);
    let raw_required: Vec<&str> = params
        .get("required")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();

    let mut required = Vec::new();
    let mut optional = Vec::new();
    for &field in ALLOWLIST_PARAM_FIELDS {
        let in_required = raw_required.contains(&field);
        let in_props = props.is_some_and(|map| map.contains_key(field));
        if in_required {
            required.push(field);
        } else if in_props {
            optional.push(field);
        }
    }

    let session_id_pattern_present = props
        .and_then(|map| map.get("sessionID"))
        .and_then(|s| s.get("pattern"))
        .and_then(Value::as_str)
        .is_some_and(|p| !p.is_empty());

    Some(ToolSchemaSummary {
        tool_label: allowlisted_tool_label(name),
        strict,
        required,
        optional,
        session_id_pattern_present,
    })
}

fn extract_raw_tool_summaries(format: FormatLabel, body: &Value) -> Vec<ToolSchemaSummary> {
    let Some(arr) = body.get("tools").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            match format {
                FormatLabel::OpenAi => {
                    let func = obj.get("function").and_then(Value::as_object)?;
                    let name = func.get("name").and_then(Value::as_str)?;
                    let strict = StrictStatus::from_value(func.get("strict"));
                    let params = func.get("parameters").unwrap_or(&Value::Null);
                    summarize_tool_schema(name, strict, params)
                }
                FormatLabel::OpenAiResponses => {
                    let src = obj
                        .get("function")
                        .and_then(Value::as_object)
                        .unwrap_or(obj);
                    let name = src.get("name").and_then(Value::as_str)?;
                    let strict =
                        StrictStatus::from_value(src.get("strict").or_else(|| obj.get("strict")));
                    let params = src.get("parameters").unwrap_or(&Value::Null);
                    summarize_tool_schema(name, strict, params)
                }
                FormatLabel::Claude => {
                    let name = obj.get("name").and_then(Value::as_str)?;
                    let strict = StrictStatus::from_value(obj.get("strict"));
                    let params = obj.get("input_schema").unwrap_or(&Value::Null);
                    summarize_tool_schema(name, strict, params)
                }
            }
        })
        .collect()
}

fn extract_normalized_tool_summaries(tools: &[NormalizedTool]) -> Vec<ToolSchemaSummary> {
    tools
        .iter()
        .filter_map(|tool| {
            summarize_tool_schema(
                &tool.name,
                StrictStatus::from_option(tool.strict),
                &tool.parameters,
            )
        })
        .collect()
}

pub(crate) fn format_request_trace(
    enabled: bool,
    from: FormatLabel,
    to: FormatLabel,
    inbound: &Value,
    normalized: &NormalizedChatRequest,
    outbound: &Value,
) -> Option<String> {
    if !enabled {
        return None;
    }
    let inbound_tools = extract_raw_tool_summaries(from, inbound);
    let normalized_tools = extract_normalized_tool_summaries(&normalized.tools);
    let outbound_tools = extract_raw_tool_summaries(to, outbound);
    if inbound_tools.is_empty() && normalized_tools.is_empty() && outbound_tools.is_empty() {
        return None;
    }
    let payload = json!({
        "kind": "request_tool_schema",
        "from": format_name(from),
        "to": format_name(to),
        "inbound": inbound_tools.iter().map(ToolSchemaSummary::to_json).collect::<Vec<_>>(),
        "normalized": normalized_tools.iter().map(ToolSchemaSummary::to_json).collect::<Vec<_>>(),
        "outbound": outbound_tools.iter().map(ToolSchemaSummary::to_json).collect::<Vec<_>>(),
    });
    Some(format!("[debug] tool_schema {payload}"))
}

pub(crate) fn maybe_emit_request_trace(
    from: FormatLabel,
    to: FormatLabel,
    inbound: &Value,
    normalized: &NormalizedChatRequest,
    outbound: &Value,
) {
    if let Some(line) = format_request_trace(is_enabled(), from, to, inbound, normalized, outbound)
    {
        eprintln!("{line}");
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolArgsSummary {
    pub(crate) tool_label: &'static str,
    pub(crate) parse_ok: bool,
    pub(crate) model_present: bool,
    pub(crate) model_empty_placeholder: bool,
    pub(crate) session_id_present: bool,
    pub(crate) session_id_placeholder: bool,
}

impl ToolArgsSummary {
    fn to_json(&self) -> Value {
        json!({
            "tool": self.tool_label,
            "parse_ok": self.parse_ok,
            "model_present": self.model_present,
            "model_empty_placeholder": self.model_empty_placeholder,
            "sessionID_present": self.session_id_present,
            "sessionID_placeholder": self.session_id_placeholder,
        })
    }
}

fn summarize_args_value(name: &str, parsed: Option<&Value>) -> ToolArgsSummary {
    let Some(obj) = parsed.and_then(Value::as_object) else {
        return ToolArgsSummary {
            tool_label: allowlisted_tool_label(name),
            parse_ok: false,
            model_present: false,
            model_empty_placeholder: false,
            session_id_present: false,
            session_id_placeholder: false,
        };
    };
    let model_val = obj.get("model");
    let model_present = model_val.is_some();
    let model_empty_placeholder = model_val
        .and_then(Value::as_str)
        .is_some_and(|s| s.trim().is_empty());

    let session_val = obj.get("sessionID");
    let session_id_present = session_val.is_some();
    let session_id_placeholder = session_val
        .and_then(Value::as_str)
        .is_some_and(|s| s.trim().is_empty() || s == "ses");

    ToolArgsSummary {
        tool_label: allowlisted_tool_label(name),
        parse_ok: true,
        model_present,
        model_empty_placeholder,
        session_id_present,
        session_id_placeholder,
    }
}

fn summarize_args_str(name: &str, raw_args: &str) -> ToolArgsSummary {
    let parsed = serde_json::from_str::<Value>(raw_args).ok();
    summarize_args_value(name, parsed.as_ref())
}

fn extract_response_tool_args(format: FormatLabel, body: &Value) -> Vec<ToolArgsSummary> {
    let mut out = Vec::new();
    match format {
        FormatLabel::OpenAi => {
            let Some(choices) = body.get("choices").and_then(Value::as_array) else {
                return out;
            };
            for choice in choices {
                let Some(calls) = choice
                    .get("message")
                    .and_then(|m| m.get("tool_calls"))
                    .and_then(Value::as_array)
                else {
                    continue;
                };
                for tc in calls {
                    let Some(func) = tc.get("function").and_then(Value::as_object) else {
                        continue;
                    };
                    let name = func.get("name").and_then(Value::as_str).unwrap_or("");
                    let args = func.get("arguments").and_then(Value::as_str).unwrap_or("");
                    out.push(summarize_args_str(name, args));
                }
            }
        }
        FormatLabel::OpenAiResponses => {
            let Some(items) = body.get("output").and_then(Value::as_array) else {
                return out;
            };
            for item in items {
                if item.get("type").and_then(Value::as_str) != Some("function_call") {
                    continue;
                }
                let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                let args = item.get("arguments").and_then(Value::as_str).unwrap_or("");
                out.push(summarize_args_str(name, args));
            }
        }
        FormatLabel::Claude => {
            let Some(blocks) = body.get("content").and_then(Value::as_array) else {
                return out;
            };
            for block in blocks {
                if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                    continue;
                }
                let name = block.get("name").and_then(Value::as_str).unwrap_or("");
                out.push(summarize_args_value(name, block.get("input")));
            }
        }
    }
    out
}

pub(crate) fn format_response_trace(
    enabled: bool,
    from: FormatLabel,
    to: FormatLabel,
    before: &Value,
    after: &Value,
) -> Option<String> {
    if !enabled {
        return None;
    }
    let before_calls = extract_response_tool_args(from, before);
    let after_calls = extract_response_tool_args(to, after);
    if before_calls.is_empty() && after_calls.is_empty() {
        return None;
    }
    let payload = json!({
        "kind": "response_tool_args",
        "from": format_name(from),
        "to": format_name(to),
        "before": before_calls.iter().map(ToolArgsSummary::to_json).collect::<Vec<_>>(),
        "after": after_calls.iter().map(ToolArgsSummary::to_json).collect::<Vec<_>>(),
    });
    Some(format!("[debug] tool_schema {payload}"))
}

pub(crate) fn maybe_emit_response_trace(
    from: FormatLabel,
    to: FormatLabel,
    before: &Value,
    after: &Value,
) {
    if let Some(line) = format_response_trace(is_enabled(), from, to, before, after) {
        eprintln!("{line}");
    }
}

#[derive(Default)]
struct SseToolCallBuffer {
    index: usize,
    name: String,
    args: String,
    truncated: bool,
}

impl SseToolCallBuffer {
    fn push_args(&mut self, delta: &str) {
        if self.truncated {
            return;
        }
        if self.args.len().saturating_add(delta.len()) > MAX_SSE_ARG_BYTES {
            self.truncated = true;
            return;
        }
        self.args.push_str(delta);
    }

    fn set_final_args_if_empty(&mut self, full: &str) {
        if self.args.is_empty() && !self.truncated {
            self.push_args(full);
        }
    }

    fn summarize(&self) -> ToolArgsSummary {
        if self.truncated {
            return summarize_args_value(&self.name, None);
        }
        summarize_args_str(&self.name, &self.args)
    }
}

fn slot_mut(calls: &mut Vec<SseToolCallBuffer>, index: usize) -> &mut SseToolCallBuffer {
    if let Some(pos) = calls.iter().position(|c| c.index == index) {
        return &mut calls[pos];
    }
    calls.push(SseToolCallBuffer {
        index,
        ..Default::default()
    });
    calls.last_mut().expect("just pushed")
}

fn observe_sse_frame(format: FormatLabel, frame: &SseFrame, calls: &mut Vec<SseToolCallBuffer>) {
    if frame.is_done() {
        return;
    }
    let Ok(val) = serde_json::from_str::<Value>(&frame.data) else {
        return;
    };
    match format {
        FormatLabel::OpenAi => {
            let Some(delta_calls) = val
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|c| c.first())
                .and_then(|c| c.get("delta"))
                .and_then(|d| d.get("tool_calls"))
                .and_then(Value::as_array)
            else {
                return;
            };
            for tc in delta_calls {
                let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let slot = slot_mut(calls, idx);
                if let Some(func) = tc.get("function").and_then(Value::as_object) {
                    if let Some(name) = func.get("name").and_then(Value::as_str)
                        && !name.is_empty()
                    {
                        slot.name = name.to_owned();
                    }
                    if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                        slot.push_args(args);
                    }
                }
            }
        }
        FormatLabel::OpenAiResponses => {
            let kind = frame
                .event
                .as_deref()
                .or_else(|| val.get("type").and_then(Value::as_str))
                .unwrap_or("");
            match kind {
                "response.output_item.added" | "response.output_item.done" => {
                    let idx = val.get("output_index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let Some(item) = val.get("item").and_then(Value::as_object) else {
                        return;
                    };
                    if item.get("type").and_then(Value::as_str) != Some("function_call") {
                        return;
                    }
                    let slot = slot_mut(calls, idx);
                    if let Some(name) = item.get("name").and_then(Value::as_str)
                        && !name.is_empty()
                    {
                        slot.name = name.to_owned();
                    }
                    if let Some(args) = item.get("arguments").and_then(Value::as_str)
                        && !args.is_empty()
                    {
                        slot.set_final_args_if_empty(args);
                    }
                }
                "response.function_call_arguments.delta" => {
                    let idx = val.get("output_index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    if let Some(delta) = val.get("delta").and_then(Value::as_str) {
                        slot_mut(calls, idx).push_args(delta);
                    }
                }
                "response.function_call_arguments.done" => {
                    let idx = val.get("output_index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    if let Some(args) = val.get("arguments").and_then(Value::as_str)
                        && !args.is_empty()
                    {
                        slot_mut(calls, idx).set_final_args_if_empty(args);
                    }
                }
                _ => {}
            }
        }
        FormatLabel::Claude => {
            let kind = frame
                .event
                .as_deref()
                .or_else(|| val.get("type").and_then(Value::as_str))
                .unwrap_or("");
            match kind {
                "content_block_start" => {
                    let idx = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let Some(blk) = val.get("content_block").and_then(Value::as_object) else {
                        return;
                    };
                    if blk.get("type").and_then(Value::as_str) != Some("tool_use") {
                        return;
                    }
                    let slot = slot_mut(calls, idx);
                    if let Some(name) = blk.get("name").and_then(Value::as_str) {
                        slot.name = name.to_owned();
                    }
                }
                "content_block_delta" => {
                    let idx = val.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let Some(delta) = val.get("delta").and_then(Value::as_object) else {
                        return;
                    };
                    if delta.get("type").and_then(Value::as_str) == Some("input_json_delta")
                        && let Some(part) = delta.get("partial_json").and_then(Value::as_str)
                    {
                        slot_mut(calls, idx).push_args(part);
                    }
                }
                _ => {}
            }
        }
    }
}

pub(crate) struct SseToolArgsTraceAccumulator {
    upstream_format: FormatLabel,
    client_format: FormatLabel,
    before_calls: Vec<SseToolCallBuffer>,
    after_calls: Vec<SseToolCallBuffer>,
}

impl SseToolArgsTraceAccumulator {
    pub(crate) fn new_if_enabled(
        upstream_format: FormatLabel,
        client_format: FormatLabel,
    ) -> Option<Self> {
        Self::new_with_flag(is_enabled(), upstream_format, client_format)
    }

    fn new_with_flag(
        enabled: bool,
        upstream_format: FormatLabel,
        client_format: FormatLabel,
    ) -> Option<Self> {
        enabled.then(|| Self {
            upstream_format,
            client_format,
            before_calls: Vec::new(),
            after_calls: Vec::new(),
        })
    }

    pub(crate) fn observe_before(&mut self, frame: &SseFrame) {
        observe_sse_frame(self.upstream_format, frame, &mut self.before_calls);
    }

    pub(crate) fn observe_after(&mut self, frame: &SseFrame) {
        observe_sse_frame(self.client_format, frame, &mut self.after_calls);
    }

    pub(crate) fn finish_and_format(self) -> Option<String> {
        if self.before_calls.is_empty() && self.after_calls.is_empty() {
            return None;
        }
        let before: Vec<Value> = self
            .before_calls
            .iter()
            .map(|c| c.summarize().to_json())
            .collect();
        let after: Vec<Value> = self
            .after_calls
            .iter()
            .map(|c| c.summarize().to_json())
            .collect();
        let payload = json!({
            "kind": "sse_response_tool_args",
            "from": format_name(self.upstream_format),
            "to": format_name(self.client_format),
            "before": before,
            "after": after,
        });
        Some(format!("[debug] tool_schema {payload}"))
    }

    pub(crate) fn finish_and_emit(self) {
        if let Some(line) = self.finish_and_format() {
            eprintln!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::gateway::translate::{
        StreamTranslatorState, request_parse::parse_request, request_render::render_request,
        translate_request, translate_sse_event,
    };

    fn fixture_chat_request(strict: Option<bool>) -> Value {
        let mut func = serde_json::Map::new();
        func.insert("name".to_owned(), json!("subagent"));
        func.insert("description".to_owned(), json!("Run subagent"));
        func.insert(
            "parameters".to_owned(),
            json!({
                "type": "object",
                "properties": {
                    "agent": { "type": "string" },
                    "description": { "type": "string" },
                    "prompt": { "type": "string" },
                    "model": { "type": "string" },
                    "sessionID": { "type": "string", "pattern": "^ses" },
                    "secret_custom_field": { "type": "string" }
                },
                "required": ["agent", "description", "prompt"]
            }),
        );
        if let Some(s) = strict {
            func.insert("strict".to_owned(), json!(s));
        }
        json!({
            "model": "gpt-4o",
            "messages": [{ "role": "user", "content": "SUPER_SECRET_USER_PROMPT_123" }],
            "tools": [{ "type": "function", "function": Value::Object(func) }]
        })
    }

    #[test]
    fn flag_defaults_off_and_only_enables_for_exact_one() {
        assert!(!is_enabled_from_value(None));
        assert!(!is_enabled_from_value(Some("")));
        assert!(!is_enabled_from_value(Some("0")));
        assert!(!is_enabled_from_value(Some("true")));
        assert!(is_enabled_from_value(Some("1")));
    }

    #[test]
    fn disabled_flag_emits_no_trace_and_does_not_mutate_request() {
        let inbound = fixture_chat_request(Some(false));
        let inbound_snapshot = inbound.clone();
        let normalized = parse_request(FormatLabel::OpenAi, &inbound).unwrap();
        let outbound = render_request(FormatLabel::OpenAiResponses, &normalized);

        assert_eq!(
            format_request_trace(
                false,
                FormatLabel::OpenAi,
                FormatLabel::OpenAiResponses,
                &inbound,
                &normalized,
                &outbound,
            ),
            None
        );
        assert_eq!(inbound, inbound_snapshot);

        let translated =
            translate_request(FormatLabel::OpenAi, FormatLabel::OpenAiResponses, &inbound).unwrap();
        assert_eq!(translated, outbound);
    }

    #[test]
    fn enabled_request_trace_logs_only_allowlist_metadata_never_prompts_or_unknown_fields() {
        let inbound = fixture_chat_request(Some(false));
        let normalized = parse_request(FormatLabel::OpenAi, &inbound).unwrap();
        let outbound = render_request(FormatLabel::OpenAiResponses, &normalized);

        let line = format_request_trace(
            true,
            FormatLabel::OpenAi,
            FormatLabel::OpenAiResponses,
            &inbound,
            &normalized,
            &outbound,
        )
        .expect("trace line should be emitted when enabled");

        assert!(!line.contains("SUPER_SECRET_USER_PROMPT_123"));
        assert!(!line.contains("secret_custom_field"));
        assert!(!line.contains("^ses"));

        let json_part = line
            .strip_prefix("[debug] tool_schema ")
            .expect("prefixed debug line");
        let parsed: Value = serde_json::from_str(json_part).unwrap();
        assert_eq!(parsed["kind"], "request_tool_schema");
        assert_eq!(parsed["from"], "chat");
        assert_eq!(parsed["to"], "responses");

        assert_eq!(parsed["inbound"][0]["tool"], "subagent");
        assert_eq!(parsed["inbound"][0]["strict"], "false");
        assert_eq!(
            parsed["inbound"][0]["required"],
            json!(["agent", "description", "prompt"])
        );
        assert_eq!(
            parsed["inbound"][0]["optional"],
            json!(["model", "sessionID"])
        );
        assert_eq!(parsed["inbound"][0]["sessionID_pattern_present"], true);

        assert_eq!(parsed["normalized"][0]["strict"], "false");
        assert_eq!(parsed["normalized"][0]["sessionID_pattern_present"], true);

        assert_eq!(parsed["outbound"][0]["strict"], "false");
        assert_eq!(
            parsed["outbound"][0]["required"],
            json!(["agent", "description", "prompt"])
        );
        assert_eq!(
            parsed["outbound"][0]["optional"],
            json!(["model", "sessionID"])
        );
        assert_eq!(parsed["outbound"][0]["sessionID_pattern_present"], true);
    }

    #[test]
    fn response_trace_logs_only_booleans_never_argument_values_or_session_ids() {
        let before = json!({
            "id": "resp_1",
            "model": "gpt-4o",
            "output": [{
                "type": "function_call",
                "call_id": "call_1",
                "name": "explore",
                "arguments": "{\"agent\":\"explore\",\"description\":\"SECRET_DESC\",\"prompt\":\"SECRET_PROMPT\",\"model\":\"\",\"sessionID\":\"ses\"}"
            }]
        });
        let after = json!({
            "id": "resp_1",
            "object": "chat.completion",
            "model": "gpt-4o",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": "",
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {
                            "name": "explore",
                            "arguments": "{\"agent\":\"explore\",\"description\":\"SECRET_DESC\",\"prompt\":\"SECRET_PROMPT\",\"model\":\"gpt-4o-secret\",\"sessionID\":\"ses_actual_real_999\"}"
                        }
                    }]
                },
                "finish_reason": "tool_calls"
            }]
        });

        assert_eq!(
            format_response_trace(
                false,
                FormatLabel::OpenAiResponses,
                FormatLabel::OpenAi,
                &before,
                &after,
            ),
            None
        );

        let line = format_response_trace(
            true,
            FormatLabel::OpenAiResponses,
            FormatLabel::OpenAi,
            &before,
            &after,
        )
        .expect("response trace emitted");

        assert!(!line.contains("SECRET_DESC"));
        assert!(!line.contains("SECRET_PROMPT"));
        assert!(!line.contains("gpt-4o-secret"));
        assert!(!line.contains("ses_actual_real_999"));

        let parsed: Value =
            serde_json::from_str(line.strip_prefix("[debug] tool_schema ").unwrap()).unwrap();
        assert_eq!(parsed["before"][0]["tool"], "explore");
        assert_eq!(parsed["before"][0]["model_present"], true);
        assert_eq!(parsed["before"][0]["model_empty_placeholder"], true);
        assert_eq!(parsed["before"][0]["sessionID_present"], true);
        assert_eq!(parsed["before"][0]["sessionID_placeholder"], true);

        assert_eq!(parsed["after"][0]["tool"], "explore");
        assert_eq!(parsed["after"][0]["model_present"], true);
        assert_eq!(parsed["after"][0]["model_empty_placeholder"], false);
        assert_eq!(parsed["after"][0]["sessionID_present"], true);
        assert_eq!(parsed["after"][0]["sessionID_placeholder"], false);
    }

    #[test]
    fn sse_accumulator_traces_before_and_after_without_argument_leakage() {
        assert!(
            SseToolArgsTraceAccumulator::new_with_flag(
                false,
                FormatLabel::OpenAiResponses,
                FormatLabel::OpenAi,
            )
            .is_none()
        );

        let mut acc = SseToolArgsTraceAccumulator::new_with_flag(
            true,
            FormatLabel::OpenAiResponses,
            FormatLabel::OpenAi,
        )
        .expect("enabled accumulator");

        let frames = vec![
            SseFrame {
                event: Some("response.output_item.added".to_owned()),
                data: json!({
                    "type": "response.output_item.added",
                    "output_index": 0,
                    "item": { "type": "function_call", "call_id": "call_1", "name": "researcher" }
                })
                .to_string(),
                id: None,
                retry: None,
            },
            SseFrame {
                event: Some("response.function_call_arguments.delta".to_owned()),
                data: json!({
                    "type": "response.function_call_arguments.delta",
                    "output_index": 0,
                    "item_id": "call_1",
                    "delta": "{\"agent\":\"researcher\",\"prompt\":\"PRIVATE_BODY\",\"model\":\"\",\"sessionID\":\"ses\"}"
                })
                .to_string(),
                id: None,
                retry: None,
            },
        ];

        let mut state = StreamTranslatorState::default();
        for frame in &frames {
            acc.observe_before(frame);
            for out_frame in translate_sse_event(
                FormatLabel::OpenAiResponses,
                FormatLabel::OpenAi,
                frame,
                &mut state,
            ) {
                acc.observe_after(&out_frame);
            }
        }

        let line = acc.finish_and_format().expect("sse trace emitted");
        assert!(!line.contains("PRIVATE_BODY"));
        let parsed: Value =
            serde_json::from_str(line.strip_prefix("[debug] tool_schema ").unwrap()).unwrap();
        assert_eq!(parsed["kind"], "sse_response_tool_args");
        assert_eq!(parsed["before"][0]["tool"], "researcher");
        assert_eq!(parsed["before"][0]["model_present"], true);
        assert_eq!(parsed["before"][0]["model_empty_placeholder"], true);
        assert_eq!(parsed["before"][0]["sessionID_present"], true);
        assert_eq!(parsed["before"][0]["sessionID_placeholder"], true);
        assert_eq!(parsed["after"][0]["tool"], "researcher");
        assert_eq!(parsed["after"][0]["model_present"], true);
        assert_eq!(parsed["after"][0]["model_empty_placeholder"], true);
        assert_eq!(parsed["after"][0]["sessionID_present"], true);
        assert_eq!(parsed["after"][0]["sessionID_placeholder"], true);
    }
}
