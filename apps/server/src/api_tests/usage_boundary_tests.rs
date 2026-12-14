use super::helpers::{
    PASSWORD, authed_request, cookie_from, login, response_json, setup_outbound_db_router,
};
use crate::shared::{db_core::UsageRecordInput, http::format_epoch_utc};
use axum::http::Method;
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn calendar_and_rolling_boundaries_are_inclusive() {
    let midnight = 1_735_689_600;
    let now = midnight + 43200;
    let (_root, db, _keys, router) =
        setup_outbound_db_router("usage-boundary", 23, now, "127.0.0.1:1234", vec![], vec![]).await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    for (i, t) in [
        midnight,
        now - 86400,
        midnight - 6 * 86400,
        midnight - 29 * 86400,
        midnight - 59 * 86400,
    ]
    .into_iter()
    .enumerate()
    {
        for timestamp in [t - 1, t] {
            let (date_key, timestamp) = format_epoch_utc(timestamp);
            db.record_usage_and_detail(&UsageRecordInput {
                timestamp: timestamp.clone(),
                date_key,
                provider: None,
                model: None,
                connection_id: None,
                api_key_id: None,
                endpoint: None,
                prompt_tokens: 1,
                completion_tokens: 0,
                cached_tokens: 0,
                cost: 0.0,
                meta: None,
                detail_id: format!("{i}-{timestamp}"),
                status: 200,
                detail_data: json!({}),
            })
            .await
            .unwrap();
        }
    }
    for (period, count) in [("today", 1), ("24h", 3), ("7d", 5), ("30d", 7), ("60d", 9)] {
        let uri = format!("/api/usage/stats?period={period}");
        let response = router
            .clone()
            .oneshot(authed_request(Method::GET, &uri, &cookie, "", ""))
            .await
            .unwrap();
        let body = response_json(response).await;
        assert_eq!(body["totalRequests"], count, "{period}");
        assert_eq!(
            body["daily"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d["data"]["requests"].as_i64().unwrap())
                .sum::<i64>(),
            count
        );
    }
}
