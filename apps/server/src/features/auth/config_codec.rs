use std::{
    fs::{File, OpenOptions},
    path::Path,
};

use crate::shared::keys::CIPHERTEXT_PREFIX;

use super::{
    AuthConfig, AuthError, CookieTransport, DEFAULT_PASSWORD, LEGACY_DEV_PASSWORD,
    MAX_ORIGIN_BYTES, MAX_PBKDF2_ITERATIONS, MAX_PHC_BYTES, MAX_SECRET_BYTES,
    MAX_SESSION_LIFETIME_SECS, MIN_PASSWORD_BYTES, MIN_PBKDF2_ITERATIONS,
    MIN_SESSION_LIFETIME_SECS, PasswordCredential, SALT_LEN, SESSION_KEY_LEN, VERIFIER_LEN,
    password::validate_phc, put, take_array, take_u8, take_u16, take_u32, take_u64,
};

const CONFIG_MAGIC: &[u8; 8] = b"ROUAUTH1";
/// Version 1 stores the password as a PBKDF2 salt and verifier.
const CONFIG_VERSION_PBKDF2: u8 = 1;
/// Version 2 stores the password as an Argon2id PHC string (u16 length prefix).
const CONFIG_VERSION_ARGON2: u8 = 2;
/// Version 3 stores the session key as a sealed `rtxe:v1:` envelope (u16 length
/// prefix) and tags the password kind with one byte. Versions 1 and 2 store the
/// session key raw and are rewritten as version 3 once a master key is known.
const CONFIG_VERSION_SEALED: u8 = 3;
/// Version 4 adds a flags byte after the origin and a key-form byte before the
/// session key, which is then raw or sealed. It is written only when a flag is
/// set, so files without flags keep their older, byte-identical layout.
const CONFIG_VERSION_FLAGS: u8 = 4;
const FLAG_PASSWORD_CHANGE_REQUIRED: u8 = 0b0000_0001;
const KEY_FORM_RAW: u8 = 1;
const KEY_FORM_SEALED: u8 = 2;
const PASSWORD_KIND_PBKDF2: u8 = 1;
const PASSWORD_KIND_ARGON2: u8 = 2;
pub(super) const MAX_SEALED_KEY_BYTES: usize = 512;
/// Size of a version-1 file without the origin. Version 2 is shorter by the
/// PBKDF2 salt and verifier, plus the PHC length prefix and PHC string.
pub(super) const CONFIG_FIXED_LEN: usize = CONFIG_MAGIC.len()
    + 1
    + 1
    + std::mem::size_of::<u32>()
    + std::mem::size_of::<u64>()
    + std::mem::size_of::<u16>()
    + SALT_LEN
    + VERIFIER_LEN
    + SALT_LEN
    + VERIFIER_LEN
    + SESSION_KEY_LEN;
pub(super) const MIN_CONFIG_BYTES: usize = CONFIG_FIXED_LEN - SALT_LEN - VERIFIER_LEN;
pub(super) const MAX_CONFIG_BYTES: usize = CONFIG_FIXED_LEN
    + MAX_ORIGIN_BYTES
    + std::mem::size_of::<u16>()
    + MAX_PHC_BYTES
    + 1
    + std::mem::size_of::<u16>()
    + MAX_SEALED_KEY_BYTES
    + 2;

