//! Stream relay tests: the error a client gets when its stream breaks.

use bytes::Bytes;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;

use super::super::{
    stream_peek::Replay,
    translate::{FormatLabel, StreamFailure},
};
use super::{
    emit::emit_translated_sse_frames, fail::close_client_stream, relay::StreamRelayState,
    test_support::*,
};
use crate::{outbound::OutboundError, stream::SseLineParser};

#[tokio::test]
async fn broken_upstreams_send_one_error_in_every_protocol() {
    let huge = format!("data: {}", "a".repeat(TEST_MAX_EVENT_BYTES + 1));
    let cases: [(Option<Item>, &str, i64); 6] = [
        (Some(Err(OutboundError::Timeout)), "idle_timeout", 504),
        (
            Some(Err(OutboundError::HttpFailed)),
            "upstream_disconnected",
            502,
        ),
        (
            Some(Err(OutboundError::ResponseTooLarge)),
            "response_too_large",
            502,
        ),
        (Some(ok(&huge)), "response_too_large", 502),
        (Some(Ok(vec![0xff, b'\n'])), "invalid_stream", 502),
        (None, "upstream_disconnected", 502),
    ];
    for (failure, code, status) in cases {
        for client in ALL {
            for upstream in [FormatLabel::OpenAi, client] {
                let mut items = vec![ok(CHUNK)];
                items.extend(failure.clone());
                let (body, recorded) = relay(upstream, client, true, items).await;
                assert_one_error(client, &body, code);
                assert_eq!(recorded, status, "{code}: {body}");
            }
        }
    }
}

#[tokio::test]
async fn broken_json_upstreams_send_one_error() {
    let large = vec![b' '; 2 * 1024 * 1024 + 1];
    for (item, code) in [
        (ok("not json"), "invalid_stream"),
        (
            ok("{\"error\":{\"message\":\"private-detail\"}}"),
            "upstream_error",
        ),
        (Ok(large), "response_too_large"),
    ] {
        for client in ALL {
            let (body, status) =
                relay(FormatLabel::OpenAi, client, false, vec![item.clone()]).await;
            assert_one_error(client, &body, code);
            assert_eq!(status, 502);
        }
    }
}

fn error_frame_of(format: FormatLabel) -> &'static str {
    match format {
        FormatLabel::OpenAi => "data: {\"error\":{\"message\":\"private-detail\"}}\n\n",
        FormatLabel::Claude => {
            "event: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"private-detail\"}}\n\n"
        }
        FormatLabel::OpenAiResponses => {
            "event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"private-detail\"}}}\n\n"
        }
    }
}

#[tokio::test]
async fn upstream_error_frames_are_translated_without_upstream_text() {
    for upstream in ALL {
        for client in ALL.into_iter().filter(|client| *client != upstream) {
            let items = vec![
                ok(error_frame_of(upstream)),
                ok(CHUNK),
                Err(OutboundError::HttpFailed),
            ];
            let (body, status) = relay(upstream, client, true, items).await;
            assert_one_error(client, &body, "upstream_error");
            assert!(!body.contains("private-detail"), "{body}");
            assert_eq!(status, 502);
        }
    }
}

#[tokio::test]
async fn usage_on_a_translated_error_frame_is_recorded() {
    let h = harness("error-usage").await;
    let (up_tx, mut body) = start_stream_from(context(
        &h,
        FormatLabel::OpenAiResponses,
        FormatLabel::OpenAi,
    ));
    up_tx
        .send(Ok(Bytes::from(
            "event: response.failed\ndata: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"x\"},\"usage\":{\"input_tokens\":3,\"output_tokens\":7}}}\n\n",
        )))
        .await
        .unwrap();
    drop(up_tx);
    while body.next().await.is_some() {}
    assert_eq!(usage_status(&h).await, (502, 7));
    let _ = std::fs::remove_dir_all(&h.root);
}

#[tokio::test]
async fn forwarded_upstream_error_is_not_doubled() {
    for format in ALL {
        let frame = error_frame_of(format);
        let items = vec![ok(frame), Err(OutboundError::HttpFailed)];
        let (body, status) = relay(format, format, true, items).await;
        let done = if format == FormatLabel::OpenAi {
            "data: [DONE]\n\n"
        } else {
            ""
        };
        assert_eq!(body, format!("{frame}{done}"));
        assert_eq!(status, 502);
    }
}

#[tokio::test]
async fn responses_failure_reuses_the_response_id() {
    let created = "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_up\"}}\n\n";
    for (upstream, first) in [
        (FormatLabel::OpenAiResponses, created),
        (
            FormatLabel::OpenAi,
            "data: {\"id\":\"resp_up\",\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
        ),
    ] {
        let (body, _) = relay(
            upstream,
            FormatLabel::OpenAiResponses,
            true,
            vec![ok(first)],
        )
        .await;
        let failed = body
            .split("event: response.failed\ndata: ")
            .nth(1)
            .unwrap_or_else(|| panic!("no failure: {body}"));
        let failed: Value = serde_json::from_str(failed.trim()).unwrap();
        assert_eq!(failed["type"], "response.failed");
        assert_eq!(failed["response"]["id"], "resp_up");
        assert_eq!(failed["response"]["status"], "failed");
        assert_eq!(failed["response"]["error"]["code"], "upstream_disconnected");
        assert!(failed["response"]["error"]["message"].is_string());
    }
}

#[tokio::test]
async fn usage_persistence_frame_is_not_sent_after_an_error_frame() {
    let h = harness("persist-after-error").await;
    let (up_tx, mut body) = start_stream(&h);
    h.db.close().await;
    up_tx.send(Err(OutboundError::HttpFailed)).await.unwrap();
    let mut seen = String::new();
    while let Some(chunk) = body.next().await {
        seen.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
    }
    assert_one_error(FormatLabel::OpenAi, &seen, "upstream_disconnected");
    assert!(!seen.contains("usage_persistence_failed"), "{seen}");
    let _ = std::fs::remove_dir_all(&h.root);
}

#[tokio::test]
async fn eof_without_finish_reason_does_not_complete_the_claude_answer() {
    let (body, status) = relay(
        FormatLabel::OpenAi,
        FormatLabel::Claude,
        true,
        vec![ok(CHUNK)],
    )
    .await;
    assert!(body.contains("event: content_block_delta"), "{body}");
    for event in ["content_block_stop", "message_delta", "message_stop"] {
        assert_eq!(count(&body, &format!("event: {event}\n")), 0, "{body}");
    }
    assert_one_error(FormatLabel::Claude, &body, "upstream_disconnected");
    assert_eq!(status, 502);
}

#[tokio::test]
async fn holding_more_than_the_limit_fails_the_stream_with_502() {
    let (tx, mut rx) = mpsc::channel(32);
    let h = harness("held-limit").await;
    let ctx = context(&h, FormatLabel::OpenAi, FormatLabel::Claude);
    let mut relay = StreamRelayState::for_context(&ctx, Replay::default());
    relay.translator_state.limit_held_bytes(1);
    let frames = SseLineParser::new()
        .feed(
            b"data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
        )
        .unwrap();
    assert!(emit_translated_sse_frames(&tx, frames, &ctx, &mut relay).await);
    close_client_stream(&tx, &ctx, &mut relay).await;
    drop(tx);
    let mut body = String::new();
    while let Some(chunk) = rx.recv().await {
        body.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
    }
    assert_one_error(FormatLabel::Claude, &body, "response_too_large");
    assert_eq!(relay.failure.map(StreamFailure::status), Some(502));
    let _ = std::fs::remove_dir_all(&h.root);
}
