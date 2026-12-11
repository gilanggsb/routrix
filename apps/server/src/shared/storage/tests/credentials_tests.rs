use crate::shared::security::SecretEnvelope;

use super::super::{
    ExportedCredentials, StorageProjection, StorageState, StoredCredentials, SyntheticExternalKey,
};

const KEY: [u8; 32] = [7; 32];
const WRONG_KEY: [u8; 32] = [8; 32];
const ACCOUNT: &str = "synthetic-account-secret";
const CREDENTIAL: &str = "synthetic-credential-value";

fn fixture(configured: bool) -> StorageState {
    StorageState::new(ACCOUNT, CREDENTIAL, configured)
}

fn assert_unchanged_on_failure(
    original: &StorageState,
    bytes: &[u8],
    key: Option<&SyntheticExternalKey>,
) {
    let mut state = original.clone();
    assert!(state.import_bytes(bytes, key).is_err());
    assert_eq!(state, *original);
}

fn authenticated(payload: &str) -> Vec<u8> {
    SecretEnvelope::seal(payload, &KEY)
        .unwrap()
        .as_bytes()
        .to_vec()
}

#[test]
fn debug_output_redacts_state_credentials_keys_and_exports() {
    let state = fixture(true);
    let key = SyntheticExternalKey::new(KEY);
    let export = state.export(&key).unwrap();
    let stored = StoredCredentials {
        account: ACCOUNT.to_owned(),
        credential: CREDENTIAL.to_owned(),
    };
    for output in [
        format!("{state:?}"),
        format!("{stored:?}"),
        format!("{key:?}"),
        format!("{export:?}"),
    ] {
        assert!(!output.contains(ACCOUNT));
        assert!(!output.contains(CREDENTIAL));
        assert!(output.contains("REDACTED"));
    }
}

#[test]
fn encrypted_export_import_roundtrips_delimiter_like_input() {
    let source = StorageState::new("account\u{1}name", "credential\u{1}value", true);
    let exported = source.export(&SyntheticExternalKey::new(KEY)).unwrap();
    let mut target = StorageState::fresh();
    target
        .import_bytes(exported.as_bytes(), Some(&SyntheticExternalKey::new(KEY)))
        .unwrap();
    assert_eq!(target.account(), "account\u{1}name");
    assert_eq!(target.credential(), "credential\u{1}value");
    assert!(!target.project().mitm_sudo_configured);
}

#[test]
fn export_rejects_empty_account_or_credential() {
    assert!(
        StorageState::new("", "credential", false)
            .export(&SyntheticExternalKey::new(KEY))
            .is_err()
    );
    assert!(
        StorageState::new("account", "", false)
            .export(&SyntheticExternalKey::new(KEY))
            .is_err()
    );
}

#[test]
fn export_omits_plaintext_secret_and_mitm_field() {
    let exported = fixture(true)
        .export(&SyntheticExternalKey::new(KEY))
        .unwrap();
    assert!(
        !exported
            .as_bytes()
            .windows(CREDENTIAL.len())
            .any(|window| window == CREDENTIAL.as_bytes())
    );
    let plaintext = exported.envelope.open(&KEY).unwrap();
    assert!(!plaintext.contains("mitm"));
    assert_eq!(
        StoredCredentials::parse(&plaintext).unwrap().credential,
        CREDENTIAL
    );
}

#[test]
fn normal_public_import_always_preserves_target_mitm_state() {
    let configured_source = fixture(true)
        .export(&SyntheticExternalKey::new(KEY))
        .unwrap();
    let mut fresh = StorageState::fresh();
    fresh
        .import(
            &ExportedCredentials::from_bytes(configured_source.as_bytes()),
            &SyntheticExternalKey::new(KEY),
        )
        .unwrap();
    assert!(!fresh.project().mitm_sudo_configured);

    let unconfigured_source = fixture(false)
        .export(&SyntheticExternalKey::new(KEY))
        .unwrap();
    let mut configured = StorageState::new("old", "old-credential", true);
    configured
        .import_bytes(
            unconfigured_source.as_bytes(),
            Some(&SyntheticExternalKey::new(KEY)),
        )
        .unwrap();
    assert!(configured.project().mitm_sudo_configured);
}

#[test]
fn byte_import_failures_are_atomic_for_envelope_and_key_errors() {
    let original = StorageState::new("original", "original-credential", true);
    let exported = fixture(false)
        .export(&SyntheticExternalKey::new(KEY))
        .unwrap();
    assert_unchanged_on_failure(&original, exported.as_bytes(), None);
    assert_unchanged_on_failure(
        &original,
        exported.as_bytes(),
        Some(&SyntheticExternalKey::new(WRONG_KEY)),
    );
    assert_unchanged_on_failure(&original, &[], Some(&SyntheticExternalKey::new(KEY)));
    assert_unchanged_on_failure(
        &original,
        &exported.as_bytes()[..8],
        Some(&SyntheticExternalKey::new(KEY)),
    );
    let mut corrupt = exported.as_bytes().to_vec();
    *corrupt.last_mut().unwrap() ^= 1;
    assert_unchanged_on_failure(&original, &corrupt, Some(&SyntheticExternalKey::new(KEY)));
    let mut unsupported = exported.as_bytes().to_vec();
    unsupported[0] = 9;
    assert_unchanged_on_failure(
        &original,
        &unsupported,
        Some(&SyntheticExternalKey::new(KEY)),
    );
}

#[test]
fn authenticated_malformed_payloads_fail_atomically() {
    let original = StorageState::new("original", "original-credential", true);
    for payload in [
        "BAD!010000000100000001ab",
        "RTXC020000000100000001ab",
        "RTXC010000000100000001a",
        "RTXC010000000100000001abc",
        "RTXC01zzzzzzzz00000001ab",
    ] {
        assert_unchanged_on_failure(
            &original,
            &authenticated(payload),
            Some(&SyntheticExternalKey::new(KEY)),
        );
    }
}

#[test]
fn response_projection_is_boolean_only() {
    assert_eq!(
        fixture(true).project(),
        StorageProjection {
            mitm_sudo_configured: true
        }
    );
}
