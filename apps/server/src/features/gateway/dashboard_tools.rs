//! Server-side usage and privacy tool loop for the dashboard chat.
//!
//! Every round goes through `execute_gateway_chat`, so the privacy firewall scans the
//! tool results like any other message. The caller's `stream` flag picks the mode of
//! every upstream round: streaming clients are served by [`stream`].

mod stream;

use std::sync::Arc;

use axum::{
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_stream::StreamExt;

use crate::{
    db::{ApiKeyAccessRecord, Database},
    features::{
        privacy::chat_tool::{privacy_tool_definitions, run_privacy_tool},
        usage::{
            chat_approval::{ApprovalSigner, ApprovalToken},
            chat_tool::{
                AliasMap, ERROR_DETAIL_TOOL, ErrorDetail, find_error_detail, request_ref_arg,
                run_usage_tool, usage_tool_definitions,
            },
        },
    },
    keys::ExternalKeyProvider,
    routes,
    shared::http::{ProductionState, monitoring::IngressMetadata},
};

use super::{executor::execute_gateway_chat, executor_io::remask_preview, translate::FormatLabel};

/// Tool rounds per turn. After this many, the model must answer without tools.
pub(crate) const MAX_TOOL_ROUNDS: usize = 4;
const MAX_ROUND_BYTES: usize = 4 * 1024 * 1024;
const TOOLS_UNSUPPORTED_NOTICE: &str =
    "This model or provider does not accept tools, so the usage tool was skipped.";
const FORCED_FINAL_PROMPT: &str =
    "Tool limit reached. Do not call more tools. Answer now with the data you already have.";
const ROUND_LIMIT_NOTICE: &str = "Usage tool round limit reached. The answer may be incomplete.";
const APPROVAL_REJECTED: &str = "The approval is invalid or expired. Ask again.";
const RESUMED_CALL_ID: &str = "call_routrix_approval";

/// The user's answer to an approval frame.
#[derive(Deserialize)]
pub(super) struct ApprovalAnswer {
    token: String,
    allow: bool,
}

/// The tool sets one turn may offer and run.
#[derive(Clone, Copy)]
pub(super) struct ToolAccess {
    pub(super) usage: bool,
    pub(super) privacy: bool,
}

fn setting_on(settings: &Value, key: &str) -> bool {
    settings.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// True only when the client asked for it and the global setting allows it.
pub(super) fn usage_access_enabled(settings: &Value, attach_usage: bool) -> bool {
    attach_usage && setting_on(settings, "chatUsageAccess")
}

/// True only when the client asked for it and the global setting allows it.
pub(super) fn privacy_access_enabled(settings: &Value, attach_privacy: bool) -> bool {
    attach_privacy && setting_on(settings, "chatPrivacyAccess")
}

fn is_privacy_tool(name: &str) -> bool {
    privacy_tool_definitions()
        .iter()
        .any(|def| def.name == name)
}

/// Owned, so a streamed turn can keep calling the gateway after the response started.
pub(super) struct DashboardChat {
    pub(super) state: ProductionState,
    pub(super) db: Arc<Database>,
    pub(super) keys: Arc<dyn ExternalKeyProvider>,
    pub(super) api_key: Option<ApiKeyAccessRecord>,
    pub(super) headers: HeaderMap,
    pub(super) ingress: IngressMetadata,
    /// Binds an approval to the dashboard session that was asked.
    pub(super) session: Vec<u8>,
}

impl DashboardChat {
    async fn call(&self, body: Value) -> Response {
        execute_gateway_chat(
            &self.state,
            &self.db,
            self.keys.as_ref(),
            self.api_key.as_ref(),
            FormatLabel::OpenAi,
            &self.headers,
            self.ingress.clone(),
            body,
            routes::DASHBOARD_CHAT_COMPLETIONS,
        )
        .await
    }
}

fn tool_specs(access: ToolAccess) -> Value {
    let mut definitions = Vec::new();
    if access.usage {
        definitions.extend(usage_tool_definitions());
    }
    if access.privacy {
        definitions.extend(privacy_tool_definitions());
    }
    Value::Array(
        definitions
            .into_iter()
            .map(|def| {
                json!({"type": "function", "function": {
                    "name": def.name,
                    "description": def.description,
                    "parameters": def.parameters,
                }})
            })
            .collect(),
    )
}

fn sse_frame(value: &Value) -> String {
    format!("data: {value}\n\n")
}

fn routrix_frame(payload: Value) -> String {
    sse_frame(&json!({ "routrix": payload }))
}

/// Statuses a provider answers with when it does not take `tools`.
fn rejects_tools(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::BAD_REQUEST
            | StatusCode::NOT_FOUND
            | StatusCode::UNSUPPORTED_MEDIA_TYPE
            | StatusCode::UNPROCESSABLE_ENTITY
            | StatusCode::NOT_IMPLEMENTED
    )
}

/// The answer for a non-streaming client: the upstream JSON, plus the alias table.
fn final_json(
    mut last: Value,
    aliases: &AliasMap,
    notices: &[&str],
    approval: Option<Value>,
) -> Response {
    let entries = aliases.entries();
    if !entries.is_empty() || !notices.is_empty() || approval.is_some() {
        last["routrix"] = json!({ "aliases": entries, "notices": notices });
    }
    if let Some(approval) = approval {
        last["routrix"]["approval"] = approval;
    }
    (StatusCode::OK, axum::Json(last)).into_response()
}

/// The content and status of a finished tool call.
fn tool_result(result: Result<Value, impl ToString>) -> (String, &'static str) {
    match result {
        Ok(value) => (value.to_string(), "done"),
        Err(error) => (json!({"error": error.to_string()}).to_string(), "error"),
    }
}

/// The conversation of one turn as it grows over the tool rounds.
struct Turn {
    body: Value,
    messages: Vec<Value>,
    aliases: AliasMap,
    access: ToolAccess,
    signer: Option<ApprovalSigner>,
    /// The request the user already answered for, with the tool result of that answer.
    answered: Option<(String, String)>,
}

impl Turn {
    fn request(&self, forced_final: bool, stream: bool) -> Value {
        let mut request = self.body.clone();
        request["messages"] = Value::Array(self.messages.clone());
        request["stream"] = Value::Bool(stream);
        request["tools"] = tool_specs(self.access);
        if forced_final {
            // The gateway does not carry `tool_choice`, so ask in plain words.
            if let Some(list) = request["messages"].as_array_mut() {
                list.push(json!({"role": "user", "content": FORCED_FINAL_PROMPT}));
            }
        }
        request
    }

    /// Runs one tool call, adds its result to the conversation and returns its status.
    async fn run_call(&mut self, db: &Database, call: &Value) -> &'static str {
        let id = call["id"].as_str().unwrap_or_default();
        let name = call["function"]["name"].as_str().unwrap_or_default();
        let args = call["function"]["arguments"].as_str().unwrap_or("{}");
        // A model can name a tool it was not offered, so access is checked again here.
        let (content, status) = if is_privacy_tool(name) {
            if self.access.privacy {
                tool_result(run_privacy_tool(db, name, args).await)
            } else {
                tool_result(Err("unknown tool"))
            }
        } else if !self.access.usage {
            tool_result(Err("unknown tool"))
        } else if name == ERROR_DETAIL_TOOL {
            self.error_detail_result(args)
        } else {
            tool_result(run_usage_tool(db, name, args, &mut self.aliases).await)
        };
        self.messages
            .push(json!({"role": "tool", "tool_call_id": id, "content": content}));
        status
    }

    /// An error detail call that did not pause the turn: answered before, or unknown.
    fn error_detail_result(&self, args: &str) -> (String, &'static str) {
        match &self.answered {
            Some((answered, content)) if request_ref_arg(args).as_ref() == Some(answered) => {
                (content.clone(), "done")
            }
            _ => {
                let error = "no stored error body for this requestRef";
                (json!({ "error": error }).to_string(), "error")
            }
        }
    }

    /// The approval frame, when this round asks for an error body that the user has not
    /// answered for. The turn then ends here.
    async fn approval_request(&self, chat: &DashboardChat, calls: &[Value]) -> Option<Value> {
        let signer = self.signer.as_ref()?;
        let answered = self.answered.as_ref().map(|(request_ref, _)| request_ref);
        for call in calls {
            if call["function"]["name"] != ERROR_DETAIL_TOOL {
                continue;
            }
            let args = call["function"]["arguments"].as_str().unwrap_or("{}");
            let Some(request_ref) = request_ref_arg(args).filter(|r| Some(r) != answered) else {
                continue;
            };
            let Ok(Some(detail)) = find_error_detail(&chat.db, &self.aliases, &request_ref).await
            else {
                continue;
            };
            let token = signer.issue(&request_ref, &detail.id, chat.state.clock.now())?;
            return Some(
                json!({"type": "approval", "requestRef": request_ref, "token": token,
                "provider": detail.provider, "status": detail.status}),
            );
        }
        None
    }

    /// Checks the answer and adds the paused call with its result to the conversation.
    /// `None` rejects the answer.
    async fn resume(&mut self, chat: &DashboardChat, answer: &ApprovalAnswer) -> Option<()> {
        let token = ApprovalToken::parse(&answer.token)?;
        let request_ref = token.request_ref.to_owned();
        let detail = find_error_detail(&chat.db, &self.aliases, &request_ref)
            .await
            .ok()??;
        let used = &chat.state.used_approvals;
        let now = chat.state.clock.now();
        if !self.signer.as_ref()?.redeem(&token, &detail.id, now, used) {
            return None;
        }
        let content = if answer.allow {
            error_body_result(chat, &request_ref, detail).await
        } else {
            json!({"requestRef": request_ref, "denied": true,
                "message": "The user denied access to the error body."})
        }
        .to_string();
        let arguments = json!({ "requestRef": request_ref }).to_string();
        self.messages
            .push(json!({"role": "assistant", "content": null, "tool_calls": [
            {"id": RESUMED_CALL_ID, "type": "function",
             "function": {"name": ERROR_DETAIL_TOOL, "arguments": arguments}}]}));
        self.messages
            .push(json!({"role": "tool", "tool_call_id": RESUMED_CALL_ID, "content": content}));
        self.answered = Some((request_ref, content));
        Some(())
    }
}

