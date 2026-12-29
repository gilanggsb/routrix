//! The streaming tool loop. Each upstream round is read as it arrives: text goes to the
//! client at once, tool calls stay here and run.

use std::{collections::BTreeMap, convert::Infallible};

use axum::{
    body::{Body, Bytes, to_bytes},
    response::Response,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_stream::{StreamExt, wrappers::ReceiverStream};

use super::{
    DashboardChat, MAX_ROUND_BYTES, MAX_TOOL_ROUNDS, ROUND_LIMIT_NOTICE, Turn, is_privacy_tool,
    plain_fallback, rejects_tools, routrix_frame, sse_frame,
};

const DONE_FRAME: &str = "data: [DONE]\n\n";
const ROUND_TOO_LARGE: &str = "The usage tool round was too large.";

struct ClientGone;

/// The stream the browser reads.
struct Client {
    tx: mpsc::Sender<Result<Bytes, Infallible>>,
    aliases_sent: usize,
}

impl Client {
    async fn send(&self, bytes: impl Into<Bytes>) -> Result<(), ClientGone> {
        self.tx.send(Ok(bytes.into())).await.map_err(|_| ClientGone)
    }

    /// Sends upstream blocks, after any alias they may refer to.
    async fn forward(&mut self, turn: &Turn, blocks: Vec<Bytes>) -> Result<(), ClientGone> {
        let entries = turn.aliases.entries();
        if entries.len() > self.aliases_sent {
            let new = &entries[self.aliases_sent..];
            self.send(routrix_frame(json!({"type": "aliases", "entries": new})))
                .await?;
            self.aliases_sent = entries.len();
        }
        for block in blocks {
            self.send(block).await?;
        }
        Ok(())
    }

    async fn fail(&self, error: Value) -> Result<(), ClientGone> {
        self.send(sse_frame(&error)).await?;
        self.send(DONE_FRAME).await
    }
}

/// The first round runs before the response starts, so its failure keeps its status.
pub(super) async fn run(chat: DashboardChat, turn: Turn) -> Response {
    let response = chat.call(turn.request(false, true)).await;
    let status = response.status();
    if !status.is_success() {
        if rejects_tools(status) {
            return plain_fallback(&chat, turn.body, true).await;
        }
        return response;
    }
    let (parts, first) = response.into_parts();
    let (tx, rx) = mpsc::channel(16);
    tokio::spawn(async move {
        let client = Client {
            tx: tx.clone(),
            aliases_sent: 0,
        };
        // A client that leaves stops the loop, also in the middle of a round.
        tokio::select! {
            () = tx.closed() => {}
            _ = drive(chat, turn, first, client) => {}
        }
    });
    Response::from_parts(parts, Body::from_stream(ReceiverStream::new(rx)))
}

async fn drive(
    chat: DashboardChat,
    mut turn: Turn,
    mut body: Body,
    mut client: Client,
) -> Result<(), ClientGone> {
    let mut round = 0usize;
    loop {
        let forced_final = round >= MAX_TOOL_ROUNDS;
        let Some((message, calls)) = relay_round(body, &mut client, &turn, forced_final).await?
        else {
            return Ok(());
        };
        if let Some(approval) = turn.approval_request(&chat, &calls).await {
            client.forward(&turn, Vec::new()).await?;
            client.send(routrix_frame(approval)).await?;
            return client.send(DONE_FRAME).await;
        }
        turn.messages.push(message);
        for call in &calls {
            let name = call["function"]["name"].as_str().unwrap_or_default();
            let frame = |status| tool_frame(name, status);
            client.send(frame("running")).await?;
            let status = turn.run_call(&chat.db, call).await;
            client.send(frame(status)).await?;
        }
        round += 1;
        let response = chat
            .call(turn.request(round >= MAX_TOOL_ROUNDS, true))
            .await;
        let status = response.status();
        if !status.is_success() {
            // The client already has its 200, so the failure goes into the stream.
            let bytes = to_bytes(response.into_body(), MAX_ROUND_BYTES)
                .await
                .unwrap_or_default();
            let reply: Value = serde_json::from_slice(&bytes).unwrap_or_default();
            let error = match reply.get("error") {
                Some(error) => json!({"error": error, "code": reply.get("code")}),
                None => json!({"error": format!("Gateway request failed ({}).", status.as_u16())}),
            };
            return client.fail(error).await;
        }
        body = response.into_body();
    }
}

/// Usage frames carry no `source`, so they keep the shape clients already read.
fn tool_frame(name: &str, status: &str) -> String {
    let mut payload = json!({"type": "tool", "name": name, "status": status});
    if is_privacy_tool(name) {
        payload["source"] = json!("privacy");
    }
    routrix_frame(payload)
}

/// The tool calls of a round, joined from their deltas.
#[derive(Default)]
struct Calls(BTreeMap<u64, [String; 3]>);

impl Calls {
    fn add(&mut self, deltas: &[Value]) -> usize {
        let mut added = 0;
        for delta in deltas {
            let call = self
                .0
                .entry(delta["index"].as_u64().unwrap_or(0))
                .or_default();
            let parts = [
                &delta["id"],
                &delta["function"]["name"],
                &delta["function"]["arguments"],
            ];
            for (whole, part) in call.iter_mut().zip(parts) {
                let part = part.as_str().unwrap_or_default();
                whole.push_str(part);
                added += part.len();
            }
        }
        added
    }

    fn into_values(self) -> Vec<Value> {
        self.0
            .into_values()
            .map(|[id, name, arguments]| {
                let arguments = if arguments.is_empty() {
                    "{}".to_owned()
                } else {
                    arguments
                };
                json!({"id": id, "type": "function",
                    "function": {"name": name, "arguments": arguments}})
            })
            .collect()
    }
}

/// Takes one complete SSE block, with its blank line, off the front of `buffer`.
fn next_block(buffer: &mut Vec<u8>) -> Option<Bytes> {
    let end = buffer.windows(2).position(|pair| pair == b"\n\n")? + 2;
    Some(Bytes::from(buffer.drain(..end).collect::<Vec<u8>>()))
}

fn block_json(block: &[u8]) -> Option<Value> {
    std::str::from_utf8(block)
        .ok()?
        .lines()
        .find_map(|line| serde_json::from_str(line.strip_prefix("data:")?.trim_start()).ok())
}

fn has_text(delta: &Value, field: &str) -> bool {
    delta[field].as_str().is_some_and(|text| !text.is_empty())
}

/// Reads one round. Returns the assistant message and its tool calls when the loop has to
/// go on, or `None` when the client has the whole answer.
///
/// The first text block is held until the next block, so text that is followed at once
/// by a tool call never reaches the client. Later text is not held.
async fn relay_round(
    body: Body,
    client: &mut Client,
    turn: &Turn,
    forced_final: bool,
) -> Result<Option<(Value, Vec<Value>)>, ClientGone> {
    let mut upstream = body.into_data_stream();
    let mut buffer: Vec<u8> = Vec::new();
    let mut pending: Vec<Bytes> = Vec::new();
    let mut held = false;
    let mut sent_text = false;
    let mut failed = false;
    let mut noticed = false;
    let mut calls = Calls::default();
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut kept = 0usize;
    loop {
        let Some(mut block) = next_block(&mut buffer) else {
            match upstream.next().await {
                Some(Ok(chunk)) => buffer.extend_from_slice(&chunk),
                _ => break,
            }
            continue;
        };
        let mut value = block_json(&block);
        failed |= value.as_ref().is_some_and(|v| v.get("error").is_some());
        if failed {
            pending.push(block);
            client.forward(turn, std::mem::take(&mut pending)).await?;
            continue;
        }
        if forced_final
            && let Some(value) = value.as_mut()
            && let Some(choice) = value.pointer_mut("/choices/0")
            && choice["delta"].get("tool_calls").is_some()
        {
            if let Some(delta) = choice["delta"].as_object_mut() {
                delta.remove("tool_calls");
            }
            if choice["finish_reason"] == "tool_calls" {
                choice["finish_reason"] = json!("stop");
            }
            block = Bytes::from(sse_frame(value));
            if !noticed {
                noticed = true;
                client
                    .send(routrix_frame(
                        json!({"type": "notice", "text": ROUND_LIMIT_NOTICE}),
                    ))
                    .await?;
            }
        }
        let delta = value
            .as_ref()
            .map(|v| v["choices"][0]["delta"].clone())
            .unwrap_or_default();
        if let Some(part) = delta["reasoning_content"].as_str() {
            reasoning.push_str(part);
            kept += part.len();
        }
        if let Some(deltas) = delta["tool_calls"].as_array().filter(|d| !d.is_empty()) {
            kept += calls.add(deltas);
            pending.clear();
            held = false;
        }
        let in_tool_round = !calls.0.is_empty();
        let is_text = has_text(&delta, "content") || has_text(&delta, "refusal");
        if let Some(part) = delta["content"].as_str() {
            content.push_str(part);
            kept += part.len();
        }
        if in_tool_round {
            // Only the model's thinking is shown from a tool round.
            if has_text(&delta, "reasoning_content") && delta.get("tool_calls").is_none() {
                client.forward(turn, vec![block]).await?;
            }
        } else if is_text && !held && !sent_text {
            kept += block.len();
            pending.push(block);
            held = true;
        } else if is_text || held || has_text(&delta, "reasoning_content") {
            sent_text |= is_text || held;
            held = false;
            pending.push(block);
            client.forward(turn, std::mem::take(&mut pending)).await?;
        } else {
            // Nothing to show yet, so this may still turn out to be a tool round.
            kept += block.len();
            pending.push(block);
        }
        if kept > MAX_ROUND_BYTES {
            client.fail(json!({"error": ROUND_TOO_LARGE})).await?;
            return Ok(None);
        }
    }
    if failed || calls.0.is_empty() {
        client.forward(turn, pending).await?;
        return Ok(None);
    }
    let calls = calls.into_values();
    // Text the client never saw is dropped. Text it did see stays in the history.
    let content = if sent_text {
        json!(content)
    } else {
        Value::Null
    };
    let mut message = json!({"role": "assistant", "content": content, "tool_calls": calls});
    if !reasoning.is_empty() {
        message["reasoning_content"] = json!(reasoning);
    }
    Ok(Some((message, calls)))
}
