use std::fs;

use super::{
    super::{
        AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS,
        SESSION_TAG_LEN, SessionToken, hex_decode, hex_encode,
    },
    DeterministicRandom, default_origin, provisioned, test_path,
};

#[test]
fn sessions_are_distinct_and_round_trip() {
    let config = provisioned(CookieTransport::LoopbackHttp);
    let codec = config.session_codec();
    let rng = DeterministicRandom::new(10);
    let first = codec.issue_with_random(1_000, &rng).unwrap();
    let second = codec.issue_with_random(1_000, &rng).unwrap();
    assert!(first != second, "issued sessions must be distinct");
    let first_claims = codec.verify(&first, 1_000).unwrap();
    let second_claims = codec.verify(&second, 1_000).unwrap();
    assert!(first_claims.id() != second_claims.id());
    assert_eq!(first_claims.issued_at(), 1_000);
    assert_eq!(first_claims.expires_at(), 1_000 + MIN_SESSION_LIFETIME_SECS);
    assert!(first_claims.csrf_binding() != second_claims.csrf_binding());
}

#[test]
fn session_expiry_boundary_future_issue_and_overflow_fail_closed() {
    let config = provisioned(CookieTransport::LoopbackHttp);
    let codec = config.session_codec();
    let token = codec
        .issue_with_random(1_000, &DeterministicRandom::new(20))
        .unwrap();
    assert!(codec.verify(&token, 999).is_err());
    assert!(
        codec
            .issue_with_random(0, &DeterministicRandom::new(19))
            .is_err()
    );
    assert!(
        codec
            .verify(&token, 1_000 + MIN_SESSION_LIFETIME_SECS - 1)
            .is_ok()
    );
    assert!(
        codec
            .verify(&token, 1_000 + MIN_SESSION_LIFETIME_SECS)
            .is_err()
    );
    assert!(
        codec
            .issue_with_random(u64::MAX, &DeterministicRandom::new(21))
            .is_err()
    );
}

#[test]
fn session_rejects_tamper_wrong_key_malformed_hex_and_unknown_version() {
    let config = provisioned(CookieTransport::Https);
    let token = config
        .session_codec()
        .issue_with_random(2_000, &DeterministicRandom::new(30))
        .unwrap();

    let mut tampered = token.encoded.clone().into_bytes();
    let last = tampered.len() - 1;
    tampered[last] = if tampered[last] == b'a' { b'b' } else { b'a' };
    let tampered =
        SessionToken::from_cookie_value(std::str::from_utf8(&tampered).unwrap()).unwrap();
    assert!(config.session_codec().verify(&tampered, 2_000).is_err());

    let other_path = test_path("rotated-config");
    AuthConfig::provision_with_random(
        &other_path,
        b"synthetic password",
        b"synthetic cli token",
        CookieTransport::Https,
        default_origin(CookieTransport::Https),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &DeterministicRandom::new(99),
    )
    .unwrap();
    let other = AuthConfig::load(&other_path).unwrap();
    fs::remove_file(other_path).unwrap();
    assert!(other.session_codec().verify(&token, 2_000).is_err());
    for malformed in ["", "0", "gg", "00"] {
        assert!(SessionToken::from_cookie_value(malformed).is_err());
    }

    let mut unknown = hex_decode(&token.encoded).unwrap();
    unknown[0] = 2;
    let tag_start = unknown.len() - SESSION_TAG_LEN;
    let tag = ring::hmac::sign(
        &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &config.session_key),
        &unknown[..tag_start],
    );
    unknown[tag_start..].copy_from_slice(tag.as_ref());
    let unknown = SessionToken {
        encoded: hex_encode(&unknown),
    };
    assert!(config.session_codec().verify(&unknown, 2_000).is_err());
}

#[test]
fn refresh_tokens_round_trip_domain_separate_and_enforce_expiry_and_flags() {
    let loopback = provisioned(CookieTransport::LoopbackHttp);
    let refresh = loopback
        .refresh_codec()
        .issue_with_random(5_000, None, &DeterministicRandom::new(70))
        .unwrap();
    let claims = loopback.refresh_codec().verify(&refresh, 5_000).unwrap();
    assert_eq!(claims.issued_at(), 5_000);
    assert_eq!(
        claims.expires_at(),
        5_000 + loopback.refresh_lifetime_secs()
    );

    let rotated = loopback
        .refresh_codec()
        .issue_with_random(
            5_010,
            Some(claims.family_id()),
            &DeterministicRandom::new(71),
        )
        .unwrap();
    let rotated_claims = loopback.refresh_codec().verify(&rotated, 5_010).unwrap();
    assert_eq!(rotated_claims.family_id(), claims.family_id());
    assert_ne!(rotated_claims.id(), claims.id());

    assert!(
        loopback
            .refresh_codec()
            .verify(&refresh, 5_000 + loopback.refresh_lifetime_secs() - 1)
            .is_ok()
    );
    assert!(
        loopback
            .refresh_codec()
            .verify(&refresh, 5_000 + loopback.refresh_lifetime_secs())
            .is_err()
    );
    assert!(loopback.refresh_codec().verify(&refresh, 4_999).is_err());

    assert!(
        super::super::RefreshToken::from_cookie_value(
            &loopback
                .session_codec()
                .issue_with_random(5_000, &DeterministicRandom::new(72))
                .unwrap()
                .encoded
        )
        .is_err()
    );
    assert!(SessionToken::from_cookie_value(&refresh.encoded).is_err());

    let cookie = loopback.refresh_cookie(&refresh);
    assert!(cookie.starts_with("routrix_refresh="));
    assert!(cookie.ends_with(&format!(
        "; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        loopback.refresh_lifetime_secs()
    )));
    assert!(!cookie.contains("; Secure"));
    assert_eq!(
        loopback.clear_refresh_cookie(),
        "routrix_refresh=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
    );

    let parsed = loopback
        .parse_refresh_cookie_headers(&[format!("routrix_refresh={}", refresh.encoded).as_bytes()])
        .unwrap()
        .unwrap();
    assert!(parsed == refresh);

    let https = provisioned(CookieTransport::Https);
    let https_refresh = https
        .refresh_codec()
        .issue_with_random(5_000, None, &DeterministicRandom::new(73))
        .unwrap();
    let https_cookie = https.refresh_cookie(&https_refresh);
    assert!(https_cookie.starts_with("__Host-routrix_refresh="));
    assert!(https_cookie.ends_with("; Secure"));
    assert_eq!(
        https.clear_refresh_cookie(),
        "__Host-routrix_refresh=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
    );
}