impl AuthConfig {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, AuthError> {
        if !(MIN_CONFIG_BYTES..=MAX_CONFIG_BYTES).contains(&bytes.len())
            || bytes.get(..CONFIG_MAGIC.len()) != Some(CONFIG_MAGIC)
        {
            return Err(AuthError::InvalidConfig);
        }
        let mut cursor = CONFIG_MAGIC.len();
        let version = take_u8(bytes, &mut cursor)?;
        if !matches!(
            version,
            CONFIG_VERSION_PBKDF2
                | CONFIG_VERSION_ARGON2
                | CONFIG_VERSION_SEALED
                | CONFIG_VERSION_FLAGS
        ) {
            return Err(AuthError::InvalidConfig);
        }
        let transport = CookieTransport::decode(take_u8(bytes, &mut cursor)?)?;
        let iterations = take_u32(bytes, &mut cursor)?;
        let session_lifetime_secs = take_u64(bytes, &mut cursor)?;
        validate_ranges(iterations, session_lifetime_secs)?;
        let canonical_origin = parse_origin_slice(bytes, &mut cursor)?;
        validate_origin(transport, &canonical_origin)?;
        let flags = if version == CONFIG_VERSION_FLAGS {
            let flags = take_u8(bytes, &mut cursor)?;
            if flags & !FLAG_PASSWORD_CHANGE_REQUIRED != 0 {
                return Err(AuthError::InvalidConfig);
            }
            flags
        } else {
            0
        };
        let argon2 = match version {
            CONFIG_VERSION_PBKDF2 => false,
            CONFIG_VERSION_ARGON2 => true,
            _ => match take_u8(bytes, &mut cursor)? {
                PASSWORD_KIND_PBKDF2 => false,
                PASSWORD_KIND_ARGON2 => true,
                _ => return Err(AuthError::InvalidConfig),
            },
        };
        let password = if !argon2 {
            PasswordCredential::Pbkdf2 {
                salt: take_array(bytes, &mut cursor)?,
                verifier: take_array(bytes, &mut cursor)?,
            }
        } else {
            let length = take_u16(bytes, &mut cursor)? as usize;
            let end = cursor.checked_add(length).ok_or(AuthError::InvalidConfig)?;
            let slice = bytes.get(cursor..end).ok_or(AuthError::InvalidConfig)?;
            let phc = std::str::from_utf8(slice).map_err(|_| AuthError::InvalidConfig)?;
            validate_phc(phc)?;
            cursor = end;
            PasswordCredential::Argon2id(phc.to_owned())
        };
        let cli_salt = take_array(bytes, &mut cursor)?;
        let cli_verifier = take_array(bytes, &mut cursor)?;
        let sealed_key = match version {
            CONFIG_VERSION_SEALED => true,
            CONFIG_VERSION_FLAGS => match take_u8(bytes, &mut cursor)? {
                KEY_FORM_RAW => false,
                KEY_FORM_SEALED => true,
                _ => return Err(AuthError::InvalidConfig),
            },
            _ => false,
        };
        let (session_key, sealed_session_key) = if sealed_key {
            let length = take_u16(bytes, &mut cursor)? as usize;
            let end = cursor.checked_add(length).ok_or(AuthError::InvalidConfig)?;
            let slice = bytes.get(cursor..end).ok_or(AuthError::InvalidConfig)?;
            let sealed = std::str::from_utf8(slice).map_err(|_| AuthError::InvalidConfig)?;
            if length > MAX_SEALED_KEY_BYTES
                || !sealed.is_ascii()
                || !sealed.starts_with(CIPHERTEXT_PREFIX)
            {
                return Err(AuthError::InvalidConfig);
            }
            cursor = end;
            // The key stays unresolved until the master key opens the blob.
            ([0u8; SESSION_KEY_LEN], Some(sealed.to_owned()))
        } else {
            (take_array(bytes, &mut cursor)?, None)
        };
        let config = Self {
            transport,
            iterations,
            session_lifetime_secs,
            canonical_origin,
            password,
            cli_salt,
            cli_verifier,
            session_key,
            sealed_session_key,
            password_change_required: flags & FLAG_PASSWORD_CHANGE_REQUIRED != 0,
        };
        (cursor == bytes.len())
            .then_some(config)
            .ok_or(AuthError::InvalidConfig)
    }

