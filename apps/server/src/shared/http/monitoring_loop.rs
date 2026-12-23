use std::collections::VecDeque;

use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{monitoring::MAX_LOOP_FINGERPRINTS, monitoring_metadata::ApiKeyLabel};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoopSignal {
    pub level: String,
    pub repeats: u32,
    pub note: String,
}

// Compute the fingerprint before locking shared tracker state; request bodies can be large.
pub(super) fn fingerprint_request(label: &ApiKeyLabel, model: &str, body: &Value) -> String {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(label.as_str().as_bytes());
    bytes.extend_from_slice(model.as_bytes());
    bytes.extend_from_slice(body.to_string().as_bytes());
    digest(&SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn record_fingerprint(
    fingerprints: &mut VecDeque<String>,
    fingerprint: String,
) -> LoopSignal {
    let repeats = fingerprints
        .iter()
        .filter(|item| *item == &fingerprint)
        .count() as u32
        + 1;
    fingerprints.push_back(fingerprint);
    while fingerprints.len() > MAX_LOOP_FINGERPRINTS {
        fingerprints.pop_front();
    }
    let (level, note) = if repeats >= 3 {
        ("danger", "Repeated agent request detected")
    } else if repeats >= 2 {
        ("warn", "Agent request repeated")
    } else {
        ("normal", "No repeated agent request detected")
    };
    LoopSignal {
        level: level.into(),
        repeats,
        note: note.into(),
    }
}

#[allow(dead_code)]
pub fn detect_agent_loop(label: &ApiKeyLabel, model: &str, body: &Value) -> LoopSignal {
    record_fingerprint(
        &mut VecDeque::new(),
        fingerprint_request(label, model, body),
    )
}
