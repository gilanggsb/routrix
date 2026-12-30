//! Passphrase-protected backup envelope (export format v2).
//!
//! The whole bundle is encrypted with AES-256-GCM (`ring::aead`). The key comes
//! from the passphrase through Argon2id. The header (format, schema version,
//! KDF parameters, salt, nonce) is authenticated as AAD, so changing any header
//! field makes opening fail.

use std::io::{Read, Write};

use argon2::{Algorithm, Argon2, Params, Version};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use ring::{aead, rand::SecureRandom};
use serde_json::{Map, Value, json};

use super::SecurityError;

pub const BUNDLE_FORMAT_V2: &str = "routrix-encrypted-export-v2";
pub const MIN_PASSPHRASE_CHARS: usize = 12;
pub const MAX_PASSPHRASE_BYTES: usize = 1024;

/// Argon2id cost used when exporting: 64 MiB, 3 passes, 1 lane.
pub const BUNDLE_M_COST_KIB: u32 = 64 * 1024;
pub const BUNDLE_T_COST: u32 = 3;
pub const BUNDLE_P_COST: u32 = 1;
/// Upper bounds accepted on import, so a tampered header cannot allocate unbounded memory.
const MAX_M_COST_KIB: u32 = 256 * 1024;
const MAX_T_COST: u32 = 10;
const MAX_P_COST: u32 = 4;

const SALT_LEN: usize = 16;
const KDF_ALG: &str = "argon2id";
const CIPHER: &str = "aes-256-gcm";
const COMPRESSION_GZIP: &str = "gzip";
/// Cap decompressed v2 backup size to guard against gzip bombs on import.
const MAX_DECOMPRESSED_BUNDLE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BundleCompression {
    None,
    Gzip,
}

/// True when the payload names the v2 envelope format.
pub fn is_bundle_v2(payload: &Value) -> bool {
    payload
        .as_object()
        .and_then(|object| object.get("format"))
        .and_then(Value::as_str)
        == Some(BUNDLE_FORMAT_V2)
}

pub fn passphrase_is_acceptable(passphrase: &str) -> bool {
    passphrase.chars().count() >= MIN_PASSPHRASE_CHARS && passphrase.len() <= MAX_PASSPHRASE_BYTES
}

/// Encrypts `plaintext` and returns the v2 envelope as JSON. `summary` is
/// optional clear-text metadata (item counts) that is not secret.
pub fn wrap_bundle(
    passphrase: &str,
    plaintext: &[u8],
    schema_version: i64,
    summary: Value,
) -> Result<Value, SecurityError> {
    if !passphrase_is_acceptable(passphrase) {
        return Err(SecurityError::InvalidInput);
    }
    let rng = ring::rand::SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; aead::NONCE_LEN];
    rng.fill(&mut salt).map_err(|_| SecurityError::InvalidKey)?;
    rng.fill(&mut nonce)
        .map_err(|_| SecurityError::InvalidKey)?;

    let kdf = Kdf {
        m: BUNDLE_M_COST_KIB,
        t: BUNDLE_T_COST,
        p: BUNDLE_P_COST,
        salt: salt.to_vec(),
    };
    let compressed = gzip_compress(plaintext)?;
    let mut key = derive_key(passphrase, &kdf)?;
    let aad = build_aad(schema_version, &kdf, &nonce, BundleCompression::Gzip);
    let sealed = seal(&key, &nonce, &aad, &compressed);
    super::zeroize_bytes(&mut key);
    let ciphertext = sealed?;

    Ok(json!({
        "format": BUNDLE_FORMAT_V2,
        "schemaVersion": schema_version,
        "compression": COMPRESSION_GZIP,
        "kdf": {
            "alg": KDF_ALG,
            "version": 19,
            "m": kdf.m,
            "t": kdf.t,
            "p": kdf.p,
            "salt": b64_encode(&kdf.salt),
        },
        "cipher": CIPHER,
        "nonce": b64_encode(&nonce),
        "summary": summary,
        "ciphertext": b64_encode(&ciphertext),
    }))
}

