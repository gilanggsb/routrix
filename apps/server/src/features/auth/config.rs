use std::{fmt, io::Read, num::NonZeroU32, path::Path};

use ring::{hmac, pbkdf2, rand::SecureRandom};

use crate::shared::{
    keys::{ExternalKeyProvider, open_bytes, seal_bytes},
    security::{
        REDACTED, create_new_private_file, replace_private_file, validate_private_path,
        zeroize_bytes,
    },
};

use super::{
    AuthError, CookieTransport, DEFAULT_REFRESH_LIFETIME_SECS, MAX_SECRET_BYTES,
    MAX_SESSION_LIFETIME_SECS, PasswordCredential, RandomSource, RefreshCodec, SALT_LEN,
    SESSION_KEY_LEN, SessionCodec, VERIFIER_LEN,
    config_codec::{
        MAX_CONFIG_BYTES, MIN_CONFIG_BYTES, open_config_file, validate_new_password,
        validate_origin, validate_ranges, validate_secret,
    },
};

const REFRESH_DOMAIN_SEP: &[u8] = b"routrix-refresh-domain-v1";

#[derive(Clone)]
pub struct AuthConfig {
    pub(super) transport: CookieTransport,
    pub(super) iterations: u32,
    pub(super) session_lifetime_secs: u64,
    pub(super) canonical_origin: String,
    pub(super) password: PasswordCredential,
    pub(super) cli_salt: [u8; SALT_LEN],
    pub(super) cli_verifier: [u8; VERIFIER_LEN],
    pub(super) session_key: [u8; SESSION_KEY_LEN],
    /// The session key as stored on disk (`rtxe:v1:` envelope), when sealed.
    /// An unopened config holds a zeroed `session_key` next to it.
    pub(super) sealed_session_key: Option<String>,
    /// The dashboard stays behind the change-password gate until the password
    /// is changed, whatever it is (set for generated first-run passwords).
    pub(super) password_change_required: bool,
}

impl fmt::Debug for AuthConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AuthConfig")
            .field("transport", &self.transport)
            .field("iterations", &self.iterations)
            .field("session_lifetime_secs", &self.session_lifetime_secs)
            .field("canonical_origin", &REDACTED)
            .field("password", &REDACTED)
            .field("cli_salt", &REDACTED)
            .field("cli_verifier", &REDACTED)
            .field("session_key", &REDACTED)
            .field("sealed_session_key", &REDACTED)
            .field("password_change_required", &self.password_change_required)
            .finish()
    }
}

impl AuthConfig {
    /// Binary format (`ROUAUTH1`, version, cookie mode, PBKDF2 iterations for the
    /// CLI token, session lifetime, origin, password credential, CLI salt and
    /// verifier, session HMAC key). Version 1 stores the password as PBKDF2
    /// salt and verifier; version 2 stores an Argon2id PHC string; version 3
    /// stores the session key sealed with the master key.
    ///
    /// This reads files with a raw session key only. Use [`Self::load_with_keys`]
    /// for production, which also seals the key.
    pub fn load(path: &Path) -> Result<Self, AuthError> {
        let config = Self::read_file(path)?;
        if config.sealed_session_key.is_some() {
            return Err(AuthError::InvalidConfig);
        }
        Ok(config)
    }

    /// Loads the config and makes sure the session key is sealed with the
    /// active master key. A raw key (older file) is sealed and the file is
    /// rewritten. A key sealed with an older master key version is resealed with
    /// the active one, which is how master key rotation reaches auth.json.
    pub fn load_with_keys(path: &Path, keys: &dyn ExternalKeyProvider) -> Result<Self, AuthError> {
        let mut config = Self::read_file(path)?;
        let active = keys.active_key().map_err(|_| AuthError::InvalidConfig)?;
        if let Some(blob) = &config.sealed_session_key {
            let (mut bytes, version) =
                open_bytes(keys, blob).map_err(|_| AuthError::InvalidConfig)?;
            let key = <[u8; SESSION_KEY_LEN]>::try_from(bytes.as_slice());
            zeroize_bytes(&mut bytes);
            config.session_key = key.map_err(|_| AuthError::InvalidConfig)?;
            if version == active.version() {
                return Ok(config);
            }
        }
        let sealed =
            seal_bytes(&active, &config.session_key).map_err(|_| AuthError::InvalidConfig)?;
        config.sealed_session_key = Some(sealed);
        replace_private_file(path, &config.encode()).map_err(|_| AuthError::Io)?;
        Ok(config)
    }