    /// Writes version 4 when a flag is set. Otherwise version 3 when a sealed
    /// session key is held, else version 1 for PBKDF2 passwords and version 2
    /// for Argon2id (raw session key).
    pub(super) fn encode(&self) -> Vec<u8> {
        if self.password_change_required {
            return self.encode_with_flags();
        }
        let sealed = self.sealed_session_key.as_deref();
        let (version, password_len) = match (&self.password, sealed) {
            (PasswordCredential::Pbkdf2 { .. }, None) => {
                (CONFIG_VERSION_PBKDF2, SALT_LEN + VERIFIER_LEN)
            }
            (PasswordCredential::Argon2id(phc), None) => (
                CONFIG_VERSION_ARGON2,
                std::mem::size_of::<u16>() + phc.len(),
            ),
            (PasswordCredential::Pbkdf2 { .. }, Some(_)) => {
                (CONFIG_VERSION_SEALED, 1 + SALT_LEN + VERIFIER_LEN)
            }
            (PasswordCredential::Argon2id(phc), Some(_)) => (
                CONFIG_VERSION_SEALED,
                1 + std::mem::size_of::<u16>() + phc.len(),
            ),
        };
        let fixed = CONFIG_FIXED_LEN - SALT_LEN - VERIFIER_LEN - SESSION_KEY_LEN;
        let key_len = match sealed {
            Some(blob) => std::mem::size_of::<u16>() + blob.len(),
            None => SESSION_KEY_LEN,
        };
        let mut bytes = vec![0u8; fixed + password_len + self.canonical_origin.len() + key_len];
        let mut cursor = 0;
        put(&mut bytes, &mut cursor, CONFIG_MAGIC);
        put(&mut bytes, &mut cursor, &[version]);
        put(&mut bytes, &mut cursor, &[self.transport.encode()]);
        put(&mut bytes, &mut cursor, &self.iterations.to_be_bytes());
        put(
            &mut bytes,
            &mut cursor,
            &self.session_lifetime_secs.to_be_bytes(),
        );
        put(
            &mut bytes,
            &mut cursor,
            &(self.canonical_origin.len() as u16).to_be_bytes(),
        );
        put(&mut bytes, &mut cursor, self.canonical_origin.as_bytes());
        match &self.password {
            PasswordCredential::Pbkdf2 { salt, verifier } => {
                if sealed.is_some() {
                    put(&mut bytes, &mut cursor, &[PASSWORD_KIND_PBKDF2]);
                }
                put(&mut bytes, &mut cursor, salt);
                put(&mut bytes, &mut cursor, verifier);
            }
            PasswordCredential::Argon2id(phc) => {
                if sealed.is_some() {
                    put(&mut bytes, &mut cursor, &[PASSWORD_KIND_ARGON2]);
                }
                put(&mut bytes, &mut cursor, &(phc.len() as u16).to_be_bytes());
                put(&mut bytes, &mut cursor, phc.as_bytes());
            }
        }
        put(&mut bytes, &mut cursor, &self.cli_salt);
        put(&mut bytes, &mut cursor, &self.cli_verifier);
        match sealed {
            Some(blob) => {
                put(&mut bytes, &mut cursor, &(blob.len() as u16).to_be_bytes());
                put(&mut bytes, &mut cursor, blob.as_bytes());
            }
            None => put(&mut bytes, &mut cursor, &self.session_key),
        }
        bytes
    }

    fn encode_with_flags(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(MAX_CONFIG_BYTES);
        bytes.extend_from_slice(CONFIG_MAGIC);
        bytes.push(CONFIG_VERSION_FLAGS);
        bytes.push(self.transport.encode());
        bytes.extend_from_slice(&self.iterations.to_be_bytes());
        bytes.extend_from_slice(&self.session_lifetime_secs.to_be_bytes());
        bytes.extend_from_slice(&(self.canonical_origin.len() as u16).to_be_bytes());
        bytes.extend_from_slice(self.canonical_origin.as_bytes());
        let mut flags = 0;
        if self.password_change_required {
            flags |= FLAG_PASSWORD_CHANGE_REQUIRED;
        }
        bytes.push(flags);
        match &self.password {
            PasswordCredential::Pbkdf2 { salt, verifier } => {
                bytes.push(PASSWORD_KIND_PBKDF2);
                bytes.extend_from_slice(salt);
                bytes.extend_from_slice(verifier);
            }
            PasswordCredential::Argon2id(phc) => {
                bytes.push(PASSWORD_KIND_ARGON2);
                bytes.extend_from_slice(&(phc.len() as u16).to_be_bytes());
                bytes.extend_from_slice(phc.as_bytes());
            }
        }
        bytes.extend_from_slice(&self.cli_salt);
        bytes.extend_from_slice(&self.cli_verifier);
        match self.sealed_session_key.as_deref() {
            Some(blob) => {
                bytes.push(KEY_FORM_SEALED);
                bytes.extend_from_slice(&(blob.len() as u16).to_be_bytes());
                bytes.extend_from_slice(blob.as_bytes());
            }
            None => {
                bytes.push(KEY_FORM_RAW);
                bytes.extend_from_slice(&self.session_key);
            }
        }
        bytes
    }

