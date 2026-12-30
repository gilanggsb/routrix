use super::*;
use crate::{db::ExecutionCandidate, features::gateway::translate::FormatLabel};
use serde_json::{Value, json};

const NOW: u64 = 1_800_000_000_000;
const TTL: u64 = 86_400_000;

fn complete_at(tracker: &MonitoringTracker, outcome: RequestOutcome, at: u64) {
    let _guard = tracker.begin(MonitoringRequest::default());
    let id = tracker.lock_state().active.last().unwrap().id;
    tracker.finish_at(id, outcome, 50, at);
}

#[test]
fn checkpoint_privacy() {
    let tracker = MonitoringTracker::new();
    let health = HealthProbe::default();
    let label = super::super::ApiKeyLabel::default();
    let _guard = tracker.begin(MonitoringRequest::new(label.clone()).with_model("gpt-4"));
    _guard.describe_request(
        &label,
        &json!({"model":"gpt-4","messages":[{"content":"fixture-private-text"}]}),
    );
    _guard.attempt(&ExecutionCandidate {
        connection_id: "fixture-connection".into(),
        provider: "fixture-provider-id".into(),
        provider_name: Some("fixture-provider-display".into()),
        upstream_model: "gpt-4".into(),
        base_url: "https://example.invalid".into(),
        api_key: None,
        format: FormatLabel::OpenAi,
        proxy: None,
        headers: Default::default(),
    });
    _guard.fallback(Some(axum::http::StatusCode::TOO_MANY_REQUESTS));
    let elapsed = tracker.lock_state().active[0]
        .telemetry
        .stages
        .last()
        .unwrap()
        .elapsed_ms;
    tracker.finish_at(0, RequestOutcome::Completed, elapsed, NOW);
    let encoded = MonitoringCheckpointV1::capture(&tracker, &health, NOW, TTL)
        .encode()
        .unwrap();
    let value: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(value["recent"][0]["model"], "gpt-4");
    assert_eq!(value["recent"][0]["outcome"], "completed");
    assert_eq!(value["recent"][0]["loopRepeats"], 1);
    assert_eq!(
        value["recent"][0]["stages"][2]["event"]["fallback"]["upstreamStatus"],
        429
    );
    for forbidden in [
        "fixture-private-text",
        "fixture-connection",
        "fixture-provider-id",
        "example.invalid",
        "fingerprint",
        "note",
        "activeRequests",
    ] {
        assert!(!encoded.contains(forbidden));
    }
    assert!(MonitoringCheckpointV1::decode(&encoded).is_ok());
    for (pointer, invalid) in [
        ("/recent/0/model", json!("sk-fixture-model")),
        ("/recent/0/stages/2/event", json!("fixture-stage")),
        (
            "/recent/0/stages/2/event/fallback/upstreamStatus",
            json!(99),
        ),
        ("/recent/0/loopRepeats", json!(258)),
    ] {
        let mut bad = value.clone();
        *bad.pointer_mut(pointer).unwrap() = invalid;
        assert_eq!(
            MonitoringCheckpointV1::decode(&bad.to_string()).unwrap_err(),
            CheckpointError::Invalid
        );
    }
    let mut bad = value;
    bad["recent"][0]["apiKey"] = json!("fixture-raw-key");
    assert!(MonitoringCheckpointV1::decode(&bad.to_string()).is_err());
}

#[test]
fn checkpoint_bounds_utf8() {
    let mut exact = MonitoringCheckpointV1::capture(
        &MonitoringTracker::new(),
        &HealthProbe::default(),
        NOW,
        TTL,
    )
    .encode()
    .unwrap();
    exact.extend(std::iter::repeat_n(' ', MAX_CHECKPOINT_BYTES - exact.len()));
    assert_eq!(exact.len(), MAX_CHECKPOINT_BYTES);
    assert!(MonitoringCheckpointV1::decode(&exact).is_ok());
    exact.truncate(MAX_CHECKPOINT_BYTES - 1);
    exact.push('é');
    assert_eq!(exact.chars().count(), MAX_CHECKPOINT_BYTES);
    assert_eq!(exact.len(), MAX_CHECKPOINT_BYTES + 1);
    assert_eq!(
        MonitoringCheckpointV1::decode(&exact).unwrap_err(),
        CheckpointError::Oversize
    );
}