    /// Copies the usable session key from the live config. Password rewrites
    /// keep the sealed blob opaque (no master key needed), so their result has
    /// no usable key until this is applied.
    pub(crate) fn with_session_key_from(mut self, live: &AuthConfig) -> Self {
        self.session_key = live.session_key;
        self
    }

    /// The same config for another dashboard origin; the cookie transport
    /// follows the origin scheme. Every other field is kept as is.
    pub fn with_origin(
        mut self,
        transport: CookieTransport,
        canonical_origin: &str,
    ) -> Result<Self, AuthError> {
        validate_origin(transport, canonical_origin)?;
        self.transport = transport;
        self.canonical_origin = canonical_origin.to_owned();
        Ok(self)
    }

    /// Loads the config from disk, swaps its origin and writes it back
    /// atomically (0600). The file is untouched when the origin is invalid or
    /// the write fails. Returns the rewritten config, with a usable session key.
    pub fn rewrite_origin(
        path: &Path,
        keys: &dyn ExternalKeyProvider,
        transport: CookieTransport,
        canonical_origin: &str,
    ) -> Result<Self, AuthError> {
        let config = Self::load_with_keys(path, keys)?.with_origin(transport, canonical_origin)?;
        replace_private_file(path, &config.encode()).map_err(|_| AuthError::Io)?;
        Ok(config)
    }

