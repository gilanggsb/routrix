use super::*;
use std::ffi::OsString;

fn env(value: &str) -> Option<OsString> {
    Some(OsString::from(value))
}

#[test]
fn stream_limits_default_when_unset_or_empty() {
    for value in [None, env("")] {
        let limits = resolve_stream_limits(|_| value.clone()).unwrap();
        assert_eq!(limits.handshake_timeout, Duration::from_secs(60));
        assert_eq!(limits.idle_timeout, Duration::from_secs(120));
        assert_eq!(limits.max_event_bytes, 16 * 1024 * 1024);
        assert_eq!(limits.max_total_bytes, None);
    }
}

#[test]
fn stream_limits_read_each_variable() {
    let limits = resolve_stream_limits(|name| match name {
        STREAM_HANDSHAKE_TIMEOUT_ENV => env("5"),
        STREAM_IDLE_TIMEOUT_ENV => env("7"),
        STREAM_MAX_EVENT_BYTES_ENV => env("1024"),
        STREAM_MAX_TOTAL_BYTES_ENV => env("4096"),
        _ => None,
    })
    .unwrap();
    assert_eq!(limits.handshake_timeout, Duration::from_secs(5));
    assert_eq!(limits.idle_timeout, Duration::from_secs(7));
    assert_eq!(limits.max_event_bytes, 1024);
    assert_eq!(limits.max_total_bytes, Some(4096));
}

#[test]
fn stream_limits_reject_zero_and_non_numbers_by_name() {
    for variable in [
        STREAM_HANDSHAKE_TIMEOUT_ENV,
        STREAM_IDLE_TIMEOUT_ENV,
        STREAM_MAX_EVENT_BYTES_ENV,
        STREAM_MAX_TOTAL_BYTES_ENV,
    ] {
        for value in ["0", "-1", "ten", "1.5"] {
            let error =
                resolve_stream_limits(|name| (name == variable).then(|| value.into())).unwrap_err();
            assert!(error.contains(variable), "{error}");
        }
    }
}