fn sample(timestamp_ms: u64) -> HealthHistorySample {
    HealthHistorySample {
        timestamp_ms,
        cpu_percent: Some(92.5),
        rss_bytes: Some(65536),
        network_bytes_per_sec: Some(1024.0),
    }
}

#[test]
fn checkpoint_bounds_full_fixture() {
    let tracker = MonitoringTracker::new();
    let health = HealthProbe::default();
    for index in 0..105 {
        let _guard = tracker.begin(MonitoringRequest::default());
        for stage in 0..40 {
            let mut state = tracker.lock_state();
            state.active[0].push_stage(StageEvent::Routing, stage);
        }
        tracker.finish_at(index, RequestOutcome::Completed, 40, NOW - 105 + index);
    }
    health.restore_history((0..65).map(|i| sample(NOW - 65 + i)).collect(), NOW);
    let epoch = bucket_at(NOW.into());
    for i in epoch - 179..=epoch {
        let mut state = tracker.lock_state();
        for model in [
            "gpt-4",
            "gpt-4o",
            "gpt-4o-mini",
            "gpt-4.1",
            "o1",
            "o3",
            "o4-mini",
        ] {
            let key = state.buckets.start(i, model);
            state.buckets.finish(i, &key);
        }
    }
    let full = MonitoringCheckpointV1::capture(&tracker, &health, NOW, TTL);
    assert_eq!(full.recent.len(), 100);
    assert_eq!(full.recent[0].completed_at_ms, NOW - 100);
    assert_eq!(full.recent[0].stages.len(), MAX_JOURNEY_STAGES - 1);
    assert!(
        full.recent.iter().all(
            |row| row.stages.last().unwrap().event.outcome() == Some(RequestOutcome::Completed)
        )
    );
    assert_eq!(full.health.len(), 60);
    assert_eq!(full.health[0].timestamp_ms, NOW - 60);
    assert_eq!(full.buckets.peaks.len(), 180);
    assert_eq!(full.buckets.models.len(), 7);
    assert!(full.buckets.models.iter().any(|s| s.model == "other"));
    let before = json(&full).unwrap().len();
    let production = full.clone().encode().unwrap();
    assert_eq!(production.len(), before);
    let mut incomplete = full.clone();
    incomplete.buckets.models[0].counts.pop();
    assert!(incomplete.encode().is_err());
    let recent_trim =
        MonitoringCheckpointV1::decode(&full.clone().encode_bounded(before - 10).unwrap()).unwrap();
    assert_eq!(recent_trim.recent.len(), 99);
    assert_eq!(recent_trim.recent[0].completed_at_ms, NOW - 99);
    assert_eq!(recent_trim.health, full.health);
    assert_eq!(recent_trim.buckets.peaks, full.buckets.peaks);
    let mut without_rows = full.clone();
    without_rows.recent.clear();
    let health_limit = json(&without_rows).unwrap().len() - 10;
    let health_trim =
        MonitoringCheckpointV1::decode(&full.clone().encode_bounded(health_limit).unwrap())
            .unwrap();
    assert!(health_trim.recent.is_empty());
    assert_eq!(health_trim.health, full.health[1..]);
    assert_eq!(health_trim.buckets.peaks, full.buckets.peaks);
    without_rows.health.clear();
    let bucket_limit = json(&without_rows).unwrap().len() - 10;
    let trimmed = full.clone().encode_bounded(bucket_limit).unwrap();
    let after = MonitoringCheckpointV1::decode(&trimmed).unwrap();
    assert!(after.recent.is_empty());
    assert!(after.health.is_empty());
    assert_eq!(after.buckets.first_epoch, full.buckets.first_epoch + 1);
    assert_eq!(after.buckets.peaks, full.buckets.peaks[1..]);
    assert_eq!(after.buckets.gaps, full.buckets.gaps[1..]);
    for (after, before) in after.buckets.models.iter().zip(&full.buckets.models) {
        assert_eq!(after.counts, before.counts[1..]);
    }
    eprintln!(
        "checkpoint fixture bytes: full={before}, production={}, reduced-cap={} (limit={bucket_limit})",
        production.len(),
        trimmed.len()
    );
}