/// Opens a v2 envelope. Returns `InvalidInput` for a malformed envelope and
/// `AuthenticationFailed` for a wrong passphrase or a tampered bundle.
pub fn unwrap_bundle(passphrase: &str, envelope: &Value) -> Result<Vec<u8>, SecurityError> {
    if !passphrase_is_acceptable(passphrase) {
        return Err(SecurityError::InvalidInput);
    }
    let object = envelope.as_object().ok_or(SecurityError::InvalidInput)?;
    if object.get("format").and_then(Value::as_str) != Some(BUNDLE_FORMAT_V2)
        || object.get("cipher").and_then(Value::as_str) != Some(CIPHER)
    {
        return Err(SecurityError::InvalidInput);
    }
    let schema_version = object
        .get("schemaVersion")
        .and_then(Value::as_i64)
        .ok_or(SecurityError::InvalidInput)?;
    let compression = parse_compression(object)?;
    let kdf = parse_kdf(object)?;
    let nonce: [u8; aead::NONCE_LEN] = b64_field(object, "nonce")?
        .try_into()
        .map_err(|_| SecurityError::InvalidInput)?;
    let ciphertext = b64_field(object, "ciphertext")?;
    if ciphertext.len() < aead::AES_256_GCM.tag_len() {
        return Err(SecurityError::InvalidInput);
    }

    let mut key = derive_key(passphrase, &kdf)?;
    let aad = build_aad(schema_version, &kdf, &nonce, compression);
    let opened = open(&key, &nonce, &aad, ciphertext);
    super::zeroize_bytes(&mut key);
    let payload = opened?;
    match compression {
        BundleCompression::None => Ok(payload),
        BundleCompression::Gzip => gzip_decompress(&payload, MAX_DECOMPRESSED_BUNDLE_BYTES),
    }
}

struct Kdf {
    m: u32,
    t: u32,
    p: u32,
    salt: Vec<u8>,
}

fn parse_kdf(object: &Map<String, Value>) -> Result<Kdf, SecurityError> {
    let kdf = object
        .get("kdf")
        .and_then(Value::as_object)
        .ok_or(SecurityError::InvalidInput)?;
    if kdf.get("alg").and_then(Value::as_str) != Some(KDF_ALG)
        || kdf.get("version").and_then(Value::as_u64) != Some(19)
    {
        return Err(SecurityError::InvalidInput);
    }
    let param = |name: &str, max: u32| -> Result<u32, SecurityError> {
        kdf.get(name)
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| (1..=max).contains(value))
            .ok_or(SecurityError::InvalidInput)
    };
    let salt = b64_field(kdf, "salt")?;
    if !(8..=64).contains(&salt.len()) {
        return Err(SecurityError::InvalidInput);
    }
    Ok(Kdf {
        m: param("m", MAX_M_COST_KIB)?,
        t: param("t", MAX_T_COST)?,
        p: param("p", MAX_P_COST)?,
        salt,
    })
}

fn derive_key(passphrase: &str, kdf: &Kdf) -> Result<[u8; 32], SecurityError> {
    let params =
        Params::new(kdf.m, kdf.t, kdf.p, Some(32)).map_err(|_| SecurityError::InvalidInput)?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), &kdf.salt, &mut key)
        .map_err(|_| SecurityError::InvalidKey)?;
    Ok(key)
}

fn parse_compression(object: &Map<String, Value>) -> Result<BundleCompression, SecurityError> {
    match object.get("compression") {
        None => Ok(BundleCompression::None),
        Some(value) if value.as_str() == Some(COMPRESSION_GZIP) => Ok(BundleCompression::Gzip),
        Some(_) => Err(SecurityError::InvalidInput),
    }
}

fn gzip_compress(plaintext: &[u8]) -> Result<Vec<u8>, SecurityError> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(plaintext)
        .map_err(|_| SecurityError::Io)?;
    encoder.finish().map_err(|_| SecurityError::Io)
}

fn gzip_decompress(compressed: &[u8], max_bytes: usize) -> Result<Vec<u8>, SecurityError> {
    let decoder = GzDecoder::new(compressed);
    let mut out = Vec::new();
    decoder
        .take(max_bytes as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| SecurityError::InvalidInput)?;
    if out.len() > max_bytes {
        return Err(SecurityError::InvalidInput);
    }
    Ok(out)
}

