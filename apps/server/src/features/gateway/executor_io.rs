//! Outbound upstream request construction, response decoding, and usage recording.

mod error_preview;
mod privacy_record;
mod success;
mod upstream;

use std::time::Instant;

use serde_json::{Value, json};

pub(super) use self::error_preview::remask_preview;
pub(super) use self::{
    error_preview::record_client_error_detail,
    privacy_record::{record_privacy_block, record_privacy_guard_failure, with_restore_detail},
    success::finish_successful_candidate,
    upstream::{build_upstream_request, provider_endpoint_url},
};

pub(super) const PRIVACY_HEADER: &str = "x-routrix-privacy";

pub(super) fn build_usage_meta(requested_model: &str, upstream_model: &str) -> Option<String> {
    (requested_model != upstream_model)
        .then(|| json!({ "requestedModel": requested_model }).to_string())
}

/// Adds the `privacy` object to a request detail when the firewall scanned the request.
pub(super) fn with_privacy(mut data: Value, privacy: Option<Value>) -> Value {
    if let (Some(privacy), Some(obj)) = (privacy, data.as_object_mut()) {
        obj.insert("privacy".to_owned(), privacy);
    }
    data
}

pub(super) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}