#[test]
fn checkpoint_restore() {
    let tracker = MonitoringTracker::new();
    let health = HealthProbe::default();
    let label = super::super::ApiKeyLabel::default();
    let body = json!({"messages":[{"content":"fixture-text"}]});
    assert_eq!(tracker.record_loop(&label, "", &body).repeats, 1);
    complete_at(&tracker, RequestOutcome::Error, NOW);
    let _old_active = tracker.begin(MonitoringRequest::default());
    tracker.record_bucket_for_test(bucket_at(NOW.into()));
    health.restore_history(vec![sample(NOW - 105_000), sample(NOW)], NOW);
    let encoded = MonitoringCheckpointV1::capture(&tracker, &health, NOW, TTL)
        .encode()
        .unwrap();
    let fresh = MonitoringTracker::new();
    let _fresh_active = fresh.begin(MonitoringRequest::default());
    let fresh_health = HealthProbe::default();
    MonitoringCheckpointV1::decode(&encoded).unwrap().restore(
        &fresh,
        &fresh_health,
        NOW + 15_000,
        TTL,
    );
    let snapshot = fresh.snapshot_at(NOW + 15_000);
    assert_eq!(snapshot.active_requests.len(), 1);
    assert_eq!(snapshot.recent_requests.len(), 1);
    assert!(snapshot.recent_requests[0].restored);
    assert_ne!(
        snapshot.recent_requests[0].id,
        snapshot.active_requests[0].id
    );
    assert_eq!(&snapshot.bucket_gaps[176..], &[false, true, true, false]);
    assert_eq!(&snapshot.window_buckets[176..], &[1, 0, 0, 0]);
    assert_eq!(&snapshot.model_buckets[0].counts[176..], &[1, 0, 0, 0]);
    let metrics = serde_json::to_value(snapshot.metrics).unwrap();
    assert_eq!(metrics["activeStreams"], 0);
    assert_eq!(metrics["providerHealth"], "healthy");
    assert_eq!(fresh.record_loop(&label, "", &body).repeats, 1);
    assert_eq!(fresh_health.history(NOW + 15_000), vec![sample(NOW)]);
    let live_health = fresh_health.sample(std::time::Instant::now(), None, 0, None);
    assert_eq!(live_health.sse_connections, 0);
    assert_eq!(live_health.cpu_percent, None);
    assert!(live_health.network.is_none());
}

#[test]
fn checkpoint_exact_ttl_and_rollback() {
    let tracker = MonitoringTracker::new();
    let health = HealthProbe::default();
    complete_at(&tracker, RequestOutcome::Completed, NOW - TTL);
    complete_at(&tracker, RequestOutcome::Completed, NOW - TTL + 1);
    complete_at(&tracker, RequestOutcome::Completed, NOW + 1);
    health.restore_history(
        vec![
            sample(NOW - 120_000),
            sample(NOW - 119_999),
            sample(NOW + 1),
        ],
        NOW,
    );
    let next_epoch = bucket_at(NOW.into()) + 1;
    tracker.record_bucket_for_test(next_epoch);
    let saved = MonitoringCheckpointV1::capture(&tracker, &health, NOW, TTL);
    assert_eq!(saved.recent.len(), 1);
    assert_eq!(saved.recent[0].completed_at_ms, NOW - TTL + 1);
    assert_eq!(saved.health, vec![sample(NOW - 119_999)]);
    assert!(saved.buckets.peaks.iter().all(|&count| count == 0));
    assert_eq!(*tracker.snapshot_at(NOW).window_buckets.last().unwrap(), 1);
    assert_eq!(
        *tracker
            .snapshot_at(NOW + 5000)
            .window_buckets
            .last()
            .unwrap(),
        1
    );
    let fresh = MonitoringTracker::new();
    saved
        .clone()
        .restore(&fresh, &HealthProbe::default(), NOW + 1, TTL);
    assert!(fresh.snapshot_at(NOW + 1).recent_requests.is_empty());
    let rolled_back = MonitoringTracker::new();
    saved.restore(&rolled_back, &HealthProbe::default(), NOW - TTL, TTL);
    assert!(rolled_back.snapshot_at(NOW).recent_requests.is_empty());
    tracker.prune_recent(NOW, 1);
    tracker.prune_recent(NOW, TTL);
    assert!(tracker.snapshot_at(NOW).recent_requests.is_empty());
}

