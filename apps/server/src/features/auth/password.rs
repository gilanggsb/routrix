//! Dashboard password credentials: Argon2id (PHC string) for new hashes and
//! legacy PBKDF2-HMAC-SHA256 for config files written before format version 2.

use std::num::NonZeroU32;

use argon2::{
    Algorithm, Argon2, Params, Version,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use ring::pbkdf2;

use super::{
    ARGON2_M_COST_KIB, ARGON2_MAX_M_COST_KIB, ARGON2_MAX_P_COST, ARGON2_MAX_T_COST, ARGON2_P_COST,
    ARGON2_T_COST, AuthError, RandomSource, SALT_LEN, VERIFIER_LEN,
};

#[derive(Clone, PartialEq, Eq)]
pub(super) enum PasswordCredential {
    /// Legacy format version 1: PBKDF2 salt and verifier (iterations live in the config).
    Pbkdf2 {
        salt: [u8; SALT_LEN],
        verifier: [u8; VERIFIER_LEN],
    },
    /// Format version 2: Argon2id PHC string (salt and parameters included).
    Argon2id(String),
}

impl PasswordCredential {
    pub(super) fn new_argon2id<R: RandomSource + ?Sized>(
        password: &[u8],
        random: &R,
    ) -> Result<Self, AuthError> {
        let mut salt = [0u8; SALT_LEN];
        random.fill_bytes(&mut salt)?;
        let params = Params::new(ARGON2_M_COST_KIB, ARGON2_T_COST, ARGON2_P_COST, None)
            .map_err(|_| AuthError::InvalidConfig)?;
        let salt = SaltString::encode_b64(&salt).map_err(|_| AuthError::InvalidConfig)?;
        let hasher = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let phc = hasher
            .hash_password(password, &salt)
            .map_err(|_| AuthError::InvalidConfig)?
            .to_string();
        validate_phc(&phc)?;
        Ok(Self::Argon2id(phc))
    }

    pub(super) fn verify(&self, candidate: &[u8], iterations: u32) -> Result<(), AuthError> {
        match self {
            Self::Pbkdf2 { salt, verifier } => {
                let iterations = NonZeroU32::new(iterations).ok_or(AuthError::InvalidConfig)?;
                pbkdf2::verify(
                    pbkdf2::PBKDF2_HMAC_SHA256,
                    iterations,
                    salt,
                    candidate,
                    verifier,
                )
                .map_err(|_| AuthError::AuthenticationFailed)
            }
            Self::Argon2id(phc) => {
                let parsed = PasswordHash::new(phc).map_err(|_| AuthError::InvalidConfig)?;
                Argon2::default()
                    .verify_password(candidate, &parsed)
                    .map_err(|_| AuthError::AuthenticationFailed)
            }
        }
    }
}

/// Accepts only a well-formed Argon2id v19 hash with bounded cost parameters,
/// so a tampered file cannot make a login allocate unbounded memory.
pub(super) fn validate_phc(phc: &str) -> Result<(), AuthError> {
    let parsed = PasswordHash::new(phc).map_err(|_| AuthError::InvalidConfig)?;
    if parsed.algorithm.as_str() != "argon2id"
        || parsed.version != Some(0x13)
        || parsed.salt.is_none()
        || parsed.hash.is_none()
    {
        return Err(AuthError::InvalidConfig);
    }
    let params = Params::try_from(&parsed).map_err(|_| AuthError::InvalidConfig)?;
    if !(1..=ARGON2_MAX_M_COST_KIB).contains(&params.m_cost())
        || !(1..=ARGON2_MAX_T_COST).contains(&params.t_cost())
        || !(1..=ARGON2_MAX_P_COST).contains(&params.p_cost())
    {
        return Err(AuthError::InvalidConfig);
    }
    Ok(())
}
