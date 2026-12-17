use std::fs;

use ring::rand::SystemRandom;

use super::{
    super::{
        AuthConfig, AuthError, CookieTransport, DEFAULT_PASSWORD, LEGACY_DEV_PASSWORD,
        MAX_ORIGIN_BYTES, MAX_PBKDF2_ITERATIONS, MAX_SECRET_BYTES, MAX_SESSION_LIFETIME_SECS,
        MIN_PASSWORD_BYTES, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS, RandomSource,
        config_codec::{MAX_CONFIG_BYTES, validate_origin},
    },
    DeterministicRandom, default_origin, provisioned, test_path,
};

#[test]
fn config_provision_load_roundtrip_and_verifiers() {
    let config = provisioned(CookieTransport::LoopbackHttp);
    assert_eq!(config.cookie_transport(), CookieTransport::LoopbackHttp);
    assert_eq!(config.session_lifetime_secs(), MIN_SESSION_LIFETIME_SECS);
    assert_eq!(
        config.canonical_origin(),
        default_origin(CookieTransport::LoopbackHttp)
    );
    assert!(config.verify_password(b"synthetic password").is_ok());
    assert!(config.verify_password(b"wrong password").is_err());
    assert!(config.verify_cli_token(b"synthetic cli token").is_ok());
    assert!(config.verify_cli_token(b"wrong cli token").is_err());
}

