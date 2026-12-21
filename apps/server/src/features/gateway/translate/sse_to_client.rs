use serde_json::{Value, json};

use crate::{
    shared::console_log::{LogEntry, console_log},
    stream::SseFrame,
};

use super::{
    FormatLabel, StreamTranslatorState, extract_usage_tokens_with_cached,
    response::response_to_openai,
    sse_from_upstream::{done_frame, openai_chunk_frame},
};

fn sse_event(event: &str, data: Value) -> SseFrame {
    SseFrame {
        event: Some(event.to_owned()),
        data: data.to_string(),
        id: None,
        retry: None,
    }
}

/// Position of an OpenAI `tool_calls[]` entry and its fields, read once.
struct ToolDelta<'a> {
    index: usize,
    id: Option<&'a str>,
    name: Option<&'a str>,
    arguments: &'a str,
}

impl<'a> ToolDelta<'a> {
    fn parse(call: &'a Value) -> Self {
        let func = call.get("function");
        let text = |v: Option<&'a Value>| v.and_then(Value::as_str).filter(|s| !s.is_empty());
        Self {
            index: call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize,
            id: text(call.get("id")),
            name: text(func.and_then(|f| f.get("name"))),
            arguments: func
                .and_then(|f| f.get("arguments"))
                .and_then(Value::as_str)
                .unwrap_or(""),
        }
    }

    /// Same fallback as the non-stream path: a call with no id is named after its position.
    fn call_id(&self) -> String {
        self.id
            .map_or_else(|| format!("call_{}", self.index), str::to_owned)
    }
}

/// Log line for a tool call that ended with no name, so the client gets an empty one.
fn warn_nameless_tool(request_id: &str, call_index: usize) {
    let mut entry = LogEntry::warn(
        "gateway",
        format!("tool call {call_index} ended with no name; it is sent with an empty name"),
    );
    if !request_id.is_empty() {
        entry = entry.request_id(request_id);
    }
    console_log().push_stderr(entry);
}