fn build_aad(
    schema_version: i64,
    kdf: &Kdf,
    nonce: &[u8],
    compression: BundleCompression,
) -> Vec<u8> {
    let mut aad = Vec::new();
    aad.extend_from_slice(BUNDLE_FORMAT_V2.as_bytes());
    aad.push(0);
    aad.extend_from_slice(CIPHER.as_bytes());
    aad.push(0);
    aad.extend_from_slice(&schema_version.to_be_bytes());
    aad.extend_from_slice(&kdf.m.to_be_bytes());
    aad.extend_from_slice(&kdf.t.to_be_bytes());
    aad.extend_from_slice(&kdf.p.to_be_bytes());
    aad.extend_from_slice(&kdf.salt);
    aad.extend_from_slice(nonce);
    // Keep uncompressed envelopes' AAD byte-identical for backward compatibility.
    if compression == BundleCompression::Gzip {
        aad.push(0);
        aad.extend_from_slice(COMPRESSION_GZIP.as_bytes());
    }
    aad
}

fn aead_key(key: &[u8; 32]) -> Result<aead::LessSafeKey, SecurityError> {
    let unbound =
        aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| SecurityError::InvalidKey)?;
    Ok(aead::LessSafeKey::new(unbound))
}

fn seal(
    key: &[u8; 32],
    nonce: &[u8; aead::NONCE_LEN],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, SecurityError> {
    let mut buffer = plaintext.to_vec();
    aead_key(key)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(*nonce),
            aead::Aad::from(aad),
            &mut buffer,
        )
        .map_err(|_| SecurityError::InvalidKey)?;
    Ok(buffer)
}

