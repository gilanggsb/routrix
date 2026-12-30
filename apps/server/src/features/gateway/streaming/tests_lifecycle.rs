//! Stream relay tests: client close timing and the final log line.

use bytes::Bytes;
use tokio_stream::StreamExt;

use super::test_support::{CHUNK, USAGE, final_log, harness, start_stream, usage_status};
use crate::shared::console_log::LogLevel;

#[tokio::test]
async fn client_close_after_done_is_success() {
    let h = harness("after-done").await;
    let (up_tx, mut body) = start_stream(&h);
    up_tx.send(Ok(Bytes::from(CHUNK))).await.unwrap();
    up_tx.send(Ok(Bytes::from(USAGE))).await.unwrap();
    up_tx
        .send(Ok(Bytes::from("data: [DONE]\n\n")))
        .await
        .unwrap();
    let mut seen = String::new();
    while !seen.contains("[DONE]") {
        let chunk = body.next().await.unwrap().unwrap();
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    drop(body);
    // Usage that arrives after [DONE] must still be counted.
    up_tx
        .send(Ok(Bytes::from(
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":9}}\n\n",
        )))
        .await
        .unwrap();
    drop(up_tx);
    let entry = final_log(&h).await;
    assert_eq!(entry.level, LogLevel::Info);
    assert_eq!(entry.status, Some(200));
    assert_eq!(usage_status(&h).await, (200, 9));
    let _ = std::fs::remove_dir_all(&h.root);
}

#[tokio::test]
async fn client_close_before_done_is_warn_with_499() {
    let h = harness("before-done").await;
    let (up_tx, mut body) = start_stream(&h);
    up_tx.send(Ok(Bytes::from(CHUNK))).await.unwrap();
    up_tx.send(Ok(Bytes::from(USAGE))).await.unwrap();
    let _ = body.next().await.unwrap().unwrap();
    drop(body);
    let entry = final_log(&h).await;
    assert_eq!(entry.level, LogLevel::Warn);
    assert_eq!(entry.status, Some(499));
    assert_eq!(usage_status(&h).await.0, 499);
    drop(up_tx);
    let _ = std::fs::remove_dir_all(&h.root);
}