/// The `delta.tool_calls` entries of one OpenAI chunk choice.
fn tool_deltas(choice: &Value) -> impl Iterator<Item = ToolDelta<'_>> {
    choice
        .get("delta")
        .and_then(|d| d.get("tool_calls"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(ToolDelta::parse)
}

fn delta_text(choice: &Value) -> Option<&str> {
    choice
        .get("delta")
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
}

fn first_choice(val: &Value) -> Option<&Value> {
    val.get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
}

// ---- Claude client ------------------------------------------------------------------------

/// One tool call of the Anthropic message being written.
#[derive(Debug)]
struct ClaudeTool {
    /// OpenAI `tool_calls[].index`.
    call_index: usize,
    id: String,
    name: String,
    /// Everything received so far, also while the block is not open.
    arguments: String,
    state: ToolState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolState {
    /// Seen, but no event sent: another block is open.
    Waiting,
    Open,
    Closed,
}

impl ClaudeTool {
    /// Arguments that already parse as JSON are finished: no delta of this call follows.
    fn arguments_complete(&self) -> bool {
        serde_json::from_str::<Value>(&self.arguments).is_ok()
    }
}

/// The content blocks of the Anthropic message being written. Anthropic streams need one
/// `content_block_start` and `content_block_stop` per block, a block can not be reopened, and
/// only one block is open at a time. Nothing is dropped to keep that:
/// - A tool call that starts while another block is open waits, with its data kept, and is
///   written once the open block has closed. Some OpenAI-compatible providers interleave tool
///   call deltas across indices, so this is not rare.
/// - Text that arrives while a tool block is still receiving arguments is held and written as
///   a new text block after it.
/// - A tool call is not started before its name is known. Its argument deltas are kept and
///   written right after the start. A call that never gets a name starts at `finish` with an
///   empty name, and a warn is logged.
///
/// The open tool block closes early when something waits and its own arguments are complete
/// JSON (no delta follows), so the usual one-call-after-another stream still flows live.
/// `finish` writes everything that is left.
#[derive(Debug, Default)]
pub(super) struct ClaudeBlocks {
    next_index: usize,
    /// The open block and, for a tool block, its position in `tools`.
    open: Option<(usize, Option<usize>)>,
    tools: Vec<ClaudeTool>,
    /// Text that arrived while a tool block was open.
    held_text: String,
    /// Gateway request id, for log lines.
    request_id: String,
}

impl ClaudeBlocks {
    pub(super) fn with_request_id(request_id: &str) -> Self {
        Self {
            request_id: request_id.to_owned(),
            ..Self::default()
        }
    }

    fn start(
        &mut self,
        tool: Option<usize>,
        content_block: Value,
        out: &mut Vec<SseFrame>,
    ) -> usize {
        let index = self.next_index;
        self.next_index += 1;
        self.open = Some((index, tool));
        out.push(sse_event(
            "content_block_start",
            json!({ "type": "content_block_start", "index": index, "content_block": content_block }),
        ));
        index
    }

    fn delta(index: usize, delta: Value, out: &mut Vec<SseFrame>) {
        out.push(sse_event(
            "content_block_delta",
            json!({ "type": "content_block_delta", "index": index, "delta": delta }),
        ));
    }

    fn text_delta(index: usize, text: &str, out: &mut Vec<SseFrame>) {
        Self::delta(index, json!({ "type": "text_delta", "text": text }), out);
    }

    fn push_text(&mut self, text: &str, out: &mut Vec<SseFrame>) {
        if let Some((index, None)) = self.open {
            Self::text_delta(index, text, out);
        } else {
            self.held_text.push_str(text);
        }
        self.advance(out);
    }

    fn push_tool(&mut self, call: &ToolDelta, out: &mut Vec<SseFrame>) {
        let position = match self.tools.iter().position(|t| t.call_index == call.index) {
            Some(position) => position,
            None => {
                self.tools.push(ClaudeTool {
                    call_index: call.index,
                    id: call.call_id(),
                    name: String::new(),
                    arguments: String::new(),
                    state: ToolState::Waiting,
                });
                self.tools.len() - 1
            }
        };
        let tool = &mut self.tools[position];
        if tool.name.is_empty() {
            if let Some(name) = call.name {
                if tool.state != ToolState::Waiting {
                    self.warn(&format!(
                        "tool call {} got its name after its block started; the name is lost",
                        call.index
                    ));
                }
                self.tools[position].name = name.to_owned();
            }
        }
        let tool = &mut self.tools[position];
        tool.arguments.push_str(call.arguments);
        // A waiting call is written later from `arguments`.
        match tool.state {
            ToolState::Open if !call.arguments.is_empty() => {
                if let Some((block, _)) = self.open {
                    let delta =
                        json!({ "type": "input_json_delta", "partial_json": call.arguments });
                    Self::delta(block, delta, out);
                }
            }
            ToolState::Closed if !call.arguments.is_empty() => self.warn(&format!(
                "tool call {} sent arguments after its block closed; they are lost",
                call.index
            )),
            _ => {}
        }
        self.advance(out);
    }

    fn warn(&self, message: &str) {
        let mut entry = LogEntry::warn("gateway", message);
        if !self.request_id.is_empty() {
            entry = entry.request_id(self.request_id.as_str());
        }
        console_log().push_stderr(entry);
    }

    /// The first waiting tool call that can start: its name is known.
    fn next_ready_tool(&self) -> Option<usize> {
        self.tools
            .iter()
            .position(|t| t.state == ToolState::Waiting && !t.name.is_empty())
    }

    /// Closes the open block when it is done and opens what waits: tool calls first, then
    /// held text.
    fn advance(&mut self, out: &mut Vec<SseFrame>) {
        loop {
            let tool = self.next_ready_tool();
            let has_text = !self.held_text.is_empty();
            let waiting = tool.is_some() || has_text;
            match self.open {
                Some((_, None)) if waiting => self.close(out),
                Some((_, Some(open))) if waiting && self.tools[open].arguments_complete() => {
                    self.close(out);
                }
                None => match tool {
                    Some(next) => self.open_tool(next, out),
                    None if has_text => self.open_held_text(out),
                    None => break,
                },
                Some(_) => break,
            }
        }
    }

    fn open_tool(&mut self, position: usize, out: &mut Vec<SseFrame>) {
        let tool = &mut self.tools[position];
        tool.state = ToolState::Open;
        if tool.name.is_empty() {
            warn_nameless_tool(&self.request_id, tool.call_index);
        }
        let content_block =
            json!({ "type": "tool_use", "id": tool.id, "name": tool.name, "input": {} });
        let arguments = tool.arguments.clone();
        let block = self.start(Some(position), content_block, out);
        if !arguments.is_empty() {
            let delta = json!({ "type": "input_json_delta", "partial_json": arguments });
            Self::delta(block, delta, out);
        }
    }

    fn open_held_text(&mut self, out: &mut Vec<SseFrame>) {
        let text = std::mem::take(&mut self.held_text);
        let block = self.start(None, json!({ "type": "text", "text": "" }), out);
        Self::text_delta(block, &text, out);
    }

    fn close(&mut self, out: &mut Vec<SseFrame>) {
        if let Some((index, tool)) = self.open.take() {
            if let Some(tool) = tool {
                self.tools[tool].state = ToolState::Closed;
            }
            out.push(sse_event(
                "content_block_stop",
                json!({ "type": "content_block_stop", "index": index }),
            ));
        }
    }

    /// End of the message: writes every waiting tool call (also one with no name) and the held text, then closes the last block.
    fn finish(&mut self, out: &mut Vec<SseFrame>) {
        loop {
            self.close(out);
            let waiting = self
                .tools
                .iter()
                .position(|t| t.state == ToolState::Waiting);
            if let Some(next) = waiting {
                self.open_tool(next, out);
            } else if !self.held_text.is_empty() {
                self.open_held_text(out);
            } else {
                break;
            }
        }
    }

    /// Some upstreams (Responses) end a turn with `stop` even when it carries tool calls.
    fn stop_reason(&self, finish: &str) -> &'static str {
        match finish {
            "tool_calls" => "tool_use",
            "length" => "max_tokens",
            _ if !self.tools.is_empty() => "tool_use",
            _ => "end_turn",
        }
    }
}

pub(super) fn openai_sse_to_claude(
    oa: &SseFrame,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    if oa.is_done() {
        return finish_frames_for(FormatLabel::Claude, state);
    }
    let Ok(val) = serde_json::from_str::<Value>(&oa.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !state.started {
        state.started = true;
        let id = val
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("msg_stream");
        let model = val.get("model").and_then(Value::as_str).unwrap_or("");
        out.push(sse_event(
            "message_start",
            json!({
                "type": "message_start",
                "message": { "id": id, "type": "message", "role": "assistant", "model": model }
            }),
        ));
    }
    if let Some(choice) = first_choice(&val) {
        append_openai_choice_to_claude(choice, &mut state.claude_blocks, &mut out);
    }
    out
}

fn append_openai_choice_to_claude(
    choice: &Value,
    blocks: &mut ClaudeBlocks,
    out: &mut Vec<SseFrame>,
) {
    if let Some(text) = delta_text(choice) {
        blocks.push_text(text, out);
    }
    for call in tool_deltas(choice) {
        blocks.push_tool(&call, out);
    }
    if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
        blocks.finish(out);
        out.push(sse_event(
            "message_delta",
            json!({ "type": "message_delta", "delta": { "stop_reason": blocks.stop_reason(finish) } }),
        ));
    }
}

// ---- Responses client ---------------------------------------------------------------------

#[derive(Debug)]
struct ToolItem {
    /// OpenAI `tool_calls[].index`.
    call_index: usize,
    output_index: usize,
    call_id: String,
    name: String,
    /// Everything received so far, also while the item is not announced.
    arguments: String,
    /// `output_item.added` was sent. `output_index` is only set then.
    announced: bool,
}

impl ToolItem {
    fn item(&self, status: &str) -> Value {
        self.item_with_arguments(status, &self.arguments)
    }

    fn item_with_arguments(&self, status: &str, arguments: &str) -> Value {
        json!({
            "type": "function_call",
            "id": self.call_id,
            "call_id": self.call_id,
            "name": self.name,
            "arguments": arguments,
            "status": status,
        })
    }
}

/// The assistant message item. It is the only message item and has one `output_text` part.
#[derive(Debug)]
struct MessageItem {
    output_index: usize,
    text: String,
}

impl MessageItem {
    const CONTENT_INDEX: usize = 0;

    fn id(&self) -> String {
        format!("msg_{}", self.output_index)
    }

    fn part(&self, text: &str) -> Value {
        json!({ "type": "output_text", "text": text, "annotations": [] })
    }

    fn item(&self, status: &str, content: Vec<Value>) -> Value {
        json!({
            "type": "message",
            "id": self.id(),
            "role": "assistant",
            "status": status,
            "content": content,
        })
    }

    /// Where an event about the text belongs.
    fn position(&self, event: &str) -> Value {
        json!({
            "type": event,
            "item_id": self.id(),
            "output_index": self.output_index,
            "content_index": Self::CONTENT_INDEX,
        })
    }

    fn started(&self, out: &mut Vec<SseFrame>) {
        out.push(sse_event(
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "output_index": self.output_index,
                "item": self.item("in_progress", Vec::new()),
            }),
        ));
        let mut added = self.position("response.content_part.added");
        added["part"] = self.part("");
        out.push(sse_event("response.content_part.added", added));
    }

    fn delta(&self, text: &str, out: &mut Vec<SseFrame>) {
        let mut delta = self.position("response.output_text.delta");
        delta["delta"] = json!(text);
        out.push(sse_event("response.output_text.delta", delta));
    }

    /// `output_text.done`, `content_part.done` and `output_item.done`, all with the full text.
    fn finished(&self, out: &mut Vec<SseFrame>) {
        let mut text_done = self.position("response.output_text.done");
        text_done["text"] = json!(self.text);
        out.push(sse_event("response.output_text.done", text_done));
        let mut part_done = self.position("response.content_part.done");
        part_done["part"] = self.part(&self.text);
        out.push(sse_event("response.content_part.done", part_done));
        out.push(sse_event(
            "response.output_item.done",
            json!({
                "type": "response.output_item.done",
                "output_index": self.output_index,
                "item": self.completed_item(),
            }),
        ));
    }

    fn completed_item(&self) -> Value {
        self.item("completed", vec![self.part(&self.text)])
    }
}

