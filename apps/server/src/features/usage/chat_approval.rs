//! Approvals the dashboard chat asks the user for: showing the stored error body of one
//! request to the model, and saving a privacy change. The server keeps no paused
//! conversation: the token proves that the server asked, and for what.

use std::{collections::HashMap, sync::Mutex};

use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};

/// How long the user has to answer.
pub(crate) const APPROVAL_TTL_SECS: u64 = 300;
const KEY_LABEL: &[u8] = b"routrix/chat-usage-approval/v1";
const NONCE_LEN: usize = 16;
/// Keeps a privacy token from ever passing as an error body token.
const PRIVACY_DOMAIN: &[u8] = b"privacy";

/// Nonces of answered approvals, kept until their token expires.
#[derive(Default)]
pub(crate) struct UsedApprovals(Mutex<HashMap<String, u64>>);

impl UsedApprovals {
    /// False when the nonce was used before.
    fn consume(&self, nonce: &str, expires: u64, now: u64) -> bool {
        let Ok(mut used) = self.0.lock() else {
            return false;
        };
        used.retain(|_, expiry| *expiry > now);
        used.insert(nonce.to_owned(), expires).is_none()
    }
}

/// The parts of a token. Nothing in it is trusted before `ApprovalSigner::redeem`.
pub(crate) struct ApprovalToken<'a> {
    pub(crate) request_ref: &'a str,
    expires: u64,
    nonce: &'a str,
    tag: Vec<u8>,
}

impl<'a> ApprovalToken<'a> {
    pub(crate) fn parse(token: &'a str) -> Option<Self> {
        let mut parts = token.split('.');
        let parsed = Self {
            request_ref: parts.next()?,
            expires: parts.next()?.parse().ok()?,
            nonce: parts.next()?,
            tag: from_hex(parts.next()?)?,
        };
        parts.next().is_none().then_some(parsed)
    }
}

/// A privacy token this server signed.
pub(crate) enum PrivacyGrant {
    /// Not answered before. `patch` may be applied to the settings `base_hash` names.
    Live {
        patch: Value,
        base_hash: String,
    },
    Expired {
        patch: Value,
    },
}

/// Every field has its length in front, so no two inputs give the same message.
fn framed(fields: &[&[u8]]) -> Vec<u8> {
    let mut message = Vec::new();
    for field in fields {
        message.extend_from_slice(&(field.len() as u64).to_be_bytes());
        message.extend_from_slice(field);
    }
    message
}

fn new_nonce() -> Option<String> {
    let mut random = [0u8; NONCE_LEN];
    SystemRandom::new().fill(&mut random).ok()?;
    Some(to_hex(&random))
}

/// Signs and checks approval tokens for one session.
pub(crate) struct ApprovalSigner {
    key: hmac::Key,
    session: Vec<u8>,
}

impl ApprovalSigner {
    /// `None` without a secret, so no token is made or accepted.
    pub(crate) fn new(secret: &[u8], session: &[u8]) -> Option<Self> {
        if secret.is_empty() {
            return None;
        }
        let root = hmac::Key::new(hmac::HMAC_SHA256, secret);
        let key = hmac::Key::new(hmac::HMAC_SHA256, hmac::sign(&root, KEY_LABEL).as_ref());
        Some(Self {
            key,
            session: session.to_vec(),
        })
    }

    fn message(&self, request_ref: &str, id: &str, expires: u64, nonce: &str) -> Vec<u8> {
        let expires = expires.to_string();
        framed(&[
            request_ref.as_bytes(),
            id.as_bytes(),
            &self.session,
            expires.as_bytes(),
            nonce.as_bytes(),
        ])
    }

    /// A token for `id`. It names the request by `request_ref` only.
    pub(crate) fn issue(&self, request_ref: &str, id: &str, now: u64) -> Option<String> {
        let nonce = new_nonce()?;
        let expires = now.checked_add(APPROVAL_TTL_SECS)?;
        let tag = hmac::sign(&self.key, &self.message(request_ref, id, expires, &nonce));
        Some(format!(
            "{request_ref}.{expires}.{nonce}.{}",
            to_hex(tag.as_ref())
        ))
    }

    /// True once for a token this signer made for `id` that has not expired.
    pub(crate) fn redeem(
        &self,
        token: &ApprovalToken<'_>,
        id: &str,
        now: u64,
        used: &UsedApprovals,
    ) -> bool {
        let message = self.message(token.request_ref, id, token.expires, token.nonce);
        hmac::verify(&self.key, &message, &token.tag).is_ok()
            && token.expires > now
            && used.consume(token.nonce, token.expires, now)
    }

    /// A token that carries the exact patch the user is shown, so the client cannot
    /// change it: `hex(JSON).hex(tag)`.
    pub(crate) fn issue_privacy(&self, patch: &Value, base_hash: &str, now: u64) -> Option<String> {
        let expires = now.checked_add(APPROVAL_TTL_SECS)?;
        let payload = json!({"patch": patch, "baseHash": base_hash,
            "expires": expires, "nonce": new_nonce()?})
        .to_string();
        let message = framed(&[PRIVACY_DOMAIN, &self.session, payload.as_bytes()]);
        let tag = hmac::sign(&self.key, &message);
        Some(format!(
            "{}.{}",
            to_hex(payload.as_bytes()),
            to_hex(tag.as_ref())
        ))
    }

