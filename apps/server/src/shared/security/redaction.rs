use ring::{aead, rand::SecureRandom};

use super::{REDACTED, SecurityError};

pub(super) const ENVELOPE_VERSION: u8 = 1;

#[derive(Clone)]
pub struct CliTokenVerifier {
    configured: String,
}

impl CliTokenVerifier {
    pub fn new(configured: &str) -> Result<Self, SecurityError> {
        if configured.is_empty() {
            return Err(SecurityError::InvalidInput);
        }
        Ok(Self {
            configured: configured.to_owned(),
        })
    }

    /// `values` represents all values received for the authentication header.
    /// More than one value is rejected, including duplicate values.
    pub fn verify(&self, values: &[&str]) -> Result<(), SecurityError> {
        if values.len() != 1 || values[0].is_empty() || values[0] != self.configured {
            return Err(SecurityError::InvalidToken);
        }
        Ok(())
    }
}

pub struct Redactor {
    secrets: Vec<String>,
}

impl<const N: usize> From<[&str; N]> for Redactor {
    fn from(secrets: [&str; N]) -> Self {
        Self::new(secrets)
    }
}

impl Redactor {
    pub fn new<const N: usize>(secrets: [&str; N]) -> Self {
        Self {
            secrets: secrets
                .into_iter()
                .filter(|secret| !secret.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }

    pub fn redact(&self, value: &str) -> String {
        self.secrets
            .iter()
            .fold(value.to_owned(), |redacted, secret| {
                redacted.replace(secret, REDACTED)
            })
    }
}

/// Versioned AES-256-GCM envelope (`ring::aead`, vetted AEAD). Layout:
/// version byte `1`, 12-byte random nonce, ciphertext, 16-byte tag.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretEnvelope {
    pub(super) bytes: Vec<u8>,
}

impl SecretEnvelope {
    const NONCE_LEN: usize = aead::NONCE_LEN;

    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn seal(plaintext: &str, key: &[u8]) -> Result<Self, SecurityError> {
        if plaintext.is_empty() || key.len() != aead::AES_256_GCM.key_len() {
            return Err(SecurityError::InvalidKey);
        }
        let mut nonce = [0u8; Self::NONCE_LEN];
        ring::rand::SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| SecurityError::InvalidKey)?;
        Self::seal_with_nonce(plaintext, key, &nonce)
    }

    pub(super) fn seal_with_nonce(
        plaintext: &str,
        key: &[u8],
        nonce_bytes: &[u8; Self::NONCE_LEN],
    ) -> Result<Self, SecurityError> {
        let sealing_key = make_less_safe_key(key)?;
        let mut in_out = plaintext.as_bytes().to_vec();
        let tag = sealing_key
            .seal_in_place_separate_tag(
                aead::Nonce::assume_unique_for_key(*nonce_bytes),
                aead::Aad::from([ENVELOPE_VERSION]),
                &mut in_out,
            )
            .map_err(|_| SecurityError::InvalidKey)?;
        let mut bytes =
            Vec::with_capacity(1 + Self::NONCE_LEN + in_out.len() + aead::AES_256_GCM.tag_len());
        bytes.push(ENVELOPE_VERSION);
        bytes.extend_from_slice(nonce_bytes);
        bytes.extend_from_slice(&in_out);
        bytes.extend_from_slice(tag.as_ref());
        Ok(Self { bytes })
    }

    pub fn open(&self, key: &[u8]) -> Result<String, SecurityError> {
        if key.len() != aead::AES_256_GCM.key_len() {
            return Err(SecurityError::InvalidKey);
        }
        let (version, nonce_bytes, ciphertext_and_tag) = self.split_parts()?;
        if version != ENVELOPE_VERSION {
            return Err(SecurityError::AuthenticationFailed);
        }
        let opening_key = make_less_safe_key(key)?;
        let mut buffer = ciphertext_and_tag.to_vec();
        let plaintext = opening_key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(*nonce_bytes),
                aead::Aad::from([version]),
                &mut buffer,
            )
            .map_err(|_| SecurityError::AuthenticationFailed)?;
        String::from_utf8(plaintext.to_vec()).map_err(|_| SecurityError::AuthenticationFailed)
    }

    fn split_parts(&self) -> Result<(u8, &[u8; Self::NONCE_LEN], &[u8]), SecurityError> {
        let bytes = self.bytes.as_slice();
        let version = *bytes.first().ok_or(SecurityError::AuthenticationFailed)?;
        if bytes.len() < 1 + Self::NONCE_LEN + aead::AES_256_GCM.tag_len() {
            return Err(SecurityError::AuthenticationFailed);
        }
        let nonce_bytes: &[u8; Self::NONCE_LEN] = bytes[1..1 + Self::NONCE_LEN]
            .try_into()
            .map_err(|_| SecurityError::AuthenticationFailed)?;
        Ok((version, nonce_bytes, &bytes[1 + Self::NONCE_LEN..]))
    }
}

fn make_less_safe_key(key: &[u8]) -> Result<aead::LessSafeKey, SecurityError> {
    let unbound =
        aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| SecurityError::InvalidKey)?;
    Ok(aead::LessSafeKey::new(unbound))
}

pub fn zeroize_bytes(bytes: &mut [u8]) {
    let ptr = bytes.as_mut_ptr();
    for offset in 0..bytes.len() {
        // Volatile write prevents the compiler from eliding secret zeroization.
        unsafe {
            ptr.add(offset).write_volatile(0);
        }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}