/// The output items of the Responses message being written. The text message and each tool
/// call get an `output_index` in the order they first appear, and every item is announced
/// (`output_item.added`) before its deltas. Events that carry a whole item (`.done`,
/// `response.completed`) are built from what was collected here.
#[derive(Debug, Default)]
pub(super) struct ResponsesItems {
    next_output_index: usize,
    message: Option<MessageItem>,
    tools: Vec<ToolItem>,
    /// Gateway request id, for log lines.
    request_id: String,
}

impl ResponsesItems {
    pub(super) fn with_request_id(request_id: &str) -> Self {
        Self {
            request_id: request_id.to_owned(),
            ..Self::default()
        }
    }

    fn next_index(&mut self) -> usize {
        let index = self.next_output_index;
        self.next_output_index += 1;
        index
    }

    fn push_text(&mut self, text: &str, out: &mut Vec<SseFrame>) {
        if self.message.is_none() {
            let message = MessageItem {
                output_index: self.next_index(),
                text: String::new(),
            };
            message.started(out);
            self.message = Some(message);
        }
        if let Some(message) = self.message.as_mut() {
            message.text.push_str(text);
            message.delta(text, out);
        }
    }

    /// A tool item is announced (`output_item.added`) once its name is known, so the client
    /// never sees a nameless item. Argument deltas that come earlier are kept and sent right
    /// after the announcement.
    fn push_tool(&mut self, call: &ToolDelta, out: &mut Vec<SseFrame>) {
        let position = match self.tools.iter().position(|t| t.call_index == call.index) {
            Some(position) => position,
            None => {
                self.tools.push(ToolItem {
                    call_index: call.index,
                    output_index: 0,
                    call_id: call.call_id(),
                    name: String::new(),
                    arguments: String::new(),
                    announced: false,
                });
                self.tools.len() - 1
            }
        };
        let item = &mut self.tools[position];
        if item.name.is_empty() {
            item.name = call.name.unwrap_or("").to_owned();
        }
        item.arguments.push_str(call.arguments);
        if item.announced {
            if !call.arguments.is_empty() {
                Self::arguments_delta(&self.tools[position], call.arguments, out);
            }
        } else if !item.name.is_empty() {
            self.announce(position, out);
        }
    }