    /// `None` for a token this signer did not make, or one answered before. A live token
    /// is spent by this call, whatever the user's answer is.
    pub(crate) fn redeem_privacy(
        &self,
        token: &str,
        now: u64,
        used: &UsedApprovals,
    ) -> Option<PrivacyGrant> {
        let (payload, tag) = token.split_once('.')?;
        let payload = from_hex(payload)?;
        let message = framed(&[PRIVACY_DOMAIN, &self.session, &payload]);
        hmac::verify(&self.key, &message, &from_hex(tag)?).ok()?;
        let mut signed: Value = serde_json::from_slice(&payload).ok()?;
        let patch = signed["patch"].take();
        let expires = signed["expires"].as_u64()?;
        if expires <= now {
            return Some(PrivacyGrant::Expired { patch });
        }
        if !used.consume(signed["nonce"].as_str()?, expires, now) {
            return None;
        }
        let base_hash = signed["baseHash"].as_str()?.to_owned();
        Some(PrivacyGrant::Live { patch, base_hash })
    }
}

pub(crate) fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000_000;

    fn signer(session: &[u8]) -> ApprovalSigner {
        ApprovalSigner::new(b"test-secret", session).unwrap()
    }

    fn redeem(
        signer: &ApprovalSigner,
        token: &str,
        id: &str,
        now: u64,
        used: &UsedApprovals,
    ) -> bool {
        ApprovalToken::parse(token).is_some_and(|token| signer.redeem(&token, id, now, used))
    }

    #[test]
    fn approval_token_single_use() {
        let (signer, used) = (signer(b"s1"), UsedApprovals::default());
        let token = signer.issue("req_abc", "id-1", NOW).unwrap();
        assert!(!token.contains("id-1"));
        assert!(redeem(&signer, &token, "id-1", NOW + 1, &used));
        assert!(!redeem(&signer, &token, "id-1", NOW + 2, &used));
    }

    #[test]
    fn approval_token_expires() {
        let (signer, used) = (signer(b"s1"), UsedApprovals::default());
        let token = signer.issue("req_abc", "id-1", NOW).unwrap();
        let late = NOW + APPROVAL_TTL_SECS;
        assert!(!redeem(&signer, &token, "id-1", late, &used));
        assert!(redeem(&signer, &token, "id-1", late - 1, &used));
        // A later token prunes the expired nonce.
        let next = signer.issue("req_abc", "id-1", late).unwrap();
        assert!(redeem(&signer, &next, "id-1", late, &used));
        assert_eq!(used.0.lock().unwrap().len(), 1);
    }

    /// The patch of a live grant.
    fn redeem_privacy(
        signer: &ApprovalSigner,
        token: &str,
        now: u64,
        used: &UsedApprovals,
    ) -> Option<Value> {
        match signer.redeem_privacy(token, now, used)? {
            PrivacyGrant::Live { patch, base_hash } => {
                assert_eq!(base_hash, "base");
                Some(patch)
            }
            PrivacyGrant::Expired { .. } => None,
        }
    }

    #[test]
    fn privacy_token_is_bound_and_single_use() {
        let (signer_a, used) = (signer(b"s1"), UsedApprovals::default());
        let patch = json!({"mode": "redact"});
        let token = signer_a.issue_privacy(&patch, "base", NOW).unwrap();
        // Still valid JSON, so only the signature can refuse it.
        let edited = token.replacen(&to_hex(br#""redact""#), &to_hex(br#""block" "#), 1);
        assert_ne!(edited, token);
        assert!(signer_a.redeem_privacy(&edited, NOW, &used).is_none());
        assert!(signer(b"s2").redeem_privacy(&token, NOW, &used).is_none());
        assert!(signer_a.redeem_privacy("junk", NOW, &used).is_none());
        assert_eq!(redeem_privacy(&signer_a, &token, NOW, &used), Some(patch));
        assert!(signer_a.redeem_privacy(&token, NOW + 1, &used).is_none());
    }

    #[test]
    fn privacy_token_expires() {
        let (signer, used) = (signer(b"s1"), UsedApprovals::default());
        let token = signer
            .issue_privacy(&json!({"mode": "block"}), "base", NOW)
            .unwrap();
        let late = NOW + APPROVAL_TTL_SECS;
        assert!(matches!(
            signer.redeem_privacy(&token, late, &used),
            Some(PrivacyGrant::Expired { .. })
        ));
        assert!(redeem_privacy(&signer, &token, late - 1, &used).is_some());
    }

    #[test]
    fn approval_wrong_request_rejected() {
        let (signer_a, used) = (signer(b"s1"), UsedApprovals::default());
        let token = signer_a.issue("req_abc", "id-1", NOW).unwrap();
        assert!(!redeem(&signer_a, &token, "id-2", NOW, &used));
        let renamed = token.replacen("req_abc", "req_def", 1);
        assert!(!redeem(&signer_a, &renamed, "id-1", NOW, &used));
        let longer = token.replacen(
            &format!(".{}.", NOW + APPROVAL_TTL_SECS),
            &format!(".{}.", NOW + 9_999),
            1,
        );
        assert!(!redeem(&signer_a, &longer, "id-1", NOW, &used));
        assert!(!redeem(&signer(b"s2"), &token, "id-1", NOW, &used));
        assert!(ApprovalSigner::new(b"", b"s1").is_none());
        assert!(ApprovalToken::parse("junk").is_none());
        assert!(redeem(&signer_a, &token, "id-1", NOW, &used));
    }
}
