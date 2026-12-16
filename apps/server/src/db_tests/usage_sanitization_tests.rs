use std::fs;

use serde_json::json;

use super::unique_dir;
use crate::db::{Database, UsageRecordInput};

#[tokio::test]
async fn usage_recording_daily_rollup_and_detail_header_sanitization() {
    let root = unique_dir("usage-sanitization");
    let db = Database::open(&root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();

    for (detail_id, p_tok, c_tok, cost) in [("d-1", 10, 5, 0.01), ("d-2", 20, 15, 0.02)] {
        db.record_usage_and_detail(&UsageRecordInput {
            timestamp: "2026-12-10T01:00:00Z".to_owned(),
            date_key: "2026-12-10".to_owned(),
            provider: Some("openai".to_owned()),
            model: Some("gpt-4o".to_owned()),
            connection_id: Some("conn-1".to_owned()),
            api_key_id: Some("k-1".to_owned()),
            endpoint: Some("/v1/chat/completions".to_owned()),
            prompt_tokens: p_tok,
            completion_tokens: c_tok,
            cached_tokens: 4,
            cost,
            meta: None,
            detail_id: detail_id.to_owned(),
            status: 200,
            detail_data: json!({
                "request": {
                    "headers": {
                        "Authorization": "Bearer super-secret",
                        "x-api-key": "raw-client-key",
                        "content-type": "application/json"
                    }
                },
                "provider": {
                    "response": {
                        "headers": {
                            "set-cookie": "upstream=secret",
                            "authorization": "Bearer provider-secret",
                            "x-request-id": "req-123"
                        },
                        "apiKey": "nested-provider-key"
                    }
                }
            }),
        })
        .await
        .unwrap();
    }

    let summary = db.query_usage_summary().await.unwrap();
    assert_eq!(summary.total_requests, 2);
    assert_eq!(summary.total_prompt_tokens, 30);
    assert_eq!(summary.total_completion_tokens, 20);
    assert_eq!(summary.total_cached_tokens, 8);
    assert_eq!(summary.daily.len(), 1);
    assert_eq!(summary.daily[0].date_key, "2026-12-10");
    assert_eq!(summary.daily[0].data["requests"], 2);
    assert_eq!(summary.daily[0].data["cachedTokens"], 8);
    assert_eq!(summary.daily[0].data["totalTokens"], 50);

    let raw_detail: String = sqlx::query_scalar("SELECT data FROM requestDetails WHERE id = 'd-1'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(!raw_detail.contains("super-secret"));
    assert!(!raw_detail.contains("raw-client-key"));
    assert!(!raw_detail.contains("upstream=secret"));
    assert!(!raw_detail.contains("provider-secret"));
    assert!(!raw_detail.contains("nested-provider-key"));
    assert!(raw_detail.contains("req-123"));
    assert!(raw_detail.contains("application/json"));

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