    fn read_file(path: &Path) -> Result<Self, AuthError> {
        validate_private_path(path).map_err(|_| AuthError::Io)?;
        let mut file = open_config_file(path)?;
        let metadata = file.metadata().map_err(|_| AuthError::Io)?;
        if !metadata.is_file()
            || metadata.len() < MIN_CONFIG_BYTES as u64
            || metadata.len() > MAX_CONFIG_BYTES as u64
        {
            return Err(AuthError::InvalidConfig);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o777 != 0o600 {
                return Err(AuthError::InvalidConfig);
            }
        }
        let mut bytes = vec![0u8; metadata.len() as usize];
        file.read_exact(&mut bytes).map_err(|_| AuthError::Io)?;
        let mut trailing = [0u8; 1];
        if file.read(&mut trailing).map_err(|_| AuthError::Io)? != 0 {
            return Err(AuthError::InvalidConfig);
        }
        Self::parse(&bytes)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn provision(
        path: &Path,
        password: &[u8],
        cli_token: &[u8],
        transport: CookieTransport,
        canonical_origin: &str,
        iterations: u32,
        session_lifetime_secs: u64,
        random: &dyn SecureRandom,
    ) -> Result<(), AuthError> {
        Self::provision_with_random(
            path,
            password,
            cli_token,
            transport,
            canonical_origin,
            iterations,
            session_lifetime_secs,
            random,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn provision_with_random<R: RandomSource + ?Sized>(
        path: &Path,
        password: &[u8],
        cli_token: &[u8],
        transport: CookieTransport,
        canonical_origin: &str,
        iterations: u32,
        session_lifetime_secs: u64,
        random: &R,
    ) -> Result<(), AuthError> {
        validate_secret(password)?;
        validate_secret(cli_token)?;
        validate_ranges(iterations, session_lifetime_secs)?;
        validate_origin(transport, canonical_origin)?;

        let mut cli_salt = [0u8; SALT_LEN];
        let mut session_key = [0u8; SESSION_KEY_LEN];
        random.fill_bytes(&mut cli_salt)?;
        random.fill_bytes(&mut session_key)?;

        let nz = NonZeroU32::new(iterations).ok_or(AuthError::InvalidConfig)?;
        let config = Self {
            transport,
            iterations: nz.get(),
            session_lifetime_secs,
            canonical_origin: canonical_origin.to_owned(),
            password: PasswordCredential::new_argon2id(password, random)?,
            cli_salt,
            cli_verifier: derive_verifier(nz, &cli_salt, cli_token),
            session_key,
            sealed_session_key: None,
            password_change_required: false,
        };
        create_new_private_file(path, &config.encode()).map_err(|_| AuthError::Io)
    }

    /// Writes a legacy version-1 (PBKDF2 password) file, as older releases did.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn provision_legacy_pbkdf2_for_test(
        path: &Path,
        password: &[u8],
        cli_token: &[u8],
        transport: CookieTransport,
        canonical_origin: &str,
        iterations: u32,
        session_lifetime_secs: u64,
        random: &dyn SecureRandom,
    ) -> Result<(), AuthError> {
        validate_ranges(iterations, session_lifetime_secs)?;
        validate_origin(transport, canonical_origin)?;
        let mut password_salt = [0u8; SALT_LEN];
        let mut cli_salt = [0u8; SALT_LEN];
        let mut session_key = [0u8; SESSION_KEY_LEN];
        random.fill_bytes(&mut password_salt)?;
        random.fill_bytes(&mut cli_salt)?;
        random.fill_bytes(&mut session_key)?;
        let nz = NonZeroU32::new(iterations).ok_or(AuthError::InvalidConfig)?;
        let config = Self {
            transport,
            iterations,
            session_lifetime_secs,
            canonical_origin: canonical_origin.to_owned(),
            password: PasswordCredential::Pbkdf2 {
                salt: password_salt,
                verifier: derive_verifier(nz, &password_salt, password),
            },
            cli_salt,
            cli_verifier: derive_verifier(nz, &cli_salt, cli_token),
            session_key,
            sealed_session_key: None,
            password_change_required: false,
        };
        create_new_private_file(path, &config.encode()).map_err(|_| AuthError::Io)
    }

    /// Sets a new password on an existing auth config file, enforcing length,
    /// non-reuse of the current password, and rejection of default passwords.
    pub fn change_password(
        path: &Path,
        new_password: &[u8],
        random: &dyn SecureRandom,
    ) -> Result<Self, AuthError> {
        Self::rewrite_password_with_random(path, new_password, true, false, random)
    }

    /// Resets the password on an existing auth config file (for CLI recovery),
    /// enforcing length bounds while allowing default or current passwords.
    /// A sealed session key is kept as an opaque blob, so the returned config
    /// has no usable session key and is meant to be dropped.
    pub fn reset_password(
        path: &Path,
        new_password: &[u8],
        random: &dyn SecureRandom,
    ) -> Result<Self, AuthError> {
        Self::rewrite_password_with_random(path, new_password, false, false, random)
    }

    /// Like [`Self::reset_password`], and the new password must be changed at
    /// the next login (used for generated passwords).
    pub fn reset_password_requiring_change(
        path: &Path,
        new_password: &[u8],
        random: &dyn SecureRandom,
    ) -> Result<Self, AuthError> {
        Self::rewrite_password_with_random(path, new_password, false, true, random)
    }

    /// Marks an existing config so that its password must be changed at the
    /// next login. Nothing else in the file changes.
    pub fn require_password_change(path: &Path) -> Result<Self, AuthError> {
        let existing = Self::read_file(path)?;
        if existing.password_change_required {
            return Ok(existing);
        }
        let updated = Self {
            password_change_required: true,
            ..existing
        };
        replace_private_file(path, &updated.encode()).map_err(|_| AuthError::Io)?;
        Ok(updated)
    }

    pub(super) fn rewrite_password_with_random<R: RandomSource + ?Sized>(
        path: &Path,
        new_password: &[u8],
        enforce_change_rules: bool,
        require_change: bool,
        random: &R,
    ) -> Result<Self, AuthError> {
        validate_new_password(new_password, enforce_change_rules)?;
        let existing = Self::read_file(path)?;
        if enforce_change_rules {
            match existing.verify_password(new_password) {
                Ok(()) => return Err(AuthError::InvalidSecret),
                Err(AuthError::AuthenticationFailed) => {}
                Err(error) => return Err(error),
            }
        }
        let updated = Self {
            password: PasswordCredential::new_argon2id(new_password, random)?,
            password_change_required: require_change,
            ..existing
        };
        replace_private_file(path, &updated.encode()).map_err(|_| AuthError::Io)?;
        Ok(updated)
    }

    /// True when the password must be changed before the dashboard opens,
    /// regardless of what the password is.
    pub fn password_change_required(&self) -> bool {
        self.password_change_required
    }

    /// True while the password is still a legacy PBKDF2 hash (format version 1).
    pub fn password_needs_upgrade(&self) -> bool {
        matches!(self.password, PasswordCredential::Pbkdf2 { .. })
    }

    /// Re-hashes a legacy PBKDF2 password with Argon2id and rewrites the file
    /// as format version 2. The password is verified again against the file on
    /// disk first. Nothing changes when the file is already version 2.
    pub fn upgrade_password_hash(
        path: &Path,
        password: &[u8],
        random: &dyn SecureRandom,
    ) -> Result<Self, AuthError> {
        let existing = Self::read_file(path)?;
        existing.verify_password(password)?;
        if !existing.password_needs_upgrade() {
            return Ok(existing);
        }
        let updated = Self {
            password: PasswordCredential::new_argon2id(password, random)?,
            ..existing
        };
        replace_private_file(path, &updated.encode()).map_err(|_| AuthError::Io)?;
        Ok(updated)
    }

    pub fn cookie_transport(&self) -> CookieTransport {
        self.transport
    }

    pub fn session_lifetime_secs(&self) -> u64 {
        self.session_lifetime_secs
    }

    pub fn canonical_origin(&self) -> &str {
        &self.canonical_origin
    }

    pub fn verify_password(&self, candidate: &[u8]) -> Result<(), AuthError> {
        if candidate.is_empty() || candidate.len() > MAX_SECRET_BYTES {
            return Err(AuthError::AuthenticationFailed);
        }
        self.password.verify(candidate, self.iterations)
    }

    pub fn verify_cli_token(&self, candidate: &[u8]) -> Result<(), AuthError> {
        self.verify_secret(candidate, &self.cli_salt, &self.cli_verifier)
    }

    pub fn session_codec(&self) -> SessionCodec {
        SessionCodec {
            key: self.session_key,
            lifetime_secs: self.session_lifetime_secs,
        }
    }

    pub fn refresh_lifetime_secs(&self) -> u64 {
        self.session_lifetime_secs
            .clamp(DEFAULT_REFRESH_LIFETIME_SECS, MAX_SESSION_LIFETIME_SECS)
    }

    pub fn refresh_codec(&self) -> RefreshCodec {
        let derived = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, &self.session_key),
            REFRESH_DOMAIN_SEP,
        );
        let mut key = [0u8; SESSION_KEY_LEN];
        key.copy_from_slice(derived.as_ref());
        RefreshCodec {
            key,
            lifetime_secs: self.refresh_lifetime_secs(),
        }
    }

    fn verify_secret(
        &self,
        candidate: &[u8],
        salt: &[u8; SALT_LEN],
        verifier: &[u8; VERIFIER_LEN],
    ) -> Result<(), AuthError> {
        if candidate.is_empty() || candidate.len() > MAX_SECRET_BYTES {
            return Err(AuthError::AuthenticationFailed);
        }
        let iterations = NonZeroU32::new(self.iterations).ok_or(AuthError::InvalidConfig)?;
        pbkdf2::verify(
            pbkdf2::PBKDF2_HMAC_SHA256,
            iterations,
            salt,
            candidate,
            verifier,
        )
        .map_err(|_| AuthError::AuthenticationFailed)
    }
}

fn derive_verifier(
    iterations: NonZeroU32,
    salt: &[u8; SALT_LEN],
    secret: &[u8],
) -> [u8; VERIFIER_LEN] {
    let mut verifier = [0u8; VERIFIER_LEN];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iterations,
        salt,
        secret,
        &mut verifier,
    );
    verifier
}
