//! Server-generated request correlation (`x-request-id`) and safe HTTP 5xx
//! console logging.

use std::{
    fmt,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use axum::{
    Router,
    extract::{MatchedPath, Request},
    http::{HeaderName, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::Response,
};
use ring::rand::{SecureRandom, SystemRandom};

use crate::shared::console_log::{LogEntry, console_log, format_duration_ms};

/// Response header carrying the server-generated correlation ID.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

const REQUEST_ID_PREFIX: &str = "req-";
const REQUEST_ID_RANDOM_BYTES: usize = 16;
const UNMATCHED_ROUTE_LABEL: &str = "unmatched";
const ROUTE_LABEL_MAX_CHARS: usize = 128;

static SYSTEM_RANDOM: OnceLock<SystemRandom> = OnceLock::new();
static FALLBACK_REQUEST_ID_SEQ: AtomicU64 = AtomicU64::new(1);

/// Response extension set by a handler that already logged under its own request ID.
/// The 5xx log line reuses it, so both lines group as one request in the console.
#[derive(Debug, Clone)]
pub struct ConsoleRequestId(pub String);

/// Server-generated request correlation identifier stored as a request extension
/// and returned in the `x-request-id` response header.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestId(String);

impl RequestId {
    /// Generates a fresh, server-side request ID.
    pub fn generate() -> Self {
        let rng = SYSTEM_RANDOM.get_or_init(SystemRandom::new);
        let mut bytes = [0u8; REQUEST_ID_RANDOM_BYTES];
        if rng.fill(&mut bytes).is_ok() {
            let mut value =
                String::with_capacity(REQUEST_ID_PREFIX.len() + REQUEST_ID_RANDOM_BYTES * 2);
            value.push_str(REQUEST_ID_PREFIX);
            for byte in bytes {
                use std::fmt::Write as _;
                let _ = write!(&mut value, "{byte:02x}");
            }
            return Self(value);
        }
        let seq = FALLBACK_REQUEST_ID_SEQ.fetch_add(1, Ordering::Relaxed);
        Self(format!(
            "{REQUEST_ID_PREFIX}{:x}-{seq:016x}",
            std::process::id()
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }

    pub fn to_header_value(&self) -> HeaderValue {
        HeaderValue::from_str(&self.0)
            .expect("server-generated request ID is valid ASCII header text")
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for RequestId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Returns true when `value` matches the server-generated request ID format.
pub fn is_valid_request_id(value: &str) -> bool {
    let Some(suffix) = value.strip_prefix(REQUEST_ID_PREFIX) else {
        return false;
    };
    let len = suffix.len();
    (8..=60).contains(&len)
        && suffix
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
}

/// Fixed error category label for HTTP 5xx status codes.
pub fn http_error_category(status: StatusCode) -> &'static str {
    match status {
        StatusCode::INTERNAL_SERVER_ERROR => "internal_server_error",
        StatusCode::NOT_IMPLEMENTED => "not_implemented",
        StatusCode::BAD_GATEWAY => "bad_gateway",
        StatusCode::SERVICE_UNAVAILABLE => "service_unavailable",
        StatusCode::GATEWAY_TIMEOUT => "gateway_timeout",
        _ => "server_error",
    }
}

#[derive(Clone)]
struct MatchedRoute(String);

fn sanitize_route_label(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(ROUTE_LABEL_MAX_CHARS)
        .collect();
    if cleaned.is_empty() {
        UNMATCHED_ROUTE_LABEL.to_owned()
    } else {
        cleaned
    }
}

async fn capture_matched_route(request: Request, next: Next) -> Response {
    let matched = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned());
    let mut response = next.run(request).await;
    if response.extensions().get::<MatchedRoute>().is_none()
        && let Some(path) = matched
    {
        response.extensions_mut().insert(MatchedRoute(path));
    }
    response
}

async fn request_id_and_error_logging(mut request: Request, next: Next) -> Response {
    if request.extensions().get::<RequestId>().is_some() {
        return next.run(request).await;
    }

    let request_id = RequestId::generate();
    request.extensions_mut().insert(request_id.clone());

    let started = Instant::now();
    let mut response = next.run(request).await;

    response.headers_mut().insert(
        HeaderName::from_static(REQUEST_ID_HEADER),
        request_id.to_header_value(),
    );

    let matched_route = response.extensions_mut().remove::<MatchedRoute>();
    let console_id = response.extensions_mut().remove::<ConsoleRequestId>();
    let status = response.status();
    if status.is_server_error() {
        let route_label = matched_route
            .as_ref()
            .map(|route| sanitize_route_label(&route.0))
            .unwrap_or_else(|| UNMATCHED_ROUTE_LABEL.to_owned());
        let category = http_error_category(status);
        let duration_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        let message = format!(
            "route={route_label} status={} category={category} duration={}",
            status.as_u16(),
            format_duration_ms(duration_ms)
        );
        console_log().push_stderr(
            LogEntry::error("http", message)
                .operation(route_label)
                .category(category)
                .request_id(
                    console_id
                        .map(|id| id.0)
                        .unwrap_or_else(|| request_id.as_str().to_owned()),
                )
                .status(status.as_u16())
                .duration_ms(duration_ms),
        );
    }

    response
}

/// Wraps a router so every routed response gets a server-generated
/// `x-request-id` header (and `RequestId` request extension) and any 5xx
/// response emits one bounded, sanitized console log entry.
pub fn with_http_observability<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router
        .route_layer(middleware::from_fn(capture_matched_route))
        .layer(middleware::from_fn(request_id_and_error_logging))
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, sync::Arc};

    use axum::{
        Extension, Router,
        body::Body,
        http::{Method, Request, StatusCode},
        response::IntoResponse,
        routing::{get, post},
    };
    use http_body_util::BodyExt;
    use tokio::task::JoinSet;
    use tower::ServiceExt;

    use super::{
        ConsoleRequestId, REQUEST_ID_HEADER, RequestId, is_valid_request_id,
        with_http_observability,
    };
    use crate::{
        api::production_router,
        shared::{
            console_log::{LogLevel, console_log},
            http::SystemClock,
        },
    };

    async fn echo_request_id(Extension(request_id): Extension<RequestId>) -> (StatusCode, String) {
        (StatusCode::OK, request_id.into_inner())
    }

    async fn echo_request_id_500(
        Extension(request_id): Extension<RequestId>,
    ) -> (StatusCode, String) {
        (StatusCode::INTERNAL_SERVER_ERROR, request_id.into_inner())
    }

    async fn echo_request_id_503(
        Extension(request_id): Extension<RequestId>,
    ) -> (StatusCode, String) {
        (StatusCode::SERVICE_UNAVAILABLE, request_id.into_inner())
    }

    async fn response_text(response: axum::response::Response) -> String {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn test_router() -> Router {
        with_http_observability(
            Router::new()
                .route("/ok", get(echo_request_id))
                .route("/redirect", get(|| async { StatusCode::FOUND }))
                .route("/bad-request", get(|| async { StatusCode::BAD_REQUEST }))
                .route("/unauthorized", get(|| async { StatusCode::UNAUTHORIZED }))
                .route("/fail-500", get(echo_request_id_500))
                .route("/fail-503", get(echo_request_id_503))
                .route(
                    "/fail-tagged",
                    get(|| async {
                        let mut res = StatusCode::SERVICE_UNAVAILABLE.into_response();
                        res.extensions_mut()
                            .insert(ConsoleRequestId("gw-tagged-test".to_owned()));
                        res
                    }),
                )
                .route(
                    "/api/items/{id}",
                    post(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
                ),
        )
    }

    #[tokio::test]
    async fn request_id_header_present_and_valid() {
        let app = test_router();

        // Absent client request ID -> fresh server-generated ID matching extension.
        let res = app
            .clone()
            .oneshot(Request::builder().uri("/ok").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let header_id = res
            .headers()
            .get(REQUEST_ID_HEADER)
            .expect("x-request-id header must be present")
            .to_str()
            .unwrap()
            .to_owned();
        assert!(
            is_valid_request_id(&header_id),
            "invalid request id format: {header_id}"
        );
        let ext_id = response_text(res).await;
        assert_eq!(header_id, ext_id);

        // Client-provided request IDs (normal, empty, malformed) are never trusted or copied.
        for client_value in ["client-spoofed-id-123", "", "../evil;drop-table"] {
            let res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/ok")
                        .header(REQUEST_ID_HEADER, client_value)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let server_id = res
                .headers()
                .get(REQUEST_ID_HEADER)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            assert_ne!(server_id, client_value);
            assert!(
                is_valid_request_id(&server_id),
                "invalid server request id: {server_id}"
            );
            let ext_id = response_text(res).await;
            assert_eq!(server_id, ext_id);
        }
    }

    #[tokio::test]
    async fn server_error_reuses_console_request_id_from_handler() {
        let res = test_router()
            .oneshot(
                Request::builder()
                    .uri("/fail-tagged")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
        let header_id = res
            .headers()
            .get(REQUEST_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let entries = console_log().snapshot();
        assert!(
            entries
                .iter()
                .any(|e| e.source == "http" && e.request_id.as_deref() == Some("gw-tagged-test"))
        );
        assert!(
            !entries
                .iter()
                .any(|e| e.request_id.as_deref() == Some(header_id.as_str()))
        );
    }

    #[tokio::test]
    async fn server_error_logs_one_correlated_entry() {
        let app = test_router();
        let res = app
            .oneshot(
                Request::builder()
                    .uri("/fail-500")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let req_id = res
            .headers()
            .get(REQUEST_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert!(is_valid_request_id(&req_id));

        let matches: Vec<_> = console_log()
            .snapshot()
            .into_iter()
            .filter(|entry| entry.request_id.as_deref() == Some(req_id.as_str()))
            .collect();
        assert_eq!(matches.len(), 1, "expected exactly one 5xx log entry");
        let entry = &matches[0];
        assert_eq!(entry.level, LogLevel::Error);
        assert_eq!(entry.source, "http");
        assert_eq!(entry.status, Some(500));
        assert!(entry.duration_ms.is_some());
        assert!(
            entry.message.contains("route=/fail-500"),
            "unexpected message: {}",
            entry.message
        );
        assert!(
            entry.message.contains("category=internal_server_error")
                && entry.category.as_deref() == Some("internal_server_error")
                && entry.operation.as_deref() == Some("/fail-500"),
            "unexpected message: {}",
            entry.message
        );

        // Also verify production_router wiring emits one correlated entry on 503.
        let prod = production_router(None, Arc::new(SystemClock));
        let res = prod
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
        let prod_req_id = res
            .headers()
            .get(REQUEST_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert!(is_valid_request_id(&prod_req_id));

        let prod_matches: Vec<_> = console_log()
            .snapshot()
            .into_iter()
            .filter(|entry| entry.request_id.as_deref() == Some(prod_req_id.as_str()))
            .collect();
        assert_eq!(prod_matches.len(), 1);
        assert_eq!(prod_matches[0].status, Some(503));
        assert!(prod_matches[0].message.contains("route=/api/settings"));
        assert!(
            prod_matches[0]
                .message
                .contains("category=service_unavailable")
        );
    }

    #[tokio::test]
    async fn log_entry_excludes_query_header_body() {
        let app = test_router();

        let path_secret = "sk-secret-path-param-999";
        let query_secret_a = "sk-secret-query-111";
        let query_secret_b = "tok-query-222";
        let auth_secret = "secret-bearer-333";
        let cookie_secret = "secret-cookie-444";
        let spoofed_req_id = "spoofed-header-555";
        let body_secret_a = "secret-body-666";
        let body_secret_b = "secret-password-777";

        let uri =
            format!("/api/items/{path_secret}?api_key={query_secret_a}&token={query_secret_b}");
        let body = format!(r#"{{"prompt":"{body_secret_a}","password":"{body_secret_b}"}}"#);

        let res = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(uri)
                    .header("authorization", format!("Bearer {auth_secret}"))
                    .header("cookie", format!("session={cookie_secret}"))
                    .header(REQUEST_ID_HEADER, spoofed_req_id)
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let req_id = res
            .headers()
            .get(REQUEST_ID_HEADER)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert_ne!(req_id, spoofed_req_id);
        assert!(is_valid_request_id(&req_id));

        let matches: Vec<_> = console_log()
            .snapshot()
            .into_iter()
            .filter(|entry| entry.request_id.as_deref() == Some(req_id.as_str()))
            .collect();
        assert_eq!(matches.len(), 1);
        let entry = &matches[0];
        assert!(
            entry.message.contains("route=/api/items/{id}"),
            "expected fixed route template, got: {}",
            entry.message
        );

        let serialized = serde_json::to_string(entry).unwrap();
        for forbidden in [
            path_secret,
            query_secret_a,
            query_secret_b,
            auth_secret,
            cookie_secret,
            spoofed_req_id,
            body_secret_a,
            body_secret_b,
        ] {
            assert!(
                !serialized.contains(forbidden),
                "log entry leaked forbidden value {forbidden}: {serialized}"
            );
        }
    }

    #[tokio::test]
    async fn non_5xx_does_not_log() {
        let app = test_router();

        for (uri, expected_status) in [
            ("/ok", StatusCode::OK),
            ("/redirect", StatusCode::FOUND),
            ("/bad-request", StatusCode::BAD_REQUEST),
            ("/unauthorized", StatusCode::UNAUTHORIZED),
            ("/does-not-exist", StatusCode::NOT_FOUND),
        ] {
            let res = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), expected_status, "{uri}");
            let req_id = res
                .headers()
                .get(REQUEST_ID_HEADER)
                .expect("x-request-id header must be present on non-5xx")
                .to_str()
                .unwrap()
                .to_owned();
            assert!(is_valid_request_id(&req_id), "{uri}: {req_id}");

            let matches: Vec<_> = console_log()
                .snapshot()
                .into_iter()
                .filter(|entry| entry.request_id.as_deref() == Some(req_id.as_str()))
                .collect();
            assert!(
                matches.is_empty(),
                "non-5xx route {uri} ({expected_status}) should not log, got: {matches:?}"
            );
        }
    }

    #[tokio::test]
    async fn concurrent_requests_do_not_cross_associate() {
        let app = test_router();
        let mut join_set = JoinSet::new();

        for idx in 0..24usize {
            let router = app.clone();
            let (uri, expected_status) = match idx % 3 {
                0 => ("/ok", StatusCode::OK),
                1 => ("/fail-500", StatusCode::INTERNAL_SERVER_ERROR),
                _ => ("/fail-503", StatusCode::SERVICE_UNAVAILABLE),
            };
            join_set.spawn(async move {
                let res = router
                    .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                assert_eq!(res.status(), expected_status);
                let header_id = res
                    .headers()
                    .get(REQUEST_ID_HEADER)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned();
                let ext_id = response_text(res).await;
                (uri, expected_status, header_id, ext_id)
            });
        }

        let mut results = Vec::new();
        while let Some(item) = join_set.join_next().await {
            results.push(item.unwrap());
        }

        let mut seen_ids = HashSet::new();
        let snapshot = console_log().snapshot();
        for (uri, expected_status, header_id, ext_id) in results {
            assert!(is_valid_request_id(&header_id));
            assert_eq!(
                header_id, ext_id,
                "handler extension request_id must match response header"
            );
            assert!(
                seen_ids.insert(header_id.clone()),
                "duplicate request_id detected: {header_id}"
            );

            let matches: Vec<_> = snapshot
                .iter()
                .filter(|entry| entry.request_id.as_deref() == Some(header_id.as_str()))
                .collect();
            if expected_status.is_server_error() {
                assert_eq!(matches.len(), 1, "{uri} ({header_id})");
                assert_eq!(matches[0].status, Some(expected_status.as_u16()));
                assert!(
                    matches[0].message.contains(&format!("route={uri}")),
                    "wrong route label for {header_id}: {}",
                    matches[0].message
                );
            } else {
                assert!(matches.is_empty(), "2xx should not log: {header_id}");
            }
        }
    }
}
