use std::fmt;

use ring::hmac;

use crate::shared::security::REDACTED;

use super::{
    AuthError, RandomSource, SESSION_ID_LEN, SESSION_KEY_LEN, SESSION_TAG_LEN, hex_decode,
    hex_encode, take_array, take_u64,
};

const REFRESH_VERSION: u8 = 2;
const REFRESH_PAYLOAD_LEN: usize =
    1 + SESSION_ID_LEN + SESSION_ID_LEN + std::mem::size_of::<u64>() * 2;
const REFRESH_TOKEN_LEN: usize = REFRESH_PAYLOAD_LEN + SESSION_TAG_LEN;
pub(super) const REFRESH_TOKEN_ENCODED_LEN: usize = REFRESH_TOKEN_LEN * 2;

#[derive(Clone, PartialEq, Eq)]
pub struct RefreshToken {
    pub(super) encoded: String,
}

impl fmt::Debug for RefreshToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RefreshToken([REDACTED])")
    }
}

impl RefreshToken {
    pub fn from_cookie_value(value: &str) -> Result<Self, AuthError> {
        if value.len() != REFRESH_TOKEN_ENCODED_LEN {
            return Err(AuthError::InvalidSession);
        }
        let bytes = hex_decode(value)?;
        if bytes.len() != REFRESH_TOKEN_LEN {
            return Err(AuthError::InvalidSession);
        }
        Ok(Self {
            encoded: value.to_owned(),
        })
    }
}

#[derive(Clone)]
pub struct RefreshCodec {
    pub(super) key: [u8; SESSION_KEY_LEN],
    pub(super) lifetime_secs: u64,
}

impl fmt::Debug for RefreshCodec {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RefreshCodec")
            .field("key", &REDACTED)
            .field("lifetime_secs", &self.lifetime_secs)
            .finish()
    }
}

impl RefreshCodec {
    pub fn issue_new_family(&self, issued_at: u64) -> Result<RefreshToken, AuthError> {
        self.issue_with_random(issued_at, None, &ring::rand::SystemRandom::new())
    }

    pub fn issue(
        &self,
        issued_at: u64,
        family_id: [u8; SESSION_ID_LEN],
    ) -> Result<RefreshToken, AuthError> {
        self.issue_with_random(issued_at, Some(family_id), &ring::rand::SystemRandom::new())
    }

    pub(super) fn issue_with_random<R: RandomSource>(
        &self,
        issued_at: u64,
        family_id: Option<[u8; SESSION_ID_LEN]>,
        random: &R,
    ) -> Result<RefreshToken, AuthError> {
        if issued_at == 0 {
            return Err(AuthError::InvalidSession);
        }
        let expires_at = issued_at
            .checked_add(self.lifetime_secs)
            .ok_or(AuthError::InvalidSession)?;
        let mut id = [0u8; SESSION_ID_LEN];
        random.fill_bytes(&mut id)?;
        let family_id = match family_id {
            Some(existing) => existing,
            None => {
                let mut generated = [0u8; SESSION_ID_LEN];
                random.fill_bytes(&mut generated)?;
                generated
            }
        };
        let mut bytes = Vec::with_capacity(REFRESH_TOKEN_LEN);
        bytes.push(REFRESH_VERSION);
        bytes.extend_from_slice(&id);
        bytes.extend_from_slice(&family_id);
        bytes.extend_from_slice(&issued_at.to_be_bytes());
        bytes.extend_from_slice(&expires_at.to_be_bytes());
        let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &self.key), &bytes);
        bytes.extend_from_slice(tag.as_ref());
        Ok(RefreshToken {
            encoded: hex_encode(&bytes),
        })
    }

    pub fn verify(&self, token: &RefreshToken, now: u64) -> Result<RefreshClaims, AuthError> {
        let bytes = hex_decode(&token.encoded)?;
        if bytes.len() != REFRESH_TOKEN_LEN {
            return Err(AuthError::InvalidSession);
        }
        let tag_start = REFRESH_PAYLOAD_LEN;
        hmac::verify(
            &hmac::Key::new(hmac::HMAC_SHA256, &self.key),
            &bytes[..tag_start],
            &bytes[tag_start..],
        )
        .map_err(|_| AuthError::InvalidSession)?;
        if bytes[0] != REFRESH_VERSION {
            return Err(AuthError::InvalidSession);
        }
        let mut cursor = 1;
        let id = take_array(&bytes, &mut cursor).map_err(|_| AuthError::InvalidSession)?;
        let family_id = take_array(&bytes, &mut cursor).map_err(|_| AuthError::InvalidSession)?;
        let issued_at = take_u64(&bytes, &mut cursor).map_err(|_| AuthError::InvalidSession)?;
        let expires_at = take_u64(&bytes, &mut cursor).map_err(|_| AuthError::InvalidSession)?;
        if cursor != tag_start
            || issued_at == 0
            || issued_at > now
            || expires_at <= now
            || issued_at.checked_add(self.lifetime_secs) != Some(expires_at)
        {
            return Err(AuthError::InvalidSession);
        }
        Ok(RefreshClaims {
            id,
            family_id,
            issued_at,
            expires_at,
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RefreshClaims {
    id: [u8; SESSION_ID_LEN],
    family_id: [u8; SESSION_ID_LEN],
    issued_at: u64,
    expires_at: u64,
}

impl fmt::Debug for RefreshClaims {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RefreshClaims")
            .field("id", &REDACTED)
            .field("family_id", &REDACTED)
            .field("issued_at", &self.issued_at)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl RefreshClaims {
    pub fn id(&self) -> [u8; SESSION_ID_LEN] {
        self.id
    }

    pub fn family_id(&self) -> [u8; SESSION_ID_LEN] {
        self.family_id
    }

    pub fn issued_at(&self) -> u64 {
        self.issued_at
    }

    pub fn expires_at(&self) -> u64 {
        self.expires_at
    }
}
