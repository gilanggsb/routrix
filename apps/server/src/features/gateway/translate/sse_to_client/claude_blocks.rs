use serde_json::{Value, json};

use crate::{
    shared::console_log::{LogEntry, console_log},
    stream::SseFrame,
};

use super::common::{ToolDelta, sse_event, warn_nameless_tool};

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
pub(in super::super) struct ClaudeBlocks {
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
    pub(in super::super) fn with_request_id(request_id: &str) -> Self {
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

    pub(super) fn push_text(&mut self, text: &str, out: &mut Vec<SseFrame>) {
        if let Some((index, None)) = self.open {
            Self::text_delta(index, text, out);
        } else {
            self.held_text.push_str(text);
        }
        self.advance(out);
    }

    pub(super) fn push_tool(&mut self, call: &ToolDelta, out: &mut Vec<SseFrame>) {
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
    pub(super) fn finish(&mut self, out: &mut Vec<SseFrame>) {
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
    pub(super) fn stop_reason(&self, finish: &str) -> &'static str {
        match finish {
            "tool_calls" => "tool_use",
            "length" => "max_tokens",
            _ if !self.tools.is_empty() => "tool_use",
            _ => "end_turn",
        }
    }
}