    /// Sends `output_item.added` and the arguments kept so far.
    fn announce(&mut self, position: usize, out: &mut Vec<SseFrame>) {
        let output_index = self.next_index();
        let item = &mut self.tools[position];
        item.announced = true;
        item.output_index = output_index;
        out.push(sse_event(
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "output_index": item.output_index,
                "item": item.item_with_arguments("in_progress", ""),
            }),
        ));
        if !item.arguments.is_empty() {
            Self::arguments_delta(&self.tools[position], &self.tools[position].arguments, out);
        }
    }

    fn arguments_delta(item: &ToolItem, delta: &str, out: &mut Vec<SseFrame>) {
        out.push(sse_event(
            "response.function_call_arguments.delta",
            json!({
                "type": "response.function_call_arguments.delta",
                "item_id": item.call_id,
                "output_index": item.output_index,
                "delta": delta,
            }),
        ));
    }

    /// At the end of the message: announces every tool item that still has no name, with an
    /// empty name and a warn, so no arguments are lost.
    fn announce_nameless(&mut self, out: &mut Vec<SseFrame>) {
        for position in 0..self.tools.len() {
            if !self.tools[position].announced {
                warn_nameless_tool(&self.request_id, self.tools[position].call_index);
                self.announce(position, out);
            }
        }
    }

    /// `.done` events of every item, in `output_index` order.
    fn finish_items(&mut self, out: &mut Vec<SseFrame>) {
        self.announce_nameless(out);
        let mut done: Vec<(usize, Vec<SseFrame>)> = Vec::new();
        if let Some(message) = &self.message {
            let mut frames = Vec::new();
            message.finished(&mut frames);
            done.push((message.output_index, frames));
        }
        for item in &self.tools {
            done.push((
                item.output_index,
                vec![
                    sse_event(
                        "response.function_call_arguments.done",
                        json!({
                            "type": "response.function_call_arguments.done",
                            "item_id": item.call_id,
                            "output_index": item.output_index,
                            "arguments": item.arguments,
                        }),
                    ),
                    sse_event(
                        "response.output_item.done",
                        json!({
                            "type": "response.output_item.done",
                            "output_index": item.output_index,
                            "item": item.item("completed"),
                        }),
                    ),
                ],
            ));
        }
        done.sort_by_key(|(index, _)| *index);
        out.extend(done.into_iter().flat_map(|(_, frames)| frames));
    }

    /// The items for `response.completed.output`, in `output_index` order.
    fn output(&self) -> Vec<Value> {
        let mut items: Vec<(usize, Value)> = self
            .tools
            .iter()
            .map(|t| (t.output_index, t.item("completed")))
            .collect();
        if let Some(message) = &self.message {
            items.push((message.output_index, message.completed_item()));
        }
        items.sort_by_key(|(index, _)| *index);
        items.into_iter().map(|(_, item)| item).collect()
    }
}

