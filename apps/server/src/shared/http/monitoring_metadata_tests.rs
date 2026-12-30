use super::monitoring::*;
use crate::{
    db::{ApiKeyAccessRecord, ExecutionCandidate},
    translate::FormatLabel,
};
use serde_json::json;

#[test]
fn snapshot_never_contains_prompt_or_secret() {
    let tracker = MonitoringTracker::new();
    let body = json!({"messages":[{"content":"private prompt"}], "model":"gpt-4"});
    tracker.record_loop(&ApiKeyLabel::default(), "gpt-4", &body);
    assert_eq!(
        estimate_context_breakdown(&body).context_window_max,
        Some(128_000)
    );
    let mut resolved = candidate("openai");
    resolved.api_key = Some("sk-secret".into());
    let guard = tracker.begin(
        MonitoringRequest::default()
            .with_model("gpt-4")
            .with_resolved_provider(&resolved),
    );
    let active = tracker.snapshot();
    guard.complete(RequestOutcome::Completed);
    for snapshot in [active, tracker.snapshot()] {
        let serialized = serde_json::to_string(&snapshot).unwrap();
        assert!(!serialized.contains("private prompt"));
        assert!(!serialized.contains("sk-secret"));
        assert!(!serialized.contains("untrusted-upstream-text"));
        assert!(!serialized.contains("example.invalid"));
    }
}

#[test]
fn unsafe_allowlisted_values_are_dropped() {
    let mut candidate = candidate("\u{0000}private prompt");
    candidate.api_key = Some("sk-live-secret".to_owned());
    let mut key = access_record("display name\nnot valid");
    key.id = "sk-prompt-secret".to_owned();
    let request = MonitoringRequest::new(ApiKeyLabel::from_authenticated_key(Some(&key)))
        .with_model("prompt text sk-secret")
        .with_resolved_provider(&candidate);
    let tracker = MonitoringTracker::new();
    tracker.begin(request).complete(RequestOutcome::Completed);
    let serialized = serde_json::to_string(&tracker.snapshot()).unwrap();
    assert!(!serialized.contains("sk-prompt-secret"));
    assert!(!serialized.contains("prompt text"));
    assert!(!serialized.contains("private prompt"));
    assert!(!serialized.contains("sk-live-secret"));
    assert!(!serialized.contains("display name"));
}

#[test]
fn active_snapshot_excludes_untrusted_plain_metadata() {
    let tracker = MonitoringTracker::new();
    let _guard = tracker.begin(request_from_plain_metadata());
    let row = serde_json::to_value(&tracker.snapshot().active_requests[0]).unwrap();
    assert_plain_metadata_absent(&row);
    assert_eq!(row["id"], 0);
    assert_eq!(row["apiKeyLabel"], "anonymous");
    assert_eq!(row["stage"], "received");
    assert_eq!(row["status"], "active");
    assert_eq!(row["stages"][0]["stage"], "received");
    assert_eq!(row["stages"][0]["elapsedMs"], 0);
    assert_eq!(row["stages"][0]["deltaMs"], 0);
}

#[test]
fn recent_snapshot_excludes_untrusted_plain_metadata() {
    let tracker = MonitoringTracker::new();
    tracker
        .begin(request_from_plain_metadata())
        .complete(RequestOutcome::Completed);
    let row = serde_json::to_value(&tracker.snapshot().recent_requests[0]).unwrap();
    assert_plain_metadata_absent(&row);
    assert_eq!(row["id"], 0);
    assert_eq!(row["apiKeyLabel"], "anonymous");
    assert_eq!(row["stage"], "completed");
    assert_eq!(row["status"], "completed");
    assert_eq!(row["stages"].as_array().unwrap().len(), 2);
    assert_eq!(row["stages"][0]["stage"], "received");
    assert_eq!(row["stages"][1]["stage"], "completed");
    assert!(row["stages"][1]["elapsedMs"].is_u64());
    assert!(row["stages"][1]["deltaMs"].is_u64());
}

fn plain_metadata() -> serde_json::Value {
    json!({
        "id": "unreviewed request text",
        "model": "arbitrary model text",
        "provider": "arbitrary provider text",
        "apiKeyLabel": "arbitrary account text",
        "stage": "arbitrary journey text",
        "status": "arbitrary result text"
    })
}

