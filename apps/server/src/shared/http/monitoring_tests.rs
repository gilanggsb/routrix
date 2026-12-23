use super::monitoring::*;
use serde_json::json;

#[test]
fn context_math_and_unknown_model() {
    let body = json!({"model":"unknown","messages":[{"role":"system","content":"1234"},{"role":"user","content":"12345678"}],"tools":[{"name":"abcd"}]});
    let value = estimate_context_breakdown(&body);
    assert_eq!(
        (value.system, value.input, value.tools, value.total),
        (1, 2, 1, 4)
    );
    assert_eq!(value.context_window_max, None);
}

#[test]
fn context_splits_claude_tool_results_and_system() {
    let body = json!({
        "system": [{"text": "12345678"}],
        "messages": [
            {"role": "user", "content": "1234"},
            {"role": "assistant", "content": [
                {"type": "tool_use", "id": "ignored-id", "name": "read", "input": {"path": "abcd"}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "ignored-id", "content": [
                    {"type": "image", "source": {"type": "base64", "data": "x".repeat(4000)}},
                    "1234567890123456"
                ]},
                "12345678"
            ]}
        ]
    });
    let value = estimate_context_breakdown(&body);
    assert_eq!(
        (value.system, value.history, value.results, value.input),
        (2, 2, 4, 3)
    );
    assert_eq!(value.total, 11);
}

#[test]
fn context_reads_responses_input_items() {
    let body = json!({
        "instructions": "12345678",
        "input": [
            {"role": "developer", "content": "1234"},
            {"role": "user", "content": "12345678"},
            {"type": "reasoning", "encrypted_content": "x".repeat(4000)},
            {"type": "function_call", "call_id": "ignored-id", "name": "read", "arguments": "abcd"},
            {"type": "function_call_output", "call_id": "ignored-id", "output": "123456789012"}
        ]
    });
    let value = estimate_context_breakdown(&body);
    assert_eq!(
        (value.system, value.history, value.results, value.input),
        (3, 2, 3, 2)
    );
    let text = estimate_context_breakdown(&json!({"input": "12345678"}));
    assert_eq!((text.input, text.total), (2, 2));
}

#[test]
fn context_counts_chat_tool_calls_as_history() {
    let body = json!({"messages": [
        {"role": "assistant", "content": null, "tool_calls": [
            {"id": "ignored-id", "type": "function", "function": {"name": "read", "arguments": "abcd"}}
        ]},
        {"role": "tool", "tool_call_id": "ignored-id", "content": "12345678"}
    ]});
    let value = estimate_context_breakdown(&body);
    assert_eq!((value.history, value.results, value.total), (2, 2, 4));
}

#[test]
fn malformed_body_is_zero() {
    assert_eq!(
        estimate_context_breakdown(&json!({})),
        ContextBreakdown::default()
    );
}

#[test]
fn loop_escalates() {
    let tracker = MonitoringTracker::new();
    let body = json!({"messages":[{"content":"secret"}]});
    assert_eq!(
        tracker
            .record_loop(&ApiKeyLabel::default(), "m", &body)
            .level,
        "normal"
    );
    assert_eq!(
        tracker
            .record_loop(&ApiKeyLabel::default(), "m", &body)
            .level,
        "warn"
    );
    assert_eq!(
        tracker
            .record_loop(&ApiKeyLabel::default(), "m", &body)
            .level,
        "danger"
    );
}

#[test]
fn rejected_guard_completion_keeps_full_history() {
    assert_rejected_guard_keeps_full_history(|guard| guard.complete(RequestOutcome::Completed));
}

#[test]
fn rejected_guard_drop_keeps_full_history() {
    assert_rejected_guard_keeps_full_history(drop);
}

fn assert_rejected_guard_keeps_full_history(finish: impl FnOnce(MonitoringGuard)) {
    let tracker = MonitoringTracker::new();
    for _ in 0..MAX_RECENT_REQUESTS {
        tracker
            .begin(MonitoringRequest::default())
            .complete(RequestOutcome::Completed);
    }
    let _active: Vec<_> = (0..MAX_ACTIVE_REQUESTS)
        .map(|_| tracker.begin(MonitoringRequest::default()))
        .collect();
    let before = tracker.snapshot();
    assert_eq!(before.recent_requests.len(), MAX_RECENT_REQUESTS);
    finish(tracker.begin(MonitoringRequest::default()));
    let after = tracker.snapshot();
    assert_eq!(after.active_requests, before.active_requests);
    assert_eq!(after.window_buckets, before.window_buckets);
    let has_null = serde_json::to_value(&after.recent_requests)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(serde_json::Value::is_null);
    let history_changed = after.recent_requests != before.recent_requests;
    assert!(
        !has_null && !history_changed,
        "rejected guard mutated full history: has_null={has_null}, history_changed={history_changed}"
    );
}

