//! Stream relay tests: what Live Monitoring records.

use bytes::Bytes;
use serde_json::json;
use tokio_stream::StreamExt;

use super::super::translate::FormatLabel;
use super::{StreamResponseContext, test_support::*};

#[tokio::test]
async fn gateway_monitoring_hooks_sse_application_failure_at_clean_eof() {
    use crate::shared::http::monitoring::{MonitoringRequest, MonitoringTracker};

    for (name, format, payload, expected_status) in [
        (
            "data-only-error-envelope",
            FormatLabel::OpenAi,
            "data: {\"error\":{\"message\":\"private application failure\"}}",
            "error",
        ),
        (
            "data-only-null-error",
            FormatLabel::OpenAi,
            "data: {\"error\":null}\n\ndata: [DONE]",
            "completed",
        ),
        (
            "named-error",
            FormatLabel::OpenAi,
            "event: error\ndata: private application failure",
            "error",
        ),
        (
            "typed-error",
            FormatLabel::Claude,
            "data: {\"type\":\"error\",\"error\":{\"message\":\"private application failure\"}}",
            "error",
        ),
        (
            "named-failed",
            FormatLabel::OpenAiResponses,
            "event: response.failed\ndata: {\"response\":{\"error\":\"private application failure\"}}",
            "error",
        ),
        (
            "typed-failed",
            FormatLabel::OpenAiResponses,
            "data: {\"type\":\"response.failed\",\"response\":{\"error\":\"private application failure\"}}",
            "error",
        ),
    ] {
        let h = harness(name).await;
        let monitoring = MonitoringTracker::new();
        let guard = monitoring.begin(MonitoringRequest::default());
        let (up_tx, mut body) = start_stream_from(StreamResponseContext {
            monitoring: Some(guard),
            ..context(&h, format, format)
        });
        up_tx
            .send(Ok(Bytes::from_static(payload.as_bytes())))
            .await
            .unwrap();
        drop(up_tx);
        let mut returned = Vec::new();
        while let Some(frame) = body.next().await {
            returned.extend_from_slice(&frame.unwrap());
        }
        // A failed OpenAI stream still ends with the `[DONE]` the upstream omitted.
        let (done, status) = match expected_status {
            "error" if format == FormatLabel::OpenAi => ("data: [DONE]\n\n", 502),
            "error" => ("", 502),
            _ => ("", 200),
        };
        assert_eq!(returned, format!("{payload}\n\n{done}").into_bytes());
        assert_eq!(usage_status(&h).await, (status, 0));
        let snapshot = serde_json::to_value(monitoring.snapshot()).unwrap();
        assert_eq!(snapshot["activeRequests"], json!([]));
        assert!(!snapshot.to_string().contains("private application failure"));
        let recent = snapshot["recentRequests"].as_array().unwrap();
        assert_eq!(recent.len(), 1, "{name}");
        assert_eq!(recent[0]["status"], expected_status, "{name}");
        assert_eq!(recent[0]["stage"], expected_status, "{name}");
        h.db.close().await;
        std::fs::remove_dir_all(&h.root).unwrap();
    }
}
