use std::fmt;

use ring::hmac;

use crate::shared::security::REDACTED;

use super::{
    AuthConfig, AuthError, CSRF_BINDING_LEN, RandomSource, SESSION_ID_LEN, SESSION_KEY_LEN,
    SESSION_TAG_LEN, hex_decode, hex_encode, take_array, take_u64,
};

const SESSION_VERSION: u8 = 1;
const SESSION_PAYLOAD_LEN: usize =
    1 + SESSION_ID_LEN + std::mem::size_of::<u64>() * 2 + CSRF_BINDING_LEN;
const SESSION_TOKEN_LEN: usize = SESSION_PAYLOAD_LEN + SESSION_TAG_LEN;
pub(super) const SESSION_TOKEN_ENCODED_LEN: usize = SESSION_TOKEN_LEN * 2;

impl AuthConfig {
    pub fn csrf_token(&self, claims: &SessionClaims) -> CsrfToken {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.session_key);
        CsrfToken {
            encoded: hex_encode(hmac::sign(&key, &claims.csrf_binding).as_ref()),
        }
    }

    pub fn verify_csrf_token(
        &self,
        claims: &SessionClaims,
        candidate: &str,
    ) -> Result<(), AuthError> {
        if candidate.len() != SESSION_TAG_LEN * 2 {
            return Err(AuthError::AuthenticationFailed);
        }
        let candidate = hex_decode(candidate).map_err(|_| AuthError::AuthenticationFailed)?;
        hmac::verify(
            &hmac::Key::new(hmac::HMAC_SHA256, &self.session_key),
            &claims.csrf_binding,
            &candidate,
        )
        .map_err(|_| AuthError::AuthenticationFailed)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct CsrfToken {
    encoded: String,
}

impl CsrfToken {
    pub fn expose_for_response(&self) -> &str {
        &self.encoded
    }
}

impl fmt::Debug for CsrfToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CsrfToken([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SessionToken {
    pub(super) encoded: String,
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionToken([REDACTED])")
    }
}

impl SessionToken {
    pub fn from_cookie_value(value: &str) -> Result<Self, AuthError> {
        if value.len() != SESSION_TOKEN_ENCODED_LEN {
            return Err(AuthError::InvalidSession);
        }
        let bytes = hex_decode(value)?;
        if bytes.len() != SESSION_TOKEN_LEN {
            return Err(AuthError::InvalidSession);
        }
        Ok(Self {
            encoded: value.to_owned(),
        })
    }
}

#[derive(Clone)]
pub struct SessionCodec {
    pub(super) key: [u8; SESSION_KEY_LEN],
    pub(super) lifetime_secs: u64,
}

impl fmt::Debug for SessionCodec {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionCodec")
            .field("key", &REDACTED)
            .field("lifetime_secs", &self.lifetime_secs)
            .finish()
    }
}

impl SessionCodec {
    pub fn issue(&self, issued_at: u64) -> Result<SessionToken, AuthError> {
        self.issue_with_random(issued_at, &ring::rand::SystemRandom::new())
    }

    pub(super) fn issue_with_random<R: RandomSource>(
        &self,
        issued_at: u64,
        random: &R,
    ) -> Result<SessionToken, AuthError> {
        if issued_at == 0 {
            return Err(AuthError::InvalidSession);
        }
        let expires_at = issued_at
            .checked_add(self.lifetime_secs)
            .ok_or(AuthError::InvalidSession)?;
        let mut id = [0u8; SESSION_ID_LEN];
        let mut csrf_binding = [0u8; CSRF_BINDING_LEN];
        random.fill_bytes(&mut id)?;
        random.fill_bytes(&mut csrf_binding)?;

        let mut bytes = Vec::with_capacity(SESSION_TOKEN_LEN);
        bytes.push(SESSION_VERSION);
        bytes.extend_from_slice(&id);
        bytes.extend_from_slice(&issued_at.to_be_bytes());
        bytes.extend_from_slice(&expires_at.to_be_bytes());
        bytes.extend_from_slice(&csrf_binding);
        let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &self.key), &bytes);
        bytes.extend_from_slice(tag.as_ref());
        Ok(SessionToken {
            encoded: hex_encode(&bytes),
        })
    }

    pub fn verify(&self, token: &SessionToken, now: u64) -> Result<SessionClaims, AuthError> {
        let bytes = hex_decode(&token.encoded)?;
        if bytes.len() != SESSION_TOKEN_LEN {
            return Err(AuthError::InvalidSession);
        }
        let tag_start = SESSION_PAYLOAD_LEN;
        hmac::verify(
            &hmac::Key::new(hmac::HMAC_SHA256, &self.key),
            &bytes[..tag_start],
            &bytes[tag_start..],
        )
        .map_err(|_| AuthError::InvalidSession)?;
        if bytes[0] != SESSION_VERSION {
            return Err(AuthError::InvalidSession);
        }
        let mut cursor = 1;
        let id = take_array(&bytes, &mut cursor).map_err(|_| AuthError::InvalidSession)?;
        let issued_at = take_u64(&bytes, &mut cursor).map_err(|_| AuthError::InvalidSession)?;
        let expires_at = take_u64(&bytes, &mut cursor).map_err(|_| AuthError::InvalidSession)?;
        let csrf_binding =
            take_array(&bytes, &mut cursor).map_err(|_| AuthError::InvalidSession)?;
        if cursor != tag_start
            || issued_at == 0
            || issued_at > now
            || expires_at <= now
            || issued_at.checked_add(self.lifetime_secs) != Some(expires_at)
        {
            return Err(AuthError::InvalidSession);
        }
        Ok(SessionClaims {
            id,
            issued_at,
            expires_at,
            csrf_binding,
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SessionClaims {
    id: [u8; SESSION_ID_LEN],
    issued_at: u64,
    expires_at: u64,
    csrf_binding: [u8; CSRF_BINDING_LEN],
}

impl fmt::Debug for SessionClaims {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionClaims")
            .field("id", &REDACTED)
            .field("issued_at", &self.issued_at)
            .field("expires_at", &self.expires_at)
            .field("csrf_binding", &REDACTED)
            .finish()
    }
}

impl SessionClaims {
    pub fn id(&self) -> [u8; SESSION_ID_LEN] {
        self.id
    }

    pub fn issued_at(&self) -> u64 {
        self.issued_at
    }

    pub fn expires_at(&self) -> u64 {
        self.expires_at
    }

    pub fn csrf_binding(&self) -> [u8; CSRF_BINDING_LEN] {
        self.csrf_binding
    }
}