/// The stored preview, masked again. Without the privacy rules nothing is shown.
async fn error_body_result(chat: &DashboardChat, request_ref: &str, detail: ErrorDetail) -> Value {
    let (Ok(privacy), Ok(known)) = (
        chat.state.privacy_active().await,
        chat.state.known_credentials().await,
    ) else {
        return json!({"error": "the error body is unavailable"});
    };
    let mut body = detail.body;
    remask_preview(&mut body, &privacy.rules, &known);
    json!({"requestRef": request_ref, "provider": detail.provider,
        "status": detail.status, "errorBody": body})
}

/// Runs the tool loop. `body` is the dashboard request with `attachUsage` and
/// `attachPrivacy` already removed.
pub(super) async fn run_tool_loop(
    chat: DashboardChat,
    body: Value,
    answer: Option<ApprovalAnswer>,
    access: ToolAccess,
) -> Response {
    let Some(messages) = body.get("messages").and_then(Value::as_array).cloned() else {
        return chat.call(body).await;
    };
    // Without a key the map stays empty-keyed and the tools fail closed.
    let (aliases, signer) = match chat.keys.active_key() {
        Ok(key) => (
            AliasMap::new(key.bytes()),
            ApprovalSigner::new(key.bytes(), &chat.session),
        ),
        Err(_) => (AliasMap::new(&[]), None),
    };
    let wants_stream = body.get("stream").and_then(Value::as_bool) == Some(true);
    let mut turn = Turn {
        body,
        messages,
        aliases,
        access,
        // Error body approvals belong to usage access.
        signer: signer.filter(|_| access.usage),
        answered: None,
    };
    if let Some(answer) = answer
        && turn.resume(&chat, &answer).await.is_none()
    {
        let error = json!({ "error": APPROVAL_REJECTED });
        return (StatusCode::FORBIDDEN, axum::Json(error)).into_response();
    }
    if wants_stream {
        stream::run(chat, turn).await
    } else {
        run_buffered(&chat, turn).await
    }
}

