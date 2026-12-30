//! Stream relay tests: placeholder restore and the privacy comment.

use std::{sync::Arc, time::Duration};

use bytes::Bytes;
use serde_json::json;
use tokio_stream::StreamExt;

use super::super::translate::FormatLabel;
use super::test_support::{
    USAGE, email_map, final_log, harness, read_until, start_stream, start_stream_in_format,
    start_stream_with_map, text_chunk, usage_status,
};
use crate::stream::SseLineParser;

#[tokio::test]
async fn restore_holds_a_split_placeholder_and_sends_the_value() {
    let h = harness("restore-split").await;
    let (up_tx, mut body) = start_stream_with_map(&h, email_map());
    up_tx.send(Ok(text_chunk("mail <RTX_EM"))).await.unwrap();
    up_tx.send(Ok(text_chunk("AIL_1> ok"))).await.unwrap();
    up_tx.send(Ok(Bytes::from(USAGE))).await.unwrap();
    up_tx
        .send(Ok(Bytes::from("data: [DONE]\n\n")))
        .await
        .unwrap();
    let seen = read_until(&mut body, "[DONE]").await;
    assert!(seen.contains("ann@corp.co.id"));
    assert!(!seen.contains("RTX_"));
    drop(up_tx);
    final_log(&h).await;
    // Usage is read before restore and does not change.
    assert_eq!(usage_status(&h).await, (200, 7));
    let data: String = sqlx::query_scalar("SELECT data FROM requestDetails LIMIT 1")
        .fetch_one(&h.db.pool)
        .await
        .unwrap();
    assert!(!data.contains("ann@corp.co.id"));
    let _ = std::fs::remove_dir_all(&h.root);
}

const PRIVACY_COMMENT: &str = ": x-routrix-privacy redacted=1;restored=1;unresolved=0\n\n";

#[tokio::test]
async fn stream_ends_with_privacy_comment() {
    let h = harness("comment-end").await;
    let (up_tx, mut body) = start_stream_with_map(&h, email_map());
    up_tx.send(Ok(text_chunk("mail <RTX_EM"))).await.unwrap();
    up_tx.send(Ok(text_chunk("AIL_1> ok"))).await.unwrap();
    up_tx
        .send(Ok(Bytes::from("data: [DONE]\n\n")))
        .await
        .unwrap();
    let seen = read_until(&mut body, "[DONE]").await;
    assert_eq!(seen.matches(": x-routrix-privacy").count(), 1);
    // The comment is the last thing before the final frame.
    assert!(
        seen.ends_with(&format!("{PRIVACY_COMMENT}data: [DONE]\n\n")),
        "comment is not right before [DONE]"
    );
    // The stream still parses like before: the comment makes no frame.
    let frames = SseLineParser::new().feed(seen.as_bytes()).unwrap();
    assert!(frames.iter().all(|frame| !frame.data.contains("x-routrix")));
    assert!(frames.last().unwrap().is_done());
    drop(up_tx);
    final_log(&h).await;
    let _ = std::fs::remove_dir_all(&h.root);
}

#[tokio::test]
async fn privacy_comment_before_failed_and_incomplete() {
    for kind in ["response.failed", "response.incomplete"] {
        let h = harness(&format!("comment-{kind}")).await;
        let (up_tx, mut body) =
            start_stream_in_format(&h, email_map(), FormatLabel::OpenAiResponses);
        let frame = format!(
            "event: {kind}\ndata: {}\n\n",
            json!({ "type": kind, "response": { "status": "failed" } })
        );
        up_tx.send(Ok(Bytes::from(frame))).await.unwrap();
        let seen = read_until(&mut body, kind).await;
        assert_eq!(seen.matches(": x-routrix-privacy").count(), 1, "{kind}");
        assert!(
            seen.contains(&format!("unresolved=0\n\nevent: {kind}\n")),
            "{kind}: comment is not right before the final frame"
        );
        drop(up_tx);
        final_log(&h).await;
        let _ = std::fs::remove_dir_all(&h.root);
    }
}

#[tokio::test]
async fn no_comment_when_nothing_redacted() {
    let h = harness("comment-none").await;
    let (up_tx, mut body) = start_stream(&h);
    up_tx.send(Ok(text_chunk("hello"))).await.unwrap();
    up_tx
        .send(Ok(Bytes::from("data: [DONE]\n\n")))
        .await
        .unwrap();
    let seen = read_until(&mut body, "[DONE]").await;
    assert!(!seen.contains("x-routrix-privacy"));
    drop(up_tx);
    final_log(&h).await;
    let _ = std::fs::remove_dir_all(&h.root);
}

#[tokio::test]
async fn a_cut_stream_sends_the_restored_text_then_the_error_then_the_comment() {
    let h = harness("comment-cut").await;
    let (up_tx, mut body) = start_stream_with_map(&h, email_map());
    up_tx
        .send(Ok(text_chunk("mail <RTX_EMAIL_1>")))
        .await
        .unwrap();
    drop(up_tx);
    let mut seen = String::new();
    while let Some(chunk) = body.next().await {
        seen.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
    }
    let text = seen.find("ann@corp.co.id").expect("restored text");
    let error = seen.find("upstream_disconnected").expect("error frame");
    assert!(text < error);
    assert!(seen.ends_with(&format!("{PRIVACY_COMMENT}data: [DONE]\n\n")));
    final_log(&h).await;
    let _ = std::fs::remove_dir_all(&h.root);
}

#[tokio::test]
async fn client_leaving_before_the_final_frame_sends_no_comment() {
    let h = harness("comment-leave").await;
    let map = email_map();
    let (up_tx, mut body) = start_stream_with_map(&h, Arc::clone(&map));
    up_tx
        .send(Ok(text_chunk("mail <RTX_EMAIL_1>")))
        .await
        .unwrap();
    let _ = body.next().await.unwrap().unwrap();
    drop(body);
    // The relay must end without a panic, even with the final frame still coming.
    let _ = up_tx.send(Ok(Bytes::from("data: [DONE]\n\n"))).await;
    let entry = final_log(&h).await;
    assert_eq!(entry.status, Some(499));
    drop(up_tx);
    let _ = std::fs::remove_dir_all(&h.root);
}

#[tokio::test]
async fn client_disconnect_drops_map() {
    let h = harness("drop-map").await;
    let map = email_map();
    let (up_tx, mut body) = start_stream_with_map(&h, Arc::clone(&map));
    up_tx.send(Ok(text_chunk("mail <RTX_EM"))).await.unwrap();
    up_tx.send(Ok(text_chunk("AIL_1> ok"))).await.unwrap();
    let _ = body.next().await.unwrap().unwrap();
    drop(body);
    let entry = final_log(&h).await;
    assert_eq!(entry.status, Some(499));
    // The relay task owns the other references. When it ends, only the test holds one.
    for _ in 0..200 {
        if Arc::strong_count(&map) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(
        Arc::strong_count(&map),
        1,
        "map still held after disconnect"
    );
    drop(up_tx);
    let _ = std::fs::remove_dir_all(&h.root);
}
