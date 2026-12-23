//! Stream relay tests: answers that end normally.

use bytes::Bytes;
use tokio_stream::StreamExt;

use super::super::translate::FormatLabel;
use super::test_support::*;
use crate::outbound::OutboundError;

#[tokio::test]
async fn finish_reason_without_done_is_success() {
    for client in ALL {
        for end in [None, Some(Err(OutboundError::Timeout))] {
            let mut items = vec![ok(CHUNK), ok(FINISH), ok(USAGE)];
            items.extend(end);
            let (body, status) = relay(FormatLabel::OpenAi, client, true, items).await;
            assert_eq!(status, 200, "{body}");
            assert!(!body.contains("\"error\""), "{body}");
            let marker = match client {
                FormatLabel::OpenAi => "data: [DONE]\n\n",
                FormatLabel::Claude => "event: message_stop\n",
                FormatLabel::OpenAiResponses => "event: response.completed\n",
            };
            assert_eq!(count(&body, marker), 1, "{body}");
            if client == FormatLabel::OpenAi {
                // The late usage chunk is forwarded before the added `[DONE]`.
                assert!(body.ends_with(&format!("{USAGE}{marker}")), "{body}");
            }
        }
    }
}

#[tokio::test]
async fn response_incomplete_is_a_normal_finish() {
    let incomplete = "event: response.incomplete\ndata: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"max_output_tokens\"}}}\n\n";
    for (client, expected) in [
        (FormatLabel::OpenAi, "\"finish_reason\":\"length\""),
        (FormatLabel::Claude, "\"stop_reason\":\"max_tokens\""),
        (FormatLabel::OpenAiResponses, incomplete),
    ] {
        let (body, status) = relay(
            FormatLabel::OpenAiResponses,
            client,
            true,
            vec![ok(incomplete)],
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains(expected), "{body}");
        assert!(!body.contains("\"error\""), "{body}");
        if client == FormatLabel::OpenAi {
            assert_eq!(count(&body, "data: [DONE]"), 1, "{body}");
        }
    }
}

#[tokio::test]
async fn failure_after_the_terminal_marker_is_silent() {
    for (format, terminal) in [
        (FormatLabel::OpenAi, "data: [DONE]\n\n"),
        (
            FormatLabel::Claude,
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        ),
        (
            FormatLabel::OpenAiResponses,
            "event: response.completed\ndata: {\"type\":\"response.completed\"}\n\n",
        ),
    ] {
        let items = vec![ok(terminal), Err(OutboundError::HttpFailed)];
        let (body, status) = relay(format, format, true, items).await;
        assert_eq!(body, terminal);
        assert_eq!(status, 200);
    }
}

#[tokio::test]
async fn client_close_after_translated_done_is_success() {
    let h = harness("translated-done").await;
    let (up_tx, mut body) =
        start_stream_from(context(&h, FormatLabel::Claude, FormatLabel::OpenAi));
    up_tx
        .send(Ok(Bytes::from(
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
        )))
        .await
        .unwrap();
    let mut seen = String::new();
    while !seen.contains("[DONE]") {
        let chunk = body.next().await.unwrap().unwrap();
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    drop(body);
    drop(up_tx);
    assert_eq!(final_log(&h).await.status, Some(200));
    let _ = std::fs::remove_dir_all(&h.root);
}

#[tokio::test]
async fn eof_after_finish_reason_closes_the_claude_stream_once() {
    let items = vec![ok(CHUNK), ok(FINISH), ok(USAGE)];
    let (body, status) = relay(FormatLabel::OpenAi, FormatLabel::Claude, true, items).await;
    for event in ["content_block_stop", "message_delta", "message_stop"] {
        assert_eq!(count(&body, &format!("event: {event}\n")), 1, "{body}");
    }
    assert_eq!(status, 200);
}