#[test]
fn checkpoint_stale_cutoff_preserves_live_rows_but_rollback_restore_drops_future() {
    let tracker = MonitoringTracker::new();
    let health = HealthProbe::default();
    complete_at(&tracker, RequestOutcome::Completed, NOW + 1);
    health.restore_history(vec![sample(NOW + 1)], NOW + 1);
    assert!(tracker.snapshot_at(NOW).recent_requests.is_empty());
    let stale = MonitoringCheckpointV1::capture(&tracker, &health, NOW, TTL);
    assert!(stale.recent.is_empty());
    assert!(stale.health.is_empty());
    let later = MonitoringCheckpointV1::capture(&tracker, &health, NOW + 1, TTL);
    assert_eq!(later.recent.len(), 1);
    assert_eq!(later.health, vec![sample(NOW + 1)]);
    let rolled_back = MonitoringTracker::new();
    let rolled_back_health = HealthProbe::default();
    later.restore(&rolled_back, &rolled_back_health, NOW, TTL);
    assert!(rolled_back.snapshot_at(NOW + 1).recent_requests.is_empty());
    assert!(rolled_back_health.history(NOW + 1).is_empty());
}

#[test]
fn checkpoint_other_peak_tracks_overlap_and_disjoint_streams() {
    let tracker = MonitoringTracker::new();
    let health = HealthProbe::default();
    let epoch = bucket_at(NOW.into());
    {
        let mut state = tracker.lock_state();
        let buckets = &mut state.buckets;
        let a = buckets.start(epoch - 2, "fixture-resolved-a");
        let b = buckets.start(epoch - 2, "fixture-resolved-b");
        buckets.finish(epoch - 2, &a);
        buckets.finish(epoch - 2, &b);
        let a = buckets.start(epoch - 1, "fixture-resolved-a");
        buckets.finish(epoch - 1, &a);
        let b = buckets.start(epoch - 1, "fixture-resolved-b");
        buckets.finish(epoch - 1, &b);
        for model in ["gpt-4", "gpt-4o", "gpt-4o-mini", "gpt-4.1", "o1", "o3"] {
            buckets.start(epoch, model);
        }
        buckets.start(epoch, "o4-mini");
        buckets.start(epoch, "fixture-resolved-a");
    }
    let encoded = MonitoringCheckpointV1::capture(&tracker, &health, NOW, TTL)
        .encode()
        .unwrap();
    assert!(encoded.contains("fixture-resolved-a"));
    assert!(encoded.contains("fixture-resolved-b"));
    let saved = MonitoringCheckpointV1::decode(&encoded).unwrap();
    let other = saved
        .buckets
        .models
        .iter()
        .find(|s| s.model == "other")
        .unwrap();
    assert_eq!(&other.counts[super::super::MAX_BUCKETS - 3..], &[0, 0, 3]);
    assert_eq!(saved.buckets.models.len(), 7);
    let restored = MonitoringTracker::new();
    saved.restore(&restored, &HealthProbe::default(), NOW, TTL);
    let restored = restored.snapshot_at(NOW);
    let other = restored
        .model_buckets
        .iter()
        .find(|s| s.model == "other")
        .unwrap();
    assert_eq!(&other.counts[super::super::MAX_BUCKETS - 3..], &[0, 0, 3]);
}