#[cfg(unix)]
#[test]
fn provisioned_config_has_0600_mode() {
    use std::os::unix::fs::PermissionsExt;
    let path = test_path("mode");
    AuthConfig::provision_with_random(
        &path,
        b"synthetic password",
        b"synthetic cli token",
        CookieTransport::Https,
        default_origin(CookieTransport::Https),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &DeterministicRandom::new(2),
    )
    .unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn provisioned_file_contains_no_plaintext_inputs() {
    let path = test_path("plaintext");
    let password = b"synthetic-password-marker";
    let cli = b"synthetic-cli-marker";
    AuthConfig::provision_with_random(
        &path,
        password,
        cli,
        CookieTransport::LoopbackHttp,
        default_origin(CookieTransport::LoopbackHttp),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &DeterministicRandom::new(3),
    )
    .unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(!bytes.windows(password.len()).any(|part| part == password));
    assert!(!bytes.windows(cli.len()).any(|part| part == cli));
    fs::remove_file(path).unwrap();
}

#[test]
fn config_rejects_malformed_truncated_trailing_unknown_and_out_of_range() {
    let path = test_path("mutations");
    AuthConfig::provision_with_random(
        &path,
        b"synthetic password",
        b"synthetic cli token",
        CookieTransport::LoopbackHttp,
        default_origin(CookieTransport::LoopbackHttp),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &DeterministicRandom::new(4),
    )
    .unwrap();
    let valid = fs::read(&path).unwrap();

    let mut cases = vec![Vec::new(), valid[..valid.len() - 1].to_vec()];
    let mut trailing = valid.clone();
    trailing.push(0);
    cases.push(trailing);
    let mut bad_magic = valid.clone();
    bad_magic[0] ^= 1;
    cases.push(bad_magic);
    let mut bad_version = valid.clone();
    bad_version[8] = 3;
    cases.push(bad_version);
    let mut bad_mode = valid.clone();
    bad_mode[9] = 9;
    cases.push(bad_mode);
    let mut weak_iterations = valid.clone();
    weak_iterations[10..14].copy_from_slice(&(MIN_PBKDF2_ITERATIONS - 1).to_be_bytes());
    cases.push(weak_iterations);
    let mut high_iterations = valid.clone();
    high_iterations[10..14].copy_from_slice(&(MAX_PBKDF2_ITERATIONS + 1).to_be_bytes());
    cases.push(high_iterations);
    let mut short_lifetime = valid.clone();
    short_lifetime[14..22].copy_from_slice(&(MIN_SESSION_LIFETIME_SECS - 1).to_be_bytes());
    cases.push(short_lifetime);
    let mut long_lifetime = valid.clone();
    long_lifetime[14..22].copy_from_slice(&(MAX_SESSION_LIFETIME_SECS + 1).to_be_bytes());
    cases.push(long_lifetime);

    for bytes in cases {
        fs::write(&path, bytes).unwrap();
        assert!(AuthConfig::load(&path).is_err());
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn config_parser_rejects_wrong_length_fields() {
    let config = provisioned(CookieTransport::Https);
    let encoded = config.encode_for_test();
    for length in [encoded.len() - 1, encoded.len() + 1] {
        let mut candidate = encoded.clone();
        candidate.resize(length, 0);
        assert!(AuthConfig::parse(&candidate).is_err());
    }
}

#[test]
fn config_loader_rejects_oversized_file() {
    let path = test_path("oversized-file");
    fs::write(&path, vec![0u8; MAX_CONFIG_BYTES + 1]).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(AuthConfig::load(&path).is_err());
    fs::remove_file(path).unwrap();
}

#[cfg(unix)]
#[test]
fn config_loader_rejects_symlink_and_insecure_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let real = test_path("real-config");
    AuthConfig::provision_with_random(
        &real,
        b"synthetic password",
        b"synthetic cli token",
        CookieTransport::Https,
        default_origin(CookieTransport::Https),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &DeterministicRandom::new(6),
    )
    .unwrap();
    let link = test_path("config-link");
    symlink(&real, &link).unwrap();
    assert!(AuthConfig::load(&link).is_err());

    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(AuthConfig::load(&real).is_err());
    fs::set_permissions(&real, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(AuthConfig::load(&real).is_err());

    fs::remove_file(link).unwrap();
    fs::remove_file(real).unwrap();
}

#[test]
fn config_rejects_malformed_mismatched_and_oversized_origins() {
    for (mode, origin) in [
        (CookieTransport::LoopbackHttp, "https://localhost:8080"),
        (CookieTransport::LoopbackHttp, "http://example.com"),
        (CookieTransport::LoopbackHttp, "http://localhost/path"),
        (CookieTransport::LoopbackHttp, "http://user@localhost"),
        (CookieTransport::LoopbackHttp, "http://localhost?query"),
        (CookieTransport::LoopbackHttp, "http://localhost#fragment"),
        (CookieTransport::Https, "http://localhost:8443"),
        (CookieTransport::Https, "https://example.com/path"),
        (CookieTransport::Https, "not-an-origin"),
    ] {
        assert!(validate_origin(mode, origin).is_err(), "accepted {origin}");
    }
    let oversized = format!("https://{}.example", "a".repeat(MAX_ORIGIN_BYTES));
    assert!(validate_origin(CookieTransport::Https, &oversized).is_err());
    assert!(validate_origin(CookieTransport::LoopbackHttp, "http://[::1]:8080").is_ok());
    assert!(validate_origin(CookieTransport::Https, "https://example.com").is_ok());

    let mut mismatched = provisioned(CookieTransport::LoopbackHttp).encode_for_test();
    mismatched[9] = CookieTransport::Https.encode();
    assert!(AuthConfig::parse(&mismatched).is_err());
    let origin_len = u16::from_be_bytes(mismatched[22..24].try_into().unwrap()) as usize;
    mismatched[22..24].copy_from_slice(&((origin_len + 1) as u16).to_be_bytes());
    assert!(AuthConfig::parse(&mismatched).is_err());
}

#[test]
fn provisioning_rejects_empty_and_oversized_secrets() {
    let path = test_path("secret-size");
    let rng = DeterministicRandom::new(5);
    for (password, cli) in [
        (&[][..], &b"valid"[..]),
        (&b"valid"[..], &[][..]),
        (&vec![b'x'; MAX_SECRET_BYTES + 1][..], &b"valid"[..]),
        (&b"valid"[..], &vec![b'x'; MAX_SECRET_BYTES + 1][..]),
    ] {
        assert!(
            AuthConfig::provision_with_random(
                &path,
                password,
                cli,
                CookieTransport::LoopbackHttp,
                default_origin(CookieTransport::LoopbackHttp),
                MIN_PBKDF2_ITERATIONS,
                MIN_SESSION_LIFETIME_SECS,
                &rng,
            )
            .is_err()
        );
        assert!(!path.exists());
    }
}

#[test]
fn debug_and_errors_do_not_expose_secret_material() {
    let config = provisioned(CookieTransport::Https);
    let debug = format!("{config:?}");
    assert!(!debug.contains("synthetic password"));
    assert!(!debug.contains("synthetic cli token"));
    assert!(!debug.contains(config.canonical_origin()));
    assert!(debug.contains("REDACTED"));

    let error = config.verify_password(b"error-secret-marker").unwrap_err();
    let rendered = format!("{error:?} {error}");
    assert!(!rendered.contains("error-secret-marker"));
}

#[test]
fn provisioning_rejects_existing_destination_without_changing_it() {
    let path = test_path("existing-destination");
    fs::write(&path, b"existing-marker").unwrap();
    assert!(
        AuthConfig::provision_with_random(
            &path,
            b"synthetic password",
            b"synthetic cli token",
            CookieTransport::LoopbackHttp,
            default_origin(CookieTransport::LoopbackHttp),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(60),
        )
        .is_err()
    );
    assert_eq!(fs::read(&path).unwrap(), b"existing-marker");
    fs::remove_file(path).unwrap();
}

#[test]
fn change_password_updates_salt_and_verifier_preserves_other_fields_and_0600_mode() {
    let path = test_path("change-password-ok");
    let rng = SystemRandom::new();
    AuthConfig::provision(
        &path,
        DEFAULT_PASSWORD.as_bytes(),
        b"synthetic cli token",
        CookieTransport::Https,
        default_origin(CookieTransport::Https),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &rng,
    )
    .unwrap();

    let before = AuthConfig::load(&path).unwrap();
    let issued_session = before.session_codec().issue(1_700_000_000).unwrap();
    let issued_refresh = before
        .refresh_codec()
        .issue_new_family(1_700_000_000)
        .unwrap();

    let updated = AuthConfig::change_password(&path, b"brand-new-secret-1", &rng).unwrap();
    assert!(
        updated
            .verify_password(DEFAULT_PASSWORD.as_bytes())
            .is_err()
    );
    assert!(updated.verify_password(b"brand-new-secret-1").is_ok());

    let reloaded = AuthConfig::load(&path).unwrap();
    assert!(
        reloaded
            .verify_password(DEFAULT_PASSWORD.as_bytes())
            .is_err()
    );
    assert!(reloaded.verify_password(b"brand-new-secret-1").is_ok());
    assert!(reloaded.verify_cli_token(b"synthetic cli token").is_ok());
    assert_eq!(reloaded.cookie_transport(), before.cookie_transport());
    assert_eq!(
        reloaded.session_lifetime_secs(),
        before.session_lifetime_secs()
    );
    assert_eq!(reloaded.canonical_origin(), before.canonical_origin());
    assert_eq!(reloaded.iterations, before.iterations);
    assert_eq!(reloaded.cli_salt, before.cli_salt);
    assert_eq!(reloaded.cli_verifier, before.cli_verifier);
    assert_eq!(reloaded.session_key, before.session_key);
    assert!(reloaded.password != before.password);
    assert!(
        reloaded
            .session_codec()
            .verify(&issued_session, 1_700_000_010)
            .is_ok()
    );
    assert!(
        reloaded
            .refresh_codec()
            .verify(&issued_refresh, 1_700_000_010)
            .is_ok()
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let raw = fs::read(&path).unwrap();
    assert!(
        !raw.windows(b"brand-new-secret-1".len())
            .any(|w| w == b"brand-new-secret-1")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn change_password_rejects_invalid_and_default_passwords_leaving_file_unchanged() {
    let path = test_path("change-password-invalid");
    let rng = SystemRandom::new();
    let current = b"initial-secret-123";
    AuthConfig::provision(
        &path,
        current,
        b"synthetic cli token",
        CookieTransport::LoopbackHttp,
        default_origin(CookieTransport::LoopbackHttp),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &rng,
    )
    .unwrap();
    let original_bytes = fs::read(&path).unwrap();

    let too_short = [b'a'; MIN_PASSWORD_BYTES - 1];
    let too_long = vec![b'b'; MAX_SECRET_BYTES + 1];
    for bad in [
        &[][..],
        &too_short[..],
        &too_long[..],
        &current[..],
        DEFAULT_PASSWORD.as_bytes(),
        LEGACY_DEV_PASSWORD.as_bytes(),
    ] {
        assert_eq!(
            AuthConfig::change_password(&path, bad, &rng).unwrap_err(),
            AuthError::InvalidSecret
        );
        assert_eq!(fs::read(&path).unwrap(), original_bytes);
    }

    let min_valid = [b'm'; MIN_PASSWORD_BYTES];
    let updated = AuthConfig::change_password(&path, &min_valid, &rng).unwrap();
    assert!(updated.verify_password(&min_valid).is_ok());

    let max_valid = vec![b'z'; MAX_SECRET_BYTES];
    let updated = AuthConfig::change_password(&path, &max_valid, &rng).unwrap();
    assert!(updated.verify_password(&max_valid).is_ok());

    fs::remove_file(path).unwrap();
}

#[test]
fn change_password_rejects_missing_corrupt_symlink_and_bad_mode_files() {
    let rng = SystemRandom::new();
    let missing = test_path("change-password-missing");
    assert!(AuthConfig::change_password(&missing, b"valid-new-password", &rng).is_err());
    assert!(!missing.exists());

    let corrupt = test_path("change-password-corrupt");
    fs::write(&corrupt, b"not-an-auth-config").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&corrupt, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(AuthConfig::change_password(&corrupt, b"valid-new-password", &rng).is_err());
    assert_eq!(fs::read(&corrupt).unwrap(), b"not-an-auth-config");
    fs::remove_file(corrupt).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let real = test_path("change-password-real");
        AuthConfig::provision(
            &real,
            b"initial-secret-123",
            b"synthetic cli token",
            CookieTransport::LoopbackHttp,
            default_origin(CookieTransport::LoopbackHttp),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &rng,
        )
        .unwrap();
        let original_bytes = fs::read(&real).unwrap();

        let link = test_path("change-password-link");
        symlink(&real, &link).unwrap();
        assert!(AuthConfig::change_password(&link, b"valid-new-password", &rng).is_err());
        assert_eq!(fs::read(&real).unwrap(), original_bytes);
        fs::remove_file(link).unwrap();

        fs::set_permissions(&real, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(AuthConfig::change_password(&real, b"valid-new-password", &rng).is_err());
        assert_eq!(fs::read(&real).unwrap(), original_bytes);

        fs::set_permissions(&real, fs::Permissions::from_mode(0o000)).unwrap();
        assert!(AuthConfig::change_password(&real, b"valid-new-password", &rng).is_err());
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(fs::read(&real).unwrap(), original_bytes);
        fs::remove_file(real).unwrap();
    }
}

#[test]
fn reset_password_sets_default_and_same_password_enforces_length_and_preserves_fields() {
    let path = test_path("reset-password");
    let rng = SystemRandom::new();
    AuthConfig::provision(
        &path,
        b"initial-secret-123",
        b"synthetic cli token",
        CookieTransport::Https,
        default_origin(CookieTransport::Https),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &rng,
    )
    .unwrap();
    let before = AuthConfig::load(&path).unwrap();

    let reset = AuthConfig::reset_password(&path, DEFAULT_PASSWORD.as_bytes(), &rng).unwrap();
    assert!(reset.verify_password(b"initial-secret-123").is_err());
    assert!(reset.verify_password(DEFAULT_PASSWORD.as_bytes()).is_ok());

    let reloaded = AuthConfig::load(&path).unwrap();
    assert!(
        reloaded
            .verify_password(DEFAULT_PASSWORD.as_bytes())
            .is_ok()
    );
    assert!(reloaded.verify_cli_token(b"synthetic cli token").is_ok());
    assert_eq!(reloaded.cookie_transport(), before.cookie_transport());
    assert_eq!(reloaded.iterations, before.iterations);
    assert_eq!(reloaded.cli_salt, before.cli_salt);
    assert_eq!(reloaded.cli_verifier, before.cli_verifier);
    assert_eq!(reloaded.session_key, before.session_key);
    assert_eq!(reloaded.canonical_origin(), before.canonical_origin());
    assert_eq!(
        reloaded.session_lifetime_secs(),
        before.session_lifetime_secs()
    );
    assert!(reloaded.password != before.password);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // Resetting again to the same default password succeeds.
    let reset_again = AuthConfig::reset_password(&path, DEFAULT_PASSWORD.as_bytes(), &rng).unwrap();
    assert!(
        reset_again
            .verify_password(DEFAULT_PASSWORD.as_bytes())
            .is_ok()
    );

    // Length bounds still enforced; file unchanged on failure.
    let before_invalid = fs::read(&path).unwrap();
    let too_short = [b'a'; MIN_PASSWORD_BYTES - 1];
    let too_long = vec![b'b'; MAX_SECRET_BYTES + 1];
    for bad in [&[][..], &too_short[..], &too_long[..]] {
        assert_eq!(
            AuthConfig::reset_password(&path, bad, &rng).unwrap_err(),
            AuthError::InvalidSecret
        );
        assert_eq!(fs::read(&path).unwrap(), before_invalid);
    }

    fs::remove_file(path).unwrap();

    let missing = test_path("reset-password-missing");
    assert!(AuthConfig::reset_password(&missing, DEFAULT_PASSWORD.as_bytes(), &rng).is_err());
    assert!(!missing.exists());
}

struct FailingRandom;

impl RandomSource for FailingRandom {
    fn fill_bytes(&self, _destination: &mut [u8]) -> Result<(), AuthError> {
        Err(AuthError::RandomGenerationFailed)
    }
}

#[test]
fn change_password_leaves_file_unchanged_if_random_fails() {
    let path = test_path("change-password-rng-fail");
    let rng = SystemRandom::new();
    AuthConfig::provision(
        &path,
        b"initial-secret-123",
        b"synthetic cli token",
        CookieTransport::LoopbackHttp,
        default_origin(CookieTransport::LoopbackHttp),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &rng,
    )
    .unwrap();
    let original_bytes = fs::read(&path).unwrap();

    assert_eq!(
        AuthConfig::rewrite_password_with_random(
            &path,
            b"valid-new-password",
            true,
            false,
            &FailingRandom
        )
        .unwrap_err(),
        AuthError::RandomGenerationFailed
    );
    assert_eq!(fs::read(&path).unwrap(), original_bytes);
    fs::remove_file(path).unwrap();
}

#[test]
fn legacy_v1_pbkdf2_config_loads_verifies_and_upgrades_to_argon2_v2() {
    let path = test_path("legacy-v1-upgrade");
    let rng = SystemRandom::new();
    AuthConfig::provision_legacy_pbkdf2_for_test(
        &path,
        b"legacy password",
        b"synthetic cli token",
        CookieTransport::Https,
        default_origin(CookieTransport::Https),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &rng,
    )
    .unwrap();
    assert_eq!(fs::read(&path).unwrap()[8], 1);

    let legacy = AuthConfig::load(&path).unwrap();
    assert!(legacy.password_needs_upgrade());
    assert!(legacy.verify_password(b"legacy password").is_ok());
    assert!(legacy.verify_password(b"wrong password").is_err());

    assert!(AuthConfig::upgrade_password_hash(&path, b"wrong password", &rng).is_err());
    assert_eq!(fs::read(&path).unwrap()[8], 1);

    let upgraded = AuthConfig::upgrade_password_hash(&path, b"legacy password", &rng).unwrap();
    assert!(!upgraded.password_needs_upgrade());
    assert_eq!(fs::read(&path).unwrap()[8], 2);
    let reloaded = AuthConfig::load(&path).unwrap();
    assert!(reloaded.verify_password(b"legacy password").is_ok());
    assert!(reloaded.verify_password(b"wrong password").is_err());
    assert!(reloaded.verify_cli_token(b"synthetic cli token").is_ok());
    assert_eq!(reloaded.session_key, legacy.session_key);
    assert_eq!(reloaded.canonical_origin(), legacy.canonical_origin());
    let on_disk = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
    assert!(on_disk.contains("$argon2id$v=19$m=19456,t=2,p=1$"));
    fs::remove_file(path).unwrap();
}

#[test]
fn argon2_config_rejects_malformed_or_out_of_bounds_hashes() {
    let config = provisioned(CookieTransport::Https);
    let valid = config.encode_for_test();
    assert_eq!(valid[8], 2);
    assert!(AuthConfig::parse(&valid).is_ok());
    let phc = match &config.password {
        super::super::PasswordCredential::Argon2id(phc) => phc.clone(),
        _ => panic!("expected argon2id"),
    };
    for replacement in [
        phc.replace("m=19456", "m=999999999"),
        phc.replace("t=2", "t=99"),
        phc.replace("p=1", "p=64"),
        phc.replace("argon2id", "argon2i"),
        phc.replace("v=19", "v=16"),
    ] {
        let mut bytes = valid.clone();
        let start = bytes
            .windows(phc.len())
            .position(|window| window == phc.as_bytes())
            .unwrap();
        bytes.splice(start - 2..start + phc.len(), {
            let mut field = (replacement.len() as u16).to_be_bytes().to_vec();
            field.extend_from_slice(replacement.as_bytes());
            field
        });
        assert!(AuthConfig::parse(&bytes).is_err(), "accepted {replacement}");
    }
}

fn sealed_fixture(
    name: &str,
) -> (
    std::path::PathBuf,
    AuthConfig,
    crate::shared::keys::InMemoryKeyProvider,
) {
    use crate::shared::keys::InMemoryKeyProvider;
    let path = test_path(name);
    let rng = SystemRandom::new();
    AuthConfig::provision(
        &path,
        b"initial-secret-123",
        b"synthetic cli token",
        CookieTransport::Https,
        default_origin(CookieTransport::Https),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &rng,
    )
    .unwrap();
    let raw = AuthConfig::load(&path).unwrap();
    let keys = InMemoryKeyProvider::single(1, [5u8; 32]).unwrap();
    (path, raw, keys)
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn load_with_keys_seals_a_raw_session_key_and_keeps_it_stable() {
    let (path, raw, keys) = sealed_fixture("seal-raw-session-key");
    assert!(contains_subslice(
        &fs::read(&path).unwrap(),
        &raw.session_key
    ));

    let sealed = AuthConfig::load_with_keys(&path, &keys).unwrap();
    assert_eq!(sealed.session_key, raw.session_key);
    assert!(sealed.verify_password(b"initial-secret-123").is_ok());
    let bytes = fs::read(&path).unwrap();
    assert!(!contains_subslice(&bytes, &raw.session_key));
    assert!(contains_subslice(&bytes, b"rtxe:v1:00000001:"));

    // Plain load refuses a sealed file; load_with_keys opens it again unchanged.
    assert!(AuthConfig::load(&path).is_err());
    let again = AuthConfig::load_with_keys(&path, &keys).unwrap();
    assert_eq!(again.session_key, raw.session_key);
    assert_eq!(fs::read(&path).unwrap(), bytes);

    // A different master key cannot open it.
    let wrong = crate::shared::keys::InMemoryKeyProvider::single(1, [6u8; 32]).unwrap();
    assert!(AuthConfig::load_with_keys(&path, &wrong).is_err());
}

#[test]
fn sealed_session_key_survives_password_rewrite_as_an_opaque_blob() {
    let (path, raw, keys) = sealed_fixture("seal-opaque-rewrite");
    AuthConfig::load_with_keys(&path, &keys).unwrap();
    let before = fs::read(&path).unwrap();
    let rng = SystemRandom::new();

    AuthConfig::reset_password(&path, DEFAULT_PASSWORD.as_bytes(), &rng).unwrap();
    AuthConfig::change_password(&path, b"another-new-secret-1", &rng).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_ne!(bytes, before);
    assert!(!contains_subslice(&bytes, &raw.session_key));
    let reloaded = AuthConfig::load_with_keys(&path, &keys).unwrap();
    assert_eq!(reloaded.session_key, raw.session_key);
    assert!(reloaded.verify_password(b"another-new-secret-1").is_ok());
    assert!(reloaded.verify_cli_token(b"synthetic cli token").is_ok());
}

#[test]
fn load_with_keys_reseals_after_master_key_rotation() {
    let (path, raw, mut keys) = sealed_fixture("seal-rotation");
    AuthConfig::load_with_keys(&path, &keys).unwrap();
    keys.add_version(2, [8u8; 32], true).unwrap();

    let rotated = AuthConfig::load_with_keys(&path, &keys).unwrap();
    assert_eq!(rotated.session_key, raw.session_key);
    assert!(contains_subslice(
        &fs::read(&path).unwrap(),
        b"rtxe:v1:00000002:"
    ));
    // Only the new key is needed afterwards.
    let only_new = crate::shared::keys::InMemoryKeyProvider::single(2, [8u8; 32]).unwrap();
    assert_eq!(
        AuthConfig::load_with_keys(&path, &only_new)
            .unwrap()
            .session_key,
        raw.session_key
    );
}

#[test]
fn sealed_legacy_pbkdf2_password_file_roundtrips() {
    use crate::shared::keys::InMemoryKeyProvider;
    let path = test_path("seal-legacy-pbkdf2");
    AuthConfig::provision_legacy_pbkdf2_for_test(
        &path,
        b"legacy password",
        b"synthetic cli token",
        CookieTransport::Https,
        default_origin(CookieTransport::Https),
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    let keys = InMemoryKeyProvider::single(1, [5u8; 32]).unwrap();
    let sealed = AuthConfig::load_with_keys(&path, &keys).unwrap();
    assert!(sealed.password_needs_upgrade());
    let reloaded = AuthConfig::load_with_keys(&path, &keys).unwrap();
    assert!(reloaded.password_needs_upgrade());
    assert!(reloaded.verify_password(b"legacy password").is_ok());
    assert_eq!(reloaded.session_key, sealed.session_key);
}

#[test]
fn password_change_flag_round_trips_raw_and_sealed_and_clears_on_change() {
    let (path, raw, keys) = sealed_fixture("flag-roundtrip");
    let rng = SystemRandom::new();
    // Without the flag the file keeps its older layout (version 2 here).
    assert_eq!(fs::read(&path).unwrap()[8], 2);

    // Flag a raw-key file: version 4 with a raw key, still readable by load.
    let flagged = AuthConfig::require_password_change(&path).unwrap();
    assert!(flagged.password_change_required());
    assert_eq!(fs::read(&path).unwrap()[8], 4);
    let loaded = AuthConfig::load(&path).unwrap();
    assert!(loaded.password_change_required());
    assert_eq!(loaded.session_key, raw.session_key);
    assert!(loaded.verify_password(b"initial-secret-123").is_ok());

    // Sealing keeps the flag; the key is sealed inside version 4.
    let sealed = AuthConfig::load_with_keys(&path, &keys).unwrap();
    assert!(sealed.password_change_required());
    let bytes = fs::read(&path).unwrap();
    assert_eq!(bytes[8], 4);
    assert!(!contains_subslice(&bytes, &raw.session_key));
    assert!(AuthConfig::load(&path).is_err());
    let reopened = AuthConfig::load_with_keys(&path, &keys).unwrap();
    assert!(reopened.password_change_required());
    assert_eq!(reopened.session_key, raw.session_key);

    // Flagging again changes nothing.
    let before = fs::read(&path).unwrap();
    AuthConfig::require_password_change(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);

    // A real change clears the flag and goes back to version 3 (sealed).
    let changed = AuthConfig::change_password(&path, b"a-brand-new-secret", &rng).unwrap();
    assert!(!changed.password_change_required());
    assert_eq!(fs::read(&path).unwrap()[8], 3);
    let after = AuthConfig::load_with_keys(&path, &keys).unwrap();
    assert!(!after.password_change_required());
    assert_eq!(after.session_key, raw.session_key);

    // A generated reset sets it again; a plain reset clears it.
    let reset =
        AuthConfig::reset_password_requiring_change(&path, b"generated-secret-1", &rng).unwrap();
    assert!(reset.password_change_required());
    assert!(
        AuthConfig::load_with_keys(&path, &keys)
            .unwrap()
            .password_change_required()
    );
    AuthConfig::reset_password(&path, DEFAULT_PASSWORD.as_bytes(), &rng).unwrap();
    assert!(
        !AuthConfig::load_with_keys(&path, &keys)
            .unwrap()
            .password_change_required()
    );
}

#[test]
fn flagged_config_rejects_unknown_flags_key_forms_and_truncation() {
    let (path, _, _) = sealed_fixture("flag-malformed");
    AuthConfig::require_password_change(&path).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(AuthConfig::parse(&bytes).is_ok());
    let origin_len = u16::from_be_bytes([bytes[22], bytes[23]]) as usize;
    let flags_at = 24 + origin_len;
    assert_eq!(bytes[flags_at], 1);

    let mut unknown_flag = bytes.clone();
    unknown_flag[flags_at] = 0b0000_0011;
    assert!(AuthConfig::parse(&unknown_flag).is_err());

    // The key-form byte sits right before the 32-byte raw session key.
    let key_form_at = bytes.len() - 33;
    assert_eq!(bytes[key_form_at], 1);
    let mut bad_form = bytes.clone();
    bad_form[key_form_at] = 9;
    assert!(AuthConfig::parse(&bad_form).is_err());

    assert!(AuthConfig::parse(&bytes[..bytes.len() - 1]).is_err());
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(AuthConfig::parse(&trailing).is_err());
}
