use axum::{
    Json,
    http::{HeaderValue, StatusCode, header::RETRY_AFTER},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::shared::{
    db_core::{ApiKeyAccessRecord, ApiKeyUsage, Database},
    http::{seconds_until_next_utc_day, seconds_until_next_utc_month},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuotaRejection {
    Daily { retry_after_secs: u64 },
    Monthly { retry_after_secs: u64 },
    Lifetime,
    Unavailable,
}

pub(crate) fn evaluate_token_quota(
    key: &ApiKeyAccessRecord,
    usage: &ApiKeyUsage,
    now_secs: u64,
) -> Result<(), QuotaRejection> {
    if key
        .lifetime_token_limit
        .is_some_and(|limit| usage.lifetime_tokens >= limit)
    {
        return Err(QuotaRejection::Lifetime);
    }
    if key
        .monthly_token_limit
        .is_some_and(|limit| usage.monthly_tokens >= limit)
    {
        return Err(QuotaRejection::Monthly {
            retry_after_secs: seconds_until_next_utc_month(now_secs),
        });
    }
    if key
        .daily_token_limit
        .is_some_and(|limit| usage.daily_tokens >= limit)
    {
        return Err(QuotaRejection::Daily {
            retry_after_secs: seconds_until_next_utc_day(now_secs),
        });
    }
    Ok(())
}

pub(crate) async fn check_key_token_quota(
    db: &Database,
    key: &ApiKeyAccessRecord,
    now_secs: u64,
    date_key: &str,
) -> Result<(), Response> {
    if key.daily_token_limit.is_none()
        && key.monthly_token_limit.is_none()
        && key.lifetime_token_limit.is_none()
    {
        return Ok(());
    }
    let usage = db
        .read_api_key_usage(&key.id, date_key)
        .await
        .map_err(|_| quota_rejection_response(QuotaRejection::Unavailable))?;
    evaluate_token_quota(key, &usage, now_secs).map_err(quota_rejection_response)
}

pub(crate) fn quota_rejection_response(rejection: QuotaRejection) -> Response {
    let (status, error_msg, code, retry_after_secs) = match rejection {
        QuotaRejection::Daily { retry_after_secs } => (
            StatusCode::TOO_MANY_REQUESTS,
            "local token quota exceeded",
            "daily_token_limit",
            Some(retry_after_secs),
        ),
        QuotaRejection::Monthly { retry_after_secs } => (
            StatusCode::TOO_MANY_REQUESTS,
            "local token quota exceeded",
            "monthly_token_limit",
            Some(retry_after_secs),
        ),
        QuotaRejection::Lifetime => (
            StatusCode::TOO_MANY_REQUESTS,
            "local token quota exceeded",
            "lifetime_token_limit",
            None,
        ),
        QuotaRejection::Unavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            "local quota check unavailable",
            "quota_unavailable",
            None,
        ),
    };
    let mut response = (status, Json(json!({ "error": error_msg, "code": code }))).into_response();
    if let Some(secs) = retry_after_secs
        && let Ok(value) = HeaderValue::from_str(&secs.max(1).to_string())
    {
        response.headers_mut().insert(RETRY_AFTER, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_with_limits(
        daily: Option<i64>,
        monthly: Option<i64>,
        lifetime: Option<i64>,
    ) -> ApiKeyAccessRecord {
        ApiKeyAccessRecord {
            id: "k-test".to_owned(),
            name: "test".to_owned(),
            is_active: true,
            access_restricted: false,
            access_allow: None,
            daily_token_limit: daily,
            monthly_token_limit: monthly,
            lifetime_token_limit: lifetime,
            rpm_limit: None,
            concurrent_limit: None,
            privacy_policy: None,
        }
    }

    #[test]
    fn exact_boundaries_and_independent_caps() {
        let now = 1_796_947_190; // 2026-12-10T23:59:50Z
        let key = key_with_limits(Some(100), Some(500), Some(1000));

        assert_eq!(
            evaluate_token_quota(
                &key,
                &ApiKeyUsage {
                    daily_tokens: 99,
                    monthly_tokens: 499,
                    lifetime_tokens: 999,
                },
                now,
            ),
            Ok(())
        );

        assert_eq!(
            evaluate_token_quota(
                &key,
                &ApiKeyUsage {
                    daily_tokens: 100,
                    monthly_tokens: 100,
                    lifetime_tokens: 100,
                },
                now,
            ),
            Err(QuotaRejection::Daily {
                retry_after_secs: 10
            })
        );

        assert_eq!(
            evaluate_token_quota(
                &key,
                &ApiKeyUsage {
                    daily_tokens: 10,
                    monthly_tokens: 500,
                    lifetime_tokens: 500,
                },
                now,
            ),
            Err(QuotaRejection::Monthly {
                retry_after_secs: 21 * 86_400 + 10
            })
        );

        assert_eq!(
            evaluate_token_quota(
                &key,
                &ApiKeyUsage {
                    daily_tokens: 10,
                    monthly_tokens: 10,
                    lifetime_tokens: 1000,
                },
                now,
            ),
            Err(QuotaRejection::Lifetime)
        );
    }

    #[test]
    fn lifetime_rejection_has_no_retry_after() {
        let resp = quota_rejection_response(QuotaRejection::Lifetime);
        assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(resp.headers().get(RETRY_AFTER).is_none());
    }
}