#[test]
fn checkpoint_restores_safe_unknown_model_and_collapses_unsafe_to_other() {
    let tracker = MonitoringTracker::new();
    let health = HealthProbe::default();
    let epoch = bucket_at(NOW.into());
    let too_long = "x".repeat(97);
    {
        let mut state = tracker.lock_state();
        let buckets = &mut state.buckets;
        let custom = buckets.start(epoch - 2, "vendor/custom-model");
        buckets.finish(epoch - 2, &custom);
        let a = buckets.start(epoch - 1, "bad model");
        let b = buckets.start(epoch - 1, "sk-fixture-secret");
        buckets.finish(epoch - 1, &a);
        buckets.finish(epoch - 1, &b);
        let c = buckets.start(epoch, too_long.as_str());
        buckets.finish(epoch, &c);
    }
    let encoded = MonitoringCheckpointV1::capture(&tracker, &health, NOW, TTL)
        .encode()
        .unwrap();
    assert!(encoded.contains("vendor/custom-model"));
    assert!(!encoded.contains("bad model"));
    assert!(!encoded.contains("sk-fixture-secret"));
    assert!(!encoded.contains(&too_long));
    let saved = MonitoringCheckpointV1::decode(&encoded).unwrap();
    let restored = MonitoringTracker::new();
    saved.restore(&restored, &HealthProbe::default(), NOW, TTL);
    let snapshot = restored.snapshot_at(NOW);
    let custom = snapshot
        .model_buckets
        .iter()
        .find(|s| s.model == "vendor/custom-model")
        .unwrap();
    assert_eq!(&custom.counts[super::super::MAX_BUCKETS - 3..], &[1, 0, 0]);
    let other = snapshot
        .model_buckets
        .iter()
        .find(|s| s.model == "other")
        .unwrap();
    assert_eq!(&other.counts[super::super::MAX_BUCKETS - 3..], &[0, 2, 1]);

    let base: Value = serde_json::from_str(&encoded).unwrap();
    for bad_name in ["bad model", "sk-fixture-secret", too_long.as_str()] {
        let mut invalid = base.clone();
        let entry = invalid["buckets"]["models"][0].clone();
        invalid["buckets"]["models"] = json!([entry]);
        invalid["buckets"]["models"][0]["model"] = json!(bad_name);
        assert_eq!(
            MonitoringCheckpointV1::decode(&invalid.to_string()).unwrap_err(),
            CheckpointError::Invalid
        );
    }
}

#[test]
fn checkpoint_keeps_error_status_and_reason_across_restart() {
    let tracker = MonitoringTracker::new();
    let guard = tracker.begin(MonitoringRequest::default());
    guard.failure(504, Some("idle_timeout"));
    let id = tracker.lock_state().active[0].id;
    tracker.finish_at(id, RequestOutcome::Error, 50, NOW);
    let encoded = MonitoringCheckpointV1::capture(&tracker, &HealthProbe::default(), NOW, TTL)
        .encode()
        .unwrap();
    let value: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(value["recent"][0]["status"], 504);
    assert_eq!(value["recent"][0]["reason"], "idle_timeout");
    assert_eq!(value["recent"][0]["stages"][1]["event"], "error");

    let row = restored_row(&encoded);
    let terminal = &row["stages"][1];
    assert_eq!(terminal["stage"], "error");
    assert_eq!(terminal["status"], 504);
    assert_eq!(terminal["reason"], "idle_timeout");
}

#[test]
fn checkpoint_keeps_names_and_measurements_across_restart() {
    let tracker = MonitoringTracker::new();
    let ingress = super::super::IngressMetadata::from_headers(
        &axum::http::HeaderMap::from_iter([(
            axum::http::header::USER_AGENT,
            axum::http::HeaderValue::from_static("curl/8"),
        )]),
        2048,
        std::time::Instant::now(),
    );
    let label = super::super::ApiKeyLabel::from_saved(Some("Laptop key"));
    let guard = tracker.begin(MonitoringRequest::new(label).with_ingress(ingress));
    guard.attempt(&ExecutionCandidate {
        connection_id: "fixture-connection".into(),
        provider: "fixture-provider-id".into(),
        provider_name: Some("My Provider".into()),
        upstream_model: "vendor/custom-model".into(),
        base_url: "https://example.invalid".into(),
        api_key: None,
        format: FormatLabel::OpenAi,
        proxy: None,
        headers: Default::default(),
    });
    let (id, elapsed) = {
        let mut state = tracker.lock_state();
        let row = &mut state.active[0];
        row.telemetry.ttft_ms = Some(120);
        row.telemetry.output_tokens = Some(42);
        row.telemetry.tokens_per_second = Some((42, std::time::Duration::from_millis(2000)));
        row.telemetry.response_bytes = Some(4096);
        row.telemetry.response_chunks = Some(7);
        row.telemetry.context_breakdown = Some(super::super::ContextBreakdown {
            input: 8,
            total: 8,
            context_window_max: Some(1_000_000),
            ..Default::default()
        });
        (row.id, row.telemetry.stages.last().unwrap().elapsed_ms)
    };
    tracker.finish_at(id, RequestOutcome::Completed, elapsed, NOW);
    let encoded = MonitoringCheckpointV1::capture(&tracker, &HealthProbe::default(), NOW, TTL)
        .encode()
        .unwrap();

    let row = restored_row(&encoded);
    assert_eq!(row["model"], "vendor/custom-model");
    assert_eq!(row["provider"], "My Provider");
    assert_eq!(row["ttftMs"], 120);
    assert_eq!(row["outputTokens"], 42);
    assert_eq!(row["tokensPerSecond"], 21.0);
    assert_eq!(row["responseBytes"], 4096);
    assert_eq!(row["responseChunks"], 7);
    assert_eq!(row["requestHeaderBytes"], "user-agentcurl/8".len());
    assert_eq!(row["requestBodyBytes"], 2048);
    assert_eq!(row["contextBreakdown"]["total"], 8);
    assert_eq!(row["contextBreakdown"]["contextWindowMax"], 1_000_000);
    assert_eq!(row["clientHint"], "curl");
    assert_eq!(row["startedAtMs"], NOW - elapsed);
    assert_eq!(row["apiKeyLabel"], "Laptop key");
    assert_eq!(row["stages"][1]["stage"], "attempt");
    assert_eq!(row["stages"][1]["provider"], "My Provider");
    assert_eq!(row["restored"], true);
}

