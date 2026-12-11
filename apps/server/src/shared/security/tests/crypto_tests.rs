use ring::aead;

use super::super::{
    CliTokenVerifier, REDACTED, Redactor, SecretEnvelope, redaction::ENVELOPE_VERSION,
};

#[test]
fn cli_token_rejects_missing_empty_forged_and_duplicate_values() {
    let verifier = CliTokenVerifier::new("configured-token").unwrap();
    assert!(verifier.verify(&[]).is_err());
    assert!(verifier.verify(&[""]).is_err());
    assert!(verifier.verify(&["forged-token"]).is_err());
    assert!(
        verifier
            .verify(&["configured-token", "configured-token"])
            .is_err()
    );
}

#[test]
fn cli_token_accepts_only_the_opaque_configured_value() {
    let verifier = CliTokenVerifier::new("configured-token").unwrap();
    assert!(verifier.verify(&["configured-token"]).is_ok());
}

#[test]
fn redaction_does_not_emit_secret() {
    let secret = "synthetic-secret-value";
    let redactor = Redactor::new([secret]);
    let output = redactor.redact(&format!("credential={secret}"));
    assert!(!output.contains(secret));
    assert!(output.contains(REDACTED));
}

#[test]
fn aead_envelope_round_trips_with_nonce_and_version() {
    let nonce = [9u8; aead::NONCE_LEN];
    let envelope = SecretEnvelope::seal_with_nonce("synthetic-secret", &[7u8; 32], &nonce).unwrap();
    assert_eq!(envelope.bytes[0], ENVELOPE_VERSION);
    assert_eq!(&envelope.bytes[1..1 + aead::NONCE_LEN], &nonce);
    assert_eq!(envelope.open(&[7u8; 32]).unwrap(), "synthetic-secret");
}

#[test]
fn aead_envelope_rejects_tampering_forgery_and_missing_key() {
    let envelope =
        SecretEnvelope::seal_with_nonce("synthetic-secret", &[7u8; 32], &[9u8; aead::NONCE_LEN])
            .unwrap();
    let mut tampered = envelope.clone();
    let last = tampered.bytes.len() - 1;
    tampered.bytes[last] ^= 0x01;
    assert!(tampered.open(&[7u8; 32]).is_err());
    assert!(envelope.open(&[8u8; 32]).is_err());
    assert!(envelope.open(&[]).is_err());
}

#[test]
fn aead_envelope_public_seal_uses_distinct_nonces() {
    let first = SecretEnvelope::seal("synthetic-secret", &[7u8; 32]).unwrap();
    let second = SecretEnvelope::seal("synthetic-secret", &[7u8; 32]).unwrap();
    assert_ne!(
        &first.bytes[1..1 + aead::NONCE_LEN],
        &second.bytes[1..1 + aead::NONCE_LEN]
    );
}

#[test]
fn aead_envelope_rejects_reversioned_bytes() {
    let envelope =
        SecretEnvelope::seal_with_nonce("synthetic-secret", &[7u8; 32], &[9u8; aead::NONCE_LEN])
            .unwrap();
    let mut reversioned = envelope.clone();
    reversioned.bytes[0] = 2;
    assert!(reversioned.open(&[7u8; 32]).is_err());
}