pub(super) fn openai_sse_to_responses(
    oa: &SseFrame,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    if oa.is_done() {
        return finish_frames_for(FormatLabel::OpenAiResponses, state);
    }
    let Ok(val) = serde_json::from_str::<Value>(&oa.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !state.started {
        state.started = true;
        out.push(sse_event(
            "response.created",
            json!({
                "type": "response.created",
                "response": {
                    "id": val.get("id").and_then(Value::as_str).unwrap_or("resp_stream"),
                    "model": val.get("model").and_then(Value::as_str).unwrap_or(""),
                }
            }),
        ));
    }
    if let Some(choice) = first_choice(&val) {
        if let Some(text) = delta_text(choice) {
            state.responses_items.push_text(text, &mut out);
        }
        for call in tool_deltas(choice) {
            state.responses_items.push_tool(&call, &mut out);
        }
    }
    out
}

pub fn render_json_as_sse_frames(client_format: FormatLabel, client_json: &Value) -> Vec<SseFrame> {
    let openai =
        response_to_openai(client_format, client_json).unwrap_or_else(|_| client_json.clone());
    let id = openai
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("chatcmpl-single");
    let model = openai.get("model").and_then(Value::as_str).unwrap_or("");
    let choice = openai
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first());
    let text = choice
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let finish = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(Value::as_str)
        .unwrap_or("stop");
    let usage = openai.get("usage").cloned();
    let tool_calls = choice.map(message_tool_calls).unwrap_or_default();

    match client_format {
        FormatLabel::OpenAi => {
            if tool_calls.is_empty() {
                vec![
                    openai_chunk_frame(
                        id,
                        model,
                        json!({ "role": "assistant", "content": text }),
                        Some(finish),
                        usage,
                    ),
                    done_frame(),
                ]
            } else {
                let mut frames = Vec::new();
                let mut tool_delta = json!({ "tool_calls": tool_calls });
                if text.is_empty() {
                    tool_delta["role"] = json!("assistant");
                } else {
                    frames.push(openai_chunk_frame(
                        id,
                        model,
                        json!({ "role": "assistant", "content": text }),
                        None,
                        None,
                    ));
                }
                frames.push(openai_chunk_frame(
                    id,
                    model,
                    tool_delta,
                    Some("tool_calls"),
                    usage,
                ));
                frames.push(done_frame());
                frames
            }
        }
        FormatLabel::Claude => {
            render_claude_sse_frames(id, model, text, finish, &tool_calls, client_json)
        }
        FormatLabel::OpenAiResponses => {
            render_responses_sse_frames(id, model, text, &tool_calls, client_json)
        }
    }
}