    #[cfg(test)]
    pub(super) fn encode_for_test(&self) -> Vec<u8> {
        self.encode()
    }
}

fn parse_origin_slice(bytes: &[u8], cursor: &mut usize) -> Result<String, AuthError> {
    let origin_len = take_u16(bytes, cursor)? as usize;
    if origin_len > MAX_ORIGIN_BYTES {
        return Err(AuthError::InvalidConfig);
    }
    let origin_end = cursor
        .checked_add(origin_len)
        .ok_or(AuthError::InvalidConfig)?;
    let slice = bytes
        .get(*cursor..origin_end)
        .ok_or(AuthError::InvalidConfig)?;
    let origin = std::str::from_utf8(slice).map_err(|_| AuthError::InvalidConfig)?;
    *cursor = origin_end;
    Ok(origin.to_owned())
}

pub(super) fn open_config_file(path: &Path) -> Result<File, AuthError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options.open(path).map_err(|_| AuthError::Io)
}

pub(super) fn validate_secret(secret: &[u8]) -> Result<(), AuthError> {
    if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
        return Err(AuthError::InvalidSecret);
    }
    Ok(())
}

pub(super) fn validate_new_password(
    password: &[u8],
    reject_defaults: bool,
) -> Result<(), AuthError> {
    if !(MIN_PASSWORD_BYTES..=MAX_SECRET_BYTES).contains(&password.len()) {
        return Err(AuthError::InvalidSecret);
    }
    if reject_defaults
        && (password == DEFAULT_PASSWORD.as_bytes() || password == LEGACY_DEV_PASSWORD.as_bytes())
    {
        return Err(AuthError::InvalidSecret);
    }
    Ok(())
}

pub(super) fn validate_origin(transport: CookieTransport, origin: &str) -> Result<(), AuthError> {
    if origin.is_empty() || origin.len() > MAX_ORIGIN_BYTES || !origin.is_ascii() {
        return Err(AuthError::InvalidConfig);
    }
    let parsed = url::Url::parse(origin).map_err(|_| AuthError::InvalidConfig)?;
    if parsed.origin().ascii_serialization() != origin
        || parsed.username() != ""
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err(AuthError::InvalidConfig);
    }
    match transport {
        CookieTransport::LoopbackHttp => validate_loopback_origin(&parsed),
        CookieTransport::Https if parsed.scheme() != "https" => Err(AuthError::InvalidConfig),
        CookieTransport::Https => Ok(()),
    }
}

fn validate_loopback_origin(parsed: &url::Url) -> Result<(), AuthError> {
    if parsed.scheme() != "http" {
        return Err(AuthError::InvalidConfig);
    }
    let loopback = match parsed.host() {
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        None => false,
    };
    loopback.then_some(()).ok_or(AuthError::InvalidConfig)
}

pub(super) fn validate_ranges(iterations: u32, lifetime_secs: u64) -> Result<(), AuthError> {
    if !(MIN_PBKDF2_ITERATIONS..=MAX_PBKDF2_ITERATIONS).contains(&iterations)
        || !(MIN_SESSION_LIFETIME_SECS..=MAX_SESSION_LIFETIME_SECS).contains(&lifetime_secs)
    {
        return Err(AuthError::InvalidConfig);
    }
    Ok(())
}
