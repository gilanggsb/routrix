use serde_json::Value;

use crate::shared::{security::REDACTED, storage::redact_sensitive_json_fields};

pub fn sanitize_request_details_json(value: &mut Value) {
    redact_sensitive_json_fields(value);
    scrub_nested_headers_recursive(value, false);
}

pub(crate) fn is_sensitive_header_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "cookie2"
            | "set-cookie"
            | "x-api-key"
            | "api-key"
    ) || lower.starts_with("x-routrix-")
        || lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
        || lower.contains("api-key")
        || lower.contains("apikey")
        || lower.contains("authorization")
        || lower.contains("cookie")
}

fn is_explicit_sensitive_header(lower: &str) -> bool {
    matches!(
        lower,
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "cookie2"
            | "set-cookie"
            | "x-api-key"
            | "api-key"
    )
}

fn redact_header_value(inner: &mut Value, inside_headers_map: bool) {
    match inner {
        Value::String(text) if !text.is_empty() => *text = REDACTED.to_owned(),
        Value::Array(arr) => {
            for entry in arr {
                if let Value::String(text) = entry
                    && !text.is_empty()
                {
                    *text = REDACTED.to_owned();
                }
            }
        }
        _ => scrub_nested_headers_recursive(inner, inside_headers_map),
    }
}

fn scrub_nested_headers_recursive(value: &mut Value, inside_headers_map: bool) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map.iter_mut() {
                let lower = key.to_ascii_lowercase();
                let is_headers_container = matches!(
                    lower.as_str(),
                    "headers" | "requestheaders" | "responseheaders"
                );
                if (inside_headers_map || is_explicit_sensitive_header(&lower))
                    && is_sensitive_header_name(&lower)
                {
                    redact_header_value(inner, inside_headers_map);
                } else {
                    scrub_nested_headers_recursive(
                        inner,
                        inside_headers_map || is_headers_container,
                    );
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub_nested_headers_recursive(item, inside_headers_map);
            }
        }
        _ => {}
    }
}