async fn run_buffered(chat: &DashboardChat, mut turn: Turn) -> Response {
    let mut notices: Vec<&str> = Vec::new();
    let mut round = 0usize;
    loop {
        let forced_final = round >= MAX_TOOL_ROUNDS;
        let response = chat.call(turn.request(forced_final, false)).await;
        let status = response.status();
        if !status.is_success() {
            if round == 0 && rejects_tools(status) {
                return plain_fallback(chat, turn.body, false).await;
            }
            return response;
        }
        let Ok(bytes) = to_bytes(response.into_body(), MAX_ROUND_BYTES).await else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        let Ok(mut reply) = serde_json::from_slice::<Value>(&bytes) else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        let message = reply["choices"][0]["message"].clone();
        let calls = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if calls.is_empty() || forced_final {
            if forced_final && !calls.is_empty() {
                notices.push(ROUND_LIMIT_NOTICE);
            }
            return final_json(reply, &turn.aliases, &notices, None);
        }
        if let Some(approval) = turn.approval_request(chat, &calls).await {
            reply["choices"][0] = json!({"index": 0, "finish_reason": "stop",
                "message": {"role": "assistant", "content": ""}});
            return final_json(reply, &turn.aliases, &notices, Some(approval));
        }
        turn.messages.push(message);
        for call in &calls {
            turn.run_call(&chat.db, call).await;
        }
        round += 1;
    }
}

