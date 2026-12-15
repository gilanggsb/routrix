use std::{
    fs::{File, OpenOptions},
    path::Path,
};

use super::{
    AuthConfig, AuthError, CookieTransport, DEFAULT_PASSWORD, LEGACY_DEV_PASSWORD,
    MAX_ORIGIN_BYTES, MAX_PBKDF2_ITERATIONS, MAX_SECRET_BYTES, MAX_SESSION_LIFETIME_SECS,
    MIN_PASSWORD_BYTES, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS, SALT_LEN,
    SESSION_KEY_LEN, VERIFIER_LEN, put, take_array, take_u8, take_u16, take_u32, take_u64,
};

const CONFIG_MAGIC: &[u8; 8] = b"ROUAUTH1";
const CONFIG_VERSION: u8 = 1;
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
pub(super) const MAX_CONFIG_BYTES: usize = CONFIG_FIXED_LEN + MAX_ORIGIN_BYTES;

impl AuthConfig {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, AuthError> {
        if !(CONFIG_FIXED_LEN..=MAX_CONFIG_BYTES).contains(&bytes.len())
            || bytes.get(..CONFIG_MAGIC.len()) != Some(CONFIG_MAGIC)
        {
            return Err(AuthError::InvalidConfig);
        }
        let mut cursor = CONFIG_MAGIC.len();
        if take_u8(bytes, &mut cursor)? != CONFIG_VERSION {
            return Err(AuthError::InvalidConfig);
        }
        let transport = CookieTransport::decode(take_u8(bytes, &mut cursor)?)?;
        let iterations = take_u32(bytes, &mut cursor)?;
        let session_lifetime_secs = take_u64(bytes, &mut cursor)?;
        validate_ranges(iterations, session_lifetime_secs)?;
        let canonical_origin = parse_origin_slice(bytes, &mut cursor)?;
        validate_origin(transport, &canonical_origin)?;
        let config = Self {
            transport,
            iterations,
            session_lifetime_secs,
            canonical_origin,
            password_salt: take_array(bytes, &mut cursor)?,
            password_verifier: take_array(bytes, &mut cursor)?,
            cli_salt: take_array(bytes, &mut cursor)?,
            cli_verifier: take_array(bytes, &mut cursor)?,
            session_key: take_array(bytes, &mut cursor)?,
        };
        (cursor == bytes.len())
            .then_some(config)
            .ok_or(AuthError::InvalidConfig)
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![0u8; CONFIG_FIXED_LEN + self.canonical_origin.len()];
        let mut cursor = 0;
        put(&mut bytes, &mut cursor, CONFIG_MAGIC);
        put(&mut bytes, &mut cursor, &[CONFIG_VERSION]);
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
        put(&mut bytes, &mut cursor, &self.password_salt);
        put(&mut bytes, &mut cursor, &self.password_verifier);
        put(&mut bytes, &mut cursor, &self.cli_salt);
        put(&mut bytes, &mut cursor, &self.cli_verifier);
        put(&mut bytes, &mut cursor, &self.session_key);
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