#[test]
fn identifier_shape_alone_does_not_admit_untrusted_model_text() {
    let tracker = MonitoringTracker::new();
    let _guard = tracker.begin(MonitoringRequest::default().with_model("arbitrary-model-text"));
    let row = serde_json::to_value(&tracker.snapshot().active_requests[0]).unwrap();
    assert!(row.get("model").is_none());
}

fn request_from_plain_metadata() -> MonitoringRequest {
    let input = plain_metadata();
    // Raw ID, label, status and stage have no ingress. The model may come from
    // the request; even a resolved provider is constrained to an identifier.
    MonitoringRequest::default()
        .with_model(input["model"].as_str().unwrap())
        .with_resolved_provider(&candidate(input["provider"].as_str().unwrap()))
}

fn assert_plain_metadata_absent(request: &serde_json::Value) {
    let request = request.to_string();
    let leaked: Vec<_> = plain_metadata()
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(field, value)| {
            request
                .contains(value.as_str().unwrap())
                .then_some(field.clone())
        })
        .collect();
    assert!(
        leaked.is_empty(),
        "plain metadata leaked through: {leaked:?}"
    );
}

#[test]
fn trusted_named_labels_and_valid_identifiers_survive_both_snapshots() {
    let tracker = MonitoringTracker::new();
    let key = access_record("Build team");
    let guard = tracker.begin(
        MonitoringRequest::new(ApiKeyLabel::from_authenticated_key(Some(&key)))
            .with_model("gpt-4")
            .with_resolved_provider(&candidate("openai-compatible-chat-1234")),
    );
    let active = tracker.snapshot();
    guard.complete(RequestOutcome::Completed);
    let recent = tracker.snapshot();
    for request in [&active.active_requests[0], &recent.recent_requests[0]] {
        let row = serde_json::to_value(request).unwrap();
        assert_eq!(row["model"], "gpt-4");
        assert_eq!(row["provider"], "openai-c");
        assert_eq!(row["apiKeyLabel"], "Build team");
    }
    assert_eq!(
        ApiKeyLabel::from_authenticated_key(None),
        ApiKeyLabel::default()
    );
}

#[test]
fn attempt_records_provider_display_name_and_resolved_model_name() {
    let tracker = MonitoringTracker::new();
    let mut resolved = candidate("openai-compatible-chat-12345678-aaaa-bbbb-cccc-ddddeeeeffff");
    resolved.provider_name = Some("OpenRouter Prod".into());
    resolved.upstream_model = "deepseek/deepseek-r1".into();
    let guard = tracker.begin(MonitoringRequest::default());
    guard.attempt(&resolved);
    let snap = serde_json::to_value(tracker.snapshot()).unwrap();
    let row = &snap["activeRequests"][0];
    assert_eq!(row["provider"], "OpenRouter Prod");
    assert_eq!(row["model"], "deepseek/deepseek-r1");
    assert_eq!(row["stages"][1]["provider"], "OpenRouter Prod");
    assert!(
        !snap
            .to_string()
            .contains("12345678-aaaa-bbbb-cccc-ddddeeeeffff")
    );
    guard.complete(RequestOutcome::Completed);
}

fn access_record(name: &str) -> ApiKeyAccessRecord {
    ApiKeyAccessRecord {
        id: "record-id".into(),
        name: name.into(),
        is_active: true,
        access_restricted: false,
        access_allow: None,
        daily_token_limit: None,
        monthly_token_limit: None,
        lifetime_token_limit: None,
        rpm_limit: None,
        concurrent_limit: None,
        privacy_policy: None,
    }
}

fn candidate(provider: &str) -> ExecutionCandidate {
    ExecutionCandidate {
        connection_id: "connection-id".into(),
        provider: provider.into(),
        provider_name: None,
        upstream_model: "untrusted-upstream-text".into(),
        base_url: "https://example.invalid".into(),
        api_key: None,
        format: FormatLabel::OpenAi,
        proxy: None,
        headers: Default::default(),
    }
}