/// `message.tool_calls` of a non-stream OpenAI choice, shaped as streamed `delta.tool_calls`.
fn message_tool_calls(choice: &Value) -> Vec<Value> {
    let calls = choice
        .get("message")
        .and_then(|m| m.get("tool_calls"))
        .and_then(Value::as_array);
    calls
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, call)| {
            let func = call.get("function");
            json!({
                "index": i,
                "id": call.get("id").cloned().unwrap_or_else(|| json!(format!("call_{i}"))),
                "type": "function",
                "function": {
                    "name": func.and_then(|f| f.get("name")).cloned().unwrap_or_else(|| json!("")),
                    "arguments": func.and_then(|f| f.get("arguments")).cloned().unwrap_or_else(|| json!("")),
                },
            })
        })
        .collect()
}

fn render_claude_sse_frames(
    id: &str,
    model: &str,
    text: &str,
    finish: &str,
    tool_calls: &[Value],
    client_json: &Value,
) -> Vec<SseFrame> {
    let (in_tok, out_tok, cached_tok) =
        extract_usage_tokens_with_cached(FormatLabel::Claude, client_json);
    let mut start_usage = serde_json::Map::new();
    start_usage.insert("input_tokens".to_owned(), json!(in_tok));
    start_usage.insert("output_tokens".to_owned(), json!(0));
    if cached_tok > 0 {
        start_usage.insert("cache_read_input_tokens".to_owned(), json!(cached_tok));
    }
    let mut out = vec![sse_event(
        "message_start",
        json!({
            "type": "message_start",
            "message": { "id": id, "type": "message", "role": "assistant", "model": model, "usage": Value::Object(start_usage) }
        }),
    )];
    let mut blocks = ClaudeBlocks::default();
    if !text.is_empty() || tool_calls.is_empty() {
        blocks.push_text(text, &mut out);
    }
    for call in tool_calls {
        blocks.push_tool(&ToolDelta::parse(call), &mut out);
    }
    blocks.finish(&mut out);
    out.push(sse_event(
        "message_delta",
        json!({
            "type": "message_delta",
            "delta": { "stop_reason": blocks.stop_reason(finish) },
            "usage": { "output_tokens": out_tok }
        }),
    ));
    out.push(sse_event("message_stop", json!({ "type": "message_stop" })));
    out
}

fn render_responses_sse_frames(
    id: &str,
    model: &str,
    text: &str,
    tool_calls: &[Value],
    client_json: &Value,
) -> Vec<SseFrame> {
    let mut out = vec![sse_event(
        "response.created",
        json!({ "type": "response.created", "response": { "id": id, "model": model } }),
    )];
    let mut items = ResponsesItems::default();
    if !text.is_empty() || tool_calls.is_empty() {
        items.push_text(text, &mut out);
    }
    for call in tool_calls {
        items.push_tool(&ToolDelta::parse(call), &mut out);
    }
    items.finish_items(&mut out);
    out.push(sse_event(
        "response.completed",
        json!({ "type": "response.completed", "response": client_json }),
    ));
    out
}

pub(super) fn finish_frames_for(
    to: FormatLabel,
    state: &mut StreamTranslatorState,
) -> Vec<SseFrame> {
    match to {
        FormatLabel::OpenAi => vec![done_frame()],
        FormatLabel::Claude => {
            let mut out = Vec::new();
            state.claude_blocks.finish(&mut out);
            out.push(sse_event("message_stop", json!({ "type": "message_stop" })));
            out
        }
        FormatLabel::OpenAiResponses => {
            let mut out = Vec::new();
            state.responses_items.finish_items(&mut out);
            let mut response = json!({ "status": "completed" });
            let output = state.responses_items.output();
            if !output.is_empty() {
                response["output"] = Value::Array(output);
            }
            out.push(sse_event(
                "response.completed",
                json!({ "type": "response.completed", "response": response }),
            ));
            out
        }
    }
}
