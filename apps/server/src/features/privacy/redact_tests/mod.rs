use proptest::prelude::*;
use serde_json::{Value, json};

use super::policy::{Mode, PrivacyPolicy};
use super::redact::{SYSTEM_HINT, redact_request};
use super::{Category, Detectors, FieldPath, Finding, scan_request};
use crate::translate::{
    ContentPart, NormalizedChatRequest, NormalizedMessage, NormalizedTool, NormalizedToolCall,
};

fn message(content: &str) -> NormalizedMessage {
    NormalizedMessage {
        role: "user".into(),
        content: ContentPart::from_text(content.into()),
        reasoning_content: None,
        tool_calls: Vec::new(),
        tool_call_id: None,
    }
}

fn request(contents: &[&str]) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: contents.iter().map(|c| message(c)).collect(),
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

/// Every category is redacted: a category missing from the map follows the mode.
fn redact_policy() -> PrivacyPolicy {
    PrivacyPolicy {
        mode: Mode::Redact,
        categories: Default::default(),
        ..Default::default()
    }
}

fn content_path(index: usize) -> FieldPath {
    FieldPath::new().key("messages").index(index).key("content")
}

/// A finding for the first `needle` in `text`.
fn finding(field: FieldPath, text: &str, needle: &str, category: Category) -> Finding {
    let start = text.find(needle).expect("needle in text");
    finding_at(field, start..start + needle.len(), category)
}

fn finding_at(field: FieldPath, range: std::ops::Range<usize>, category: Category) -> Finding {
    Finding {
        category,
        rule_id: "test".into(),
        field,
        range,
    }
}

fn content(req: &NormalizedChatRequest, index: usize) -> &str {
    match req.messages[index].content.as_slice() {
        [] => "",
        [ContentPart::Text(text)] => text,
        other => panic!("expected one text part, got {other:?}"),
    }
}

mod basic_tests;
mod hint_policy_tests;
mod props_tests;