#[test]
fn checkpoint_drops_invalid_names_but_keeps_the_row() {
    let mut saved: Value = serde_json::from_str(&old_checkpoint()).unwrap();
    for invalid in ["", "line\nbreak", &"x".repeat(65)] {
        saved["recent"][0]["provider"] = json!(invalid);
        saved["recent"][0]["apiKeyLabel"] = json!(invalid);
        saved["recent"][0]["client"] = json!("fixture-client");
        saved["recent"][0]["requestBytes"] = json!([1, 2]);
        let row = restored_row(&saved.to_string());
        assert_eq!(row["model"], "gpt-4");
        assert!(row.get("provider").is_none());
        assert_eq!(row["apiKeyLabel"], "anonymous");
        assert!(row["clientHint"].is_null());
        assert_eq!(row["requestBodyBytes"], 2);
    }
}

fn restored_row(encoded: &str) -> Value {
    let fresh = MonitoringTracker::new();
    MonitoringCheckpointV1::decode(encoded).unwrap().restore(
        &fresh,
        &HealthProbe::default(),
        NOW,
        TTL,
    );
    serde_json::to_value(&fresh.snapshot_at(NOW).recent_requests[0]).unwrap()
}

/// A version 1 checkpoint exactly as written before error details existed.
const OLD_CHECKPOINT: &str = r#"{"version":1,"savedAtMs":1800000000000,"recent":[{"model":"gpt-4","completedAtMs":1800000000000,"outcome":"error","stages":[{"event":"received","elapsedMs":0,"deltaMs":0},{"event":"error","elapsedMs":50,"deltaMs":50}],"loopRepeats":null}],"buckets":BUCKETS,"health":[]}"#;

fn old_checkpoint() -> String {
    let empty = MonitoringCheckpointV1::capture(
        &MonitoringTracker::new(),
        &HealthProbe::default(),
        NOW,
        TTL,
    );
    OLD_CHECKPOINT.replace("BUCKETS", &json(&empty.buckets).unwrap())
}

#[test]
fn checkpoint_loads_rows_saved_without_error_details() {
    let row = restored_row(&old_checkpoint());
    assert_eq!(row["status"], "error");
    assert_eq!(
        row["stages"][1],
        json!({"stage":"error","elapsedMs":50,"deltaMs":50})
    );
}

#[test]
fn checkpoint_drops_invalid_error_details_but_keeps_the_row() {
    let mut saved: Value = serde_json::from_str(&old_checkpoint()).unwrap();
    saved["recent"][0]["status"] = json!(99);
    saved["recent"][0]["reason"] = json!("fixture https://upstream.invalid");
    let row = restored_row(&saved.to_string());
    assert_eq!(
        row["stages"][1],
        json!({"stage":"error","elapsedMs":50,"deltaMs":50})
    );
}