fn open(
    key: &[u8; 32],
    nonce: &[u8; aead::NONCE_LEN],
    aad: &[u8],
    mut ciphertext: Vec<u8>,
) -> Result<Vec<u8>, SecurityError> {
    let plaintext_len = aead_key(key)?
        .open_in_place(
            aead::Nonce::assume_unique_for_key(*nonce),
            aead::Aad::from(aad),
            &mut ciphertext,
        )
        .map_err(|_| SecurityError::AuthenticationFailed)?
        .len();
    ciphertext.truncate(plaintext_len);
    Ok(ciphertext)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_field(object: &Map<String, Value>, name: &str) -> Result<Vec<u8>, SecurityError> {
    let text = object
        .get(name)
        .and_then(Value::as_str)
        .ok_or(SecurityError::InvalidInput)?;
    b64_decode(text)
}

/// Standard base64 with `=` padding.
fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[(triple >> 18) as usize & 63] as char);
        out.push(B64[(triple >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(triple >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[triple as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn b64_decode(text: &str) -> Result<Vec<u8>, SecurityError> {
    let bytes = text.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return Err(SecurityError::InvalidInput);
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let last = bytes.len() / 4 - 1;
    for (index, quad) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let pad = quad.iter().rev().take_while(|byte| **byte == b'=').count();
        if pad > 2 || (pad > 0 && index != last) {
            return Err(SecurityError::InvalidInput);
        }
        let mut triple = 0u32;
        for (position, byte) in quad.iter().enumerate() {
            let value = if position >= 4 - pad {
                0
            } else {
                B64.iter()
                    .position(|candidate| candidate == byte)
                    .ok_or(SecurityError::InvalidInput)? as u32
            };
            triple = (triple << 6) | value;
        }
        out.push((triple >> 16) as u8);
        if pad < 2 {
            out.push((triple >> 8) as u8);
        }
        if pad < 1 {
            out.push(triple as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSPHRASE: &str = "correct horse battery";

    #[test]
    fn base64_round_trips_all_tail_lengths() {
        for len in 0..40usize {
            let data: Vec<u8> = (0..len).map(|i| (i * 7 + 3) as u8).collect();
            if data.is_empty() {
                continue;
            }
            assert_eq!(b64_decode(&b64_encode(&data)).unwrap(), data);
        }
        assert!(b64_decode("a").is_err());
        assert!(b64_decode("ab!d").is_err());
    }

    #[test]
    fn wrap_then_unwrap_round_trips() {
        let envelope = wrap_bundle(PASSPHRASE, b"{\"k\":\"secret-value\"}", 7, json!({})).unwrap();
        assert!(!envelope.to_string().contains("secret-value"));
        let opened = unwrap_bundle(PASSPHRASE, &envelope).unwrap();
        assert_eq!(opened, b"{\"k\":\"secret-value\"}");
    }

    #[test]
    fn wrong_passphrase_fails_authentication() {
        let envelope = wrap_bundle(PASSPHRASE, b"payload", 7, json!({})).unwrap();
        assert_eq!(
            unwrap_bundle("another passphrase!", &envelope),
            Err(SecurityError::AuthenticationFailed)
        );
    }

    #[test]
    fn header_tampering_is_rejected() {
        let mut envelope = wrap_bundle(PASSPHRASE, b"payload", 7, json!({})).unwrap();
        envelope["schemaVersion"] = json!(6);
        assert_eq!(
            unwrap_bundle(PASSPHRASE, &envelope),
            Err(SecurityError::AuthenticationFailed)
        );
    }

    #[test]
    fn short_passphrase_and_oversized_kdf_are_rejected() {
        assert!(wrap_bundle("short", b"x", 7, json!({})).is_err());
        let mut envelope = wrap_bundle(PASSPHRASE, b"payload", 7, json!({})).unwrap();
        envelope["kdf"]["m"] = json!(u32::MAX);
        assert_eq!(
            unwrap_bundle(PASSPHRASE, &envelope),
            Err(SecurityError::InvalidInput)
        );
    }

    #[test]
    fn gzip_compresses_large_repetitive_bundle_and_round_trips() {
        let mut payload = Vec::with_capacity(14 * 1024 * 1024);
        payload.extend_from_slice(b"[");
        let row = br#"{"provider":"openai","model":"gpt-4o","headers":{"content-type":"application/json"}},"#;
        while payload.len() < 14 * 1024 * 1024 {
            payload.extend_from_slice(row);
        }
        payload.extend_from_slice(b"{}]");

        let envelope = wrap_bundle(PASSPHRASE, &payload, 7, json!({})).unwrap();
        assert_eq!(envelope["compression"], COMPRESSION_GZIP);
        let serialized_len = serde_json::to_vec(&envelope).unwrap().len();
        assert!(
            serialized_len < 1024 * 1024,
            "expected compressed envelope < 1 MiB, got {serialized_len}"
        );
        let opened = unwrap_bundle(PASSPHRASE, &envelope).unwrap();
        assert_eq!(opened, payload);
    }

    #[test]
    fn legacy_uncompressed_v2_envelope_still_unwraps() {
        let kdf = Kdf {
            m: 1024,
            t: 1,
            p: 1,
            salt: vec![1u8; SALT_LEN],
        };
        let nonce = [2u8; aead::NONCE_LEN];
        let key = derive_key(PASSPHRASE, &kdf).unwrap();
        let aad = build_aad(7, &kdf, &nonce, BundleCompression::None);
        let plaintext = b"{\"legacy\":true}";
        let ciphertext = seal(&key, &nonce, &aad, plaintext).unwrap();
        let envelope = json!({
            "format": BUNDLE_FORMAT_V2,
            "schemaVersion": 7,
            "kdf": {
                "alg": KDF_ALG,
                "version": 19,
                "m": kdf.m,
                "t": kdf.t,
                "p": kdf.p,
                "salt": b64_encode(&kdf.salt),
            },
            "cipher": CIPHER,
            "nonce": b64_encode(&nonce),
            "summary": {},
            "ciphertext": b64_encode(&ciphertext),
        });
        assert_eq!(unwrap_bundle(PASSPHRASE, &envelope).unwrap(), plaintext);
    }

    #[test]
    fn compression_header_tampering_and_unknown_values_fail() {
        let mut stripped = wrap_bundle(PASSPHRASE, b"payload", 7, json!({})).unwrap();
        stripped.as_object_mut().unwrap().remove("compression");
        assert_eq!(
            unwrap_bundle(PASSPHRASE, &stripped),
            Err(SecurityError::AuthenticationFailed)
        );

        let mut unknown = wrap_bundle(PASSPHRASE, b"payload", 7, json!({})).unwrap();
        unknown["compression"] = json!("zstd");
        assert_eq!(
            unwrap_bundle(PASSPHRASE, &unknown),
            Err(SecurityError::InvalidInput)
        );
    }

    #[test]
    fn gzip_decompression_rejects_output_over_limit() {
        let compressed = gzip_compress(&vec![b'a'; 1024]).unwrap();
        assert_eq!(
            gzip_decompress(&compressed, 512),
            Err(SecurityError::InvalidInput)
        );
        assert_eq!(gzip_decompress(&compressed, 1024).unwrap().len(), 1024);
    }
}
