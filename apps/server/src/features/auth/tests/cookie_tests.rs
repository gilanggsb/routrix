use std::fs;

use super::{
    super::{
        AuthConfig, CookieTransport, MAX_COOKIE_HEADER_BYTES, MAX_COOKIE_HEADER_COUNT,
        MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS, session::SESSION_TOKEN_ENCODED_LEN,
    },
    DeterministicRandom, default_origin, provisioned, test_path,
};

#[test]
fn cookie_flags_are_exact_for_each_transport_and_clear_form() {
    let loopback = provisioned(CookieTransport::LoopbackHttp);
    let token = loopback
        .session_codec()
        .issue_with_random(3_000, &DeterministicRandom::new(40))
        .unwrap();
    let cookie = loopback.session_cookie(&token);
    assert!(cookie.starts_with("routrix_session="));
    assert!(cookie.ends_with(&format!(
        "; Path=/; HttpOnly; SameSite=Lax; Max-Age={MIN_SESSION_LIFETIME_SECS}"
    )));
    assert!(!cookie.contains("; Secure"));
    assert_eq!(
        loopback.clear_session_cookie(),
        "routrix_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
    );

    let https = provisioned(CookieTransport::Https);
    let token = https
        .session_codec()
        .issue_with_random(3_000, &DeterministicRandom::new(41))
        .unwrap();
    let cookie = https.session_cookie(&token);
    assert!(cookie.starts_with("__Host-routrix_session="));
    assert!(cookie.ends_with(&format!(
        "; Path=/; HttpOnly; SameSite=Lax; Max-Age={MIN_SESSION_LIFETIME_SECS}; Secure"
    )));
    assert_eq!(
        https.clear_session_cookie(),
        "__Host-routrix_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
    );
}

#[test]
fn cookie_parser_reads_all_headers_and_rejects_duplicate_or_malformed_values() {
    let config = provisioned(CookieTransport::LoopbackHttp);
    let token = config
        .session_codec()
        .issue_with_random(4_000, &DeterministicRandom::new(50))
        .unwrap();
    let target = format!("routrix_session={}", token.encoded);
    let parsed = config
        .parse_session_cookie_headers(&[b"other=ok", target.as_bytes()])
        .unwrap()
        .unwrap();
    assert!(parsed == token);

    let duplicate = format!("{target}; routrix_session={}", token.encoded);
    assert!(
        config
            .parse_session_cookie_headers(&[duplicate.as_bytes()])
            .is_err()
    );
    for malformed in [
        &b"missing-equals"[..],
        &b"bad name=value"[..],
        &b"other=has space"[..],
        &b"other=has,comma"[..],
        &b"other=control\x01"[..],
        &b"other=value "[..],
        &b"other=value\t"[..],
        &[0xff][..],
    ] {
        assert!(config.parse_session_cookie_headers(&[malformed]).is_err());
    }
    let trailing_target_space = format!("{target} ");
    let trailing_target_tab = format!("{target}\t");
    assert!(
        config
            .parse_session_cookie_headers(&[trailing_target_space.as_bytes()])
            .is_err()
    );
    assert!(
        config
            .parse_session_cookie_headers(&[trailing_target_tab.as_bytes()])
            .is_err()
    );
    let separated = format!("other=ok; \t{target}");
    assert!(
        config
            .parse_session_cookie_headers(&[separated.as_bytes()])
            .unwrap()
            == Some(token)
    );
}

#[test]
fn cookie_parser_rejects_bounded_input_violations_before_token_decode() {
    let config = provisioned(CookieTransport::LoopbackHttp);
    let oversized_target = format!(
        "routrix_session={}",
        "a".repeat(SESSION_TOKEN_ENCODED_LEN + 1)
    );
    assert!(
        config
            .parse_session_cookie_headers(&[oversized_target.as_bytes()])
            .is_err()
    );

    let oversized_unrelated = vec![b'a'; MAX_COOKIE_HEADER_BYTES + 1];
    assert!(
        config
            .parse_session_cookie_headers(&[&oversized_unrelated])
            .is_err()
    );

    let headers = vec![&b"a=b"[..]; MAX_COOKIE_HEADER_COUNT + 1];
    assert!(config.parse_session_cookie_headers(&headers).is_err());
}

#[cfg(unix)]
#[test]
fn config_paths_reject_intermediate_symlink_and_traversal() {
    use std::os::unix::fs::symlink;

    let root = test_path("path-root");
    let real = root.join("real");
    fs::create_dir_all(&real).unwrap();
    let config_path = real.join("auth.bin");
    AuthConfig::provision_with_random(
        &config_path,
        b"synthetic password",
        b"synthetic cli token",
        CookieTransport::Https,
        default_origin(CookieTransport::Https),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &DeterministicRandom::new(61),
    )
    .unwrap();
    let linked = root.join("linked");
    symlink(&real, &linked).unwrap();
    assert!(AuthConfig::load(&linked.join("auth.bin")).is_err());
    assert!(
        AuthConfig::provision_with_random(
            &linked.join("new.bin"),
            b"synthetic password",
            b"synthetic cli token",
            CookieTransport::Https,
            default_origin(CookieTransport::Https),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(62),
        )
        .is_err()
    );
    assert!(AuthConfig::load(&real.join("..").join("real").join("auth.bin")).is_err());
    assert!(
        AuthConfig::provision_with_random(
            &real.join("..").join("real").join("new.bin"),
            b"synthetic password",
            b"synthetic cli token",
            CookieTransport::Https,
            default_origin(CookieTransport::Https),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(63),
        )
        .is_err()
    );
    fs::remove_dir_all(root).unwrap();
}