/// The upstream refused `tools`: answer the plain question and say so.
async fn plain_fallback(chat: &DashboardChat, body: Value, wants_stream: bool) -> Response {
    let response = chat.call(body).await;
    if !response.status().is_success() {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    parts.headers.insert(
        "x-routrix-usage-tools",
        HeaderValue::from_static("unsupported"),
    );
    if !wants_stream {
        return Response::from_parts(parts, body);
    }
    let notice = Bytes::from(routrix_frame(
        json!({"type": "notice", "text": TOOLS_UNSUPPORTED_NOTICE}),
    ));
    let stream =
        tokio_stream::once(Ok::<Bytes, axum::Error>(notice)).chain(body.into_data_stream());
    Response::from_parts(parts, Body::from_stream(stream))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::{gateway::translate::parse_request, privacy::walk::walk_request};

    #[test]
    fn usage_access_needs_both_flags() {
        let on = json!({"chatUsageAccess": true});
        assert!(usage_access_enabled(&on, true));
        assert!(!usage_access_enabled(&on, false));
        assert!(!usage_access_enabled(
            &json!({"chatUsageAccess": false}),
            true
        ));
        assert!(!usage_access_enabled(&json!({}), true));
    }

    #[test]
    fn privacy_access_needs_both_flags() {
        let on = json!({"chatPrivacyAccess": true});
        assert!(privacy_access_enabled(&on, true));
        assert!(!privacy_access_enabled(&on, false));
        assert!(!privacy_access_enabled(
            &json!({"chatPrivacyAccess": false}),
            true
        ));
        assert!(!privacy_access_enabled(&json!({}), true));
    }

    #[test]
    fn tool_result_goes_through_firewall() {
        // The firewall scans the normalized request. A tool result must be one of the
        // texts it visits, or the loop would send unscanned data upstream.
        let body = json!({"model": "openai/m", "messages": [
            {"role": "user", "content": "q"},
            {"role": "assistant", "content": null, "tool_calls": [
                {"id": "call_1", "type": "function",
                 "function": {"name": "usage_stats", "arguments": "{}"}}]},
            {"role": "tool", "tool_call_id": "call_1", "content": "TOOL-RESULT-MARKER"}
        ], "tools": tool_specs(ToolAccess { usage: true, privacy: true })});
        let request = parse_request(FormatLabel::OpenAi, &body).unwrap();
        let mut seen = Vec::new();
        walk_request(&request, &mut |_, text| seen.push(text.to_owned()));
        assert!(seen.iter().any(|text| text == "TOOL-RESULT-MARKER"));
    }
}
