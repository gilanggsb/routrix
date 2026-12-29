//! Custom upstream headers of a connection: `data.headers = [{name, value}]`.
//! A value may refer to the environment store as `{{NAME}}`. Every upstream path
//! resolves them here.

use std::{cmp::Reverse, collections::HashSet};

use axum::{
    Json,
    http::{HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::shared::{
    db_core::{Database, DbError, is_sensitive_header_name},
    http::{ApiError, map_db_error},
    keys::ExternalKeyProvider,
    security::REDACTED,
};

use super::env_vars::{EnvVarError, is_valid_name, resolve_env_var};

const MAX_HEADERS: usize = 20;

/// Headers Routrix or the HTTP client sets itself.
const RESERVED_NAMES: &[&str] = &[
    "authorization",
    "x-api-key",
    "anthropic-version",
    "host",
    "content-length",
    "content-type",
    "transfer-encoding",
];

/// A piece of a header value.
enum Part<'a> {
    Text(&'a str),
    Ref(&'a str),
}

/// Splits `value` at every exact `{{NAME}}`. Anything else is literal text.
fn parts(value: &str) -> Vec<Part<'_>> {
    let mut out = Vec::new();
    let (mut start, mut from) = (0, 0);
    while let Some(open) = value[from..].find("{{").map(|at| from + at) {
        let name_at = open + 2;
        let name = value[name_at..]
            .find("}}")
            .map(|len| &value[name_at..name_at + len])
            .filter(|name| is_valid_name(name));
        match name {
            Some(name) => {
                out.push(Part::Text(&value[start..open]));
                out.push(Part::Ref(name));
                from = name_at + name.len() + 2;
                start = from;
            }
            None => from = open + 1,
        }
    }
    out.push(Part::Text(&value[start..]));
    out
}

/// Names of the environment variables that `headers` refers to.
pub(crate) fn header_refs(headers: &Value) -> HashSet<&str> {
    headers
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|header| header["value"].as_str())
        .flat_map(parts)
        .filter_map(|part| match part {
            Part::Ref(name) => Some(name),
            Part::Text(_) => None,
        })
        .collect()
}

/// `headers` is the `headers` value of a connection; absent (`null`) is valid.
pub(crate) fn validate_headers(headers: &Value) -> Result<(), ApiError> {
    if headers.is_null() {
        return Ok(());
    }
    let headers = headers.as_array().ok_or(ApiError::InvalidInput)?;
    if headers.len() > MAX_HEADERS {
        return Err(ApiError::InvalidInput);
    }
    let mut seen = HashSet::new();
    for header in headers {
        let (Some(name), Some(value)) = (header["name"].as_str(), header["value"].as_str()) else {
            return Err(ApiError::InvalidInput);
        };
        // `HeaderName` lowercases, so duplicates differing in case are caught.
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| ApiError::InvalidInput)?;
        let literal_secret = is_sensitive_header_name(name.as_str())
            && !parts(value).iter().any(|part| matches!(part, Part::Ref(_)));
        if RESERVED_NAMES.contains(&name.as_str())
            || value.is_empty()
            || HeaderValue::from_str(value).is_err()
            || literal_secret
            || !seen.insert(name)
        {
            return Err(ApiError::InvalidInput);
        }
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct ResolvedHeaders {
    pub(crate) headers: Vec<(String, String)>,
    /// Strings that must not reach a log, longest first.
    pub(crate) secrets: Vec<String>,
}

#[derive(Debug)]
pub(crate) enum HeaderError {
    /// Stored headers that a write would reject, for example from an import.
    Invalid,
    MissingVar(String),
    /// The header whose resolved value cannot be sent.
    BadValue(String),
    Db(DbError),
}

impl IntoResponse for HeaderError {
    fn into_response(self) -> Response {
        let message = match self {
            Self::Invalid => "connection has an invalid custom header".to_owned(),
            Self::MissingVar(name) => format!("environment variable {name} is not set"),
            Self::BadValue(name) => format!("custom header {name} has an invalid value"),
            Self::Db(error) => return map_db_error(error).into_response(),
        };
        (StatusCode::BAD_GATEWAY, Json(json!({"error": message}))).into_response()
    }
}

/// The headers to send, with every reference replaced. A value that is not an
/// array means the connection has no custom headers.
pub(crate) async fn resolve_headers(
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    headers: &Value,
) -> Result<ResolvedHeaders, HeaderError> {
    let mut resolved = ResolvedHeaders::default();
    let Some(items) = headers.as_array() else {
        return Ok(resolved);
    };
    validate_headers(headers).map_err(|_| HeaderError::Invalid)?;
    for header in items {
        let name = header["name"].as_str().unwrap_or_default();
        let mut value = String::new();
        let mut has_ref = false;
        for part in parts(header["value"].as_str().unwrap_or_default()) {
            match part {
                Part::Text(text) => value.push_str(text),
                Part::Ref(var) => {
                    let secret =
                        resolve_env_var(db, keys, var)
                            .await
                            .map_err(|error| match error {
                                EnvVarError::Missing(var) => HeaderError::MissingVar(var),
                                EnvVarError::Db(error) => HeaderError::Db(error),
                            })?;
                    value.push_str(&secret);
                    resolved.secrets.push(secret);
                    has_ref = true;
                }
            }
        }
        if HeaderValue::from_str(&value).is_err() {
            return Err(HeaderError::BadValue(name.to_owned()));
        }
        if has_ref {
            resolved.secrets.push(value.clone());
        }
        resolved.headers.push((name.to_owned(), value));
    }
    resolved.secrets.sort_by_key(|secret| Reverse(secret.len()));
    Ok(resolved)
}

/// Replaces every secret in `text`, also in its JSON-escaped form.
pub(crate) fn redact_secrets(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_owned();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        text = text.replace(secret.as_str(), REDACTED);
        let quoted = Value::from(secret.as_str()).to_string();
        text = text.replace(&quoted[1..quoted.len() - 1], REDACTED);
    }
    text
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{header_refs, redact_secrets, validate_headers};

    fn one(name: &str, value: &str) -> Value {
        json!([{"name": name, "value": value}])
    }

    #[test]
    fn literal_sensitive_header_rejected() {
        for name in [
            "x-auth-token",
            "X-Client-Secret",
            "x-password",
            "x-api-key-2",
            "x-apikey",
            "Proxy-Authorization",
            "Cookie",
            "x-session-cookie",
        ] {
            assert!(validate_headers(&one(name, "plain")).is_err(), "{name}");
            assert!(validate_headers(&one(name, "{{lower}}")).is_err(), "{name}");
            assert!(
                validate_headers(&one(name, "Bearer {{X}}")).is_ok(),
                "{name}"
            );
        }
    }

    #[test]
    fn reserved_header_rejected() {
        for name in [
            "Authorization",
            "x-api-key",
            "Anthropic-Version",
            "Host",
            "Content-Length",
            "content-type",
            "Transfer-Encoding",
        ] {
            assert!(validate_headers(&one(name, "{{X}}")).is_err(), "{name}");
        }
    }

    #[test]
    fn crlf_rejected() {
        for headers in [
            one("x-a", "v\r\nx-b: 1"),
            one("x-a", "v\n"),
            one("x-a\r\n", "v"),
            one("x a", "v"),
            one("", "v"),
            one("x-a", ""),
        ] {
            assert!(validate_headers(&headers).is_err(), "{headers}");
        }
    }

    #[test]
    fn shape_count_and_duplicates() {
        let many = |count: usize| {
            Value::from(
                (0..count)
                    .map(|i| json!({"name": format!("x-{i}"), "value": "v"}))
                    .collect::<Vec<_>>(),
            )
        };
        for headers in [Value::Null, json!([]), many(20), one("x-a", "{{ X }} {{")] {
            assert!(validate_headers(&headers).is_ok(), "{headers}");
        }
        for headers in [
            json!({"x-a": "v"}),
            json!(["x-a"]),
            json!([{"name": "x-a"}]),
            json!([{"name": "x-a", "value": 1}]),
            json!([{"name": "x-a", "value": "1"}, {"name": "X-A", "value": "2"}]),
            many(21),
        ] {
            assert!(validate_headers(&headers).is_err(), "{headers}");
        }
    }

    #[test]
    fn refs_are_exact_and_secrets_are_redacted() {
        let headers = one("x-a", "{{{A}}} {{B}}{{c}} {{D");
        let mut refs: Vec<&str> = header_refs(&headers).into_iter().collect();
        refs.sort_unstable();
        assert_eq!(refs, ["A", "B"]);

        let secrets = ["a\"b".to_owned()];
        assert_eq!(
            redact_secrets(r#"raw a"b json a\"b"#, &secrets),
            "raw [REDACTED] json [REDACTED]"
        );
    }
}