#[test]
fn bounded_active_requests_and_cancel() {
    let tracker = MonitoringTracker::new();
    let guards: Vec<_> = (0..MAX_ACTIVE_REQUESTS)
        .map(|_| tracker.begin(MonitoringRequest::default()))
        .collect();
    let rejected = tracker.begin(MonitoringRequest::default());
    assert_eq!(
        tracker.snapshot().active_requests.len(),
        MAX_ACTIVE_REQUESTS
    );
    drop(rejected);
    drop(guards);
    let snapshot = tracker.snapshot();
    assert_eq!(snapshot.active_requests.len(), 0);
    assert_eq!(snapshot.recent_requests.len(), MAX_ACTIVE_REQUESTS);
    assert!(
        snapshot
            .recent_requests
            .iter()
            .all(|item| serde_json::to_value(item).unwrap()["stage"] == "cancelled")
    );
}

#[test]
fn duplicate_requests_remove_by_unique_identity() {
    let tracker = MonitoringTracker::new();
    let first = tracker.begin(MonitoringRequest::default());
    let second = tracker.begin(MonitoringRequest::default());
    first.complete(RequestOutcome::Completed);
    let snapshot = tracker.snapshot();
    assert_eq!(snapshot.active_requests.len(), 1);
    assert_eq!(snapshot.active_requests[0].id, 1);
    assert_eq!(snapshot.recent_requests[0].id, 0);
    second.complete(RequestOutcome::Error);
    let snapshot = tracker.snapshot();
    assert!(snapshot.active_requests.is_empty());
    assert_eq!(snapshot.recent_requests[1].id, 1);
}

#[test]
fn recent_and_bucket_eviction() {
    let tracker = MonitoringTracker::new();
    for _ in 0..(MAX_RECENT_REQUESTS + 2) {
        tracker
            .begin(MonitoringRequest::default())
            .complete(RequestOutcome::Completed);
    }
    assert_eq!(
        tracker.snapshot().recent_requests.len(),
        MAX_RECENT_REQUESTS
    );
    for bucket in 0..(MAX_BUCKETS + 2) {
        tracker.record_bucket_for_test(bucket as u64);
    }
    assert_eq!(tracker.snapshot().window_buckets.len(), MAX_BUCKETS);
}

#[test]
fn recent_snapshot_serializes_only_fixed_terminal_stages() {
    let tracker = MonitoringTracker::new();
    let incoming = MonitoringRequest::default;
    tracker
        .begin(incoming())
        .complete(RequestOutcome::Completed);
    tracker.begin(incoming()).complete(RequestOutcome::Error);
    drop(tracker.begin(incoming()));

    let snapshot = serde_json::to_value(tracker.snapshot()).unwrap();
    assert_eq!(
        snapshot["recentRequests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| (&row["stage"], &row["status"]))
            .collect::<Vec<_>>(),
        vec![
            (&json!("completed"), &json!("completed")),
            (&json!("error"), &json!("error")),
            (&json!("cancelled"), &json!("cancelled"))
        ]
    );
}

#[test]
fn only_error_rows_report_known_failure_details() {
    let tracker = MonitoringTracker::new();
    let detailed = tracker.begin(MonitoringRequest::default());
    detailed.failure(502, Some("upstream_error"));
    detailed.complete(RequestOutcome::Error);
    let unknown = tracker.begin(MonitoringRequest::default());
    unknown.failure(400, Some("fixture-upstream-text"));
    unknown.complete(RequestOutcome::Error);
    for outcome in [RequestOutcome::Completed, RequestOutcome::Cancelled] {
        let guard = tracker.begin(MonitoringRequest::default());
        guard.failure(502, Some("upstream_error"));
        guard.complete(outcome);
    }

    let rows = serde_json::to_value(tracker.snapshot().recent_requests).unwrap();
    let terminal = |row: usize| rows[row]["stages"].as_array().unwrap().last().unwrap();
    assert_eq!(terminal(0)["status"], 502);
    assert_eq!(terminal(0)["reason"], "upstream_error");
    assert_eq!(terminal(1)["status"], 400);
    assert!(terminal(1).get("reason").is_none());
    for row in [2, 3] {
        assert!(terminal(row).get("status").is_none());
        assert!(terminal(row).get("reason").is_none());
    }
}
