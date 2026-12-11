use std::{
    fmt,
    fs::{File, OpenOptions},
    io::Read,
    num::NonZeroU32,
    path::Path,
};

use ring::{hmac, pbkdf2, rand::SecureRandom};

use crate::security::{REDACTED, create_new_private_file, validate_private_path};

const CONFIG_MAGIC: &[u8; 8] = b"ROUAUTH1";
const CONFIG_VERSION: u8 = 1;
const SESSION_VERSION: u8 = 1;
const REFRESH_VERSION: u8 = 2;
const REFRESH_DOMAIN_SEP: &[u8] = b"routrix-refresh-domain-v1";
const SALT_LEN: usize = 16;
const VERIFIER_LEN: usize = 32;
const SESSION_KEY_LEN: usize = 32;
const SESSION_ID_LEN: usize = 16;
const CSRF_BINDING_LEN: usize = 32;
const SESSION_TAG_LEN: usize = 32;
const SESSION_PAYLOAD_LEN: usize =
    1 + SESSION_ID_LEN + std::mem::size_of::<u64>() * 2 + CSRF_BINDING_LEN;
const SESSION_TOKEN_LEN: usize = SESSION_PAYLOAD_LEN + SESSION_TAG_LEN;
const SESSION_TOKEN_ENCODED_LEN: usize = SESSION_TOKEN_LEN * 2;
const REFRESH_PAYLOAD_LEN: usize =
    1 + SESSION_ID_LEN + SESSION_ID_LEN + std::mem::size_of::<u64>() * 2;
const REFRESH_TOKEN_LEN: usize = REFRESH_PAYLOAD_LEN + SESSION_TAG_LEN;
const REFRESH_TOKEN_ENCODED_LEN: usize = REFRESH_TOKEN_LEN * 2;
pub const MAX_COOKIE_HEADER_COUNT: usize = 64;
pub const MAX_COOKIE_HEADER_BYTES: usize = 4096;
const CONFIG_FIXED_LEN: usize = CONFIG_MAGIC.len()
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

pub const MAX_ORIGIN_BYTES: usize = 256;
const MAX_CONFIG_BYTES: usize = CONFIG_FIXED_LEN + MAX_ORIGIN_BYTES;

pub const MIN_PBKDF2_ITERATIONS: u32 = 100_000;
pub const MAX_PBKDF2_ITERATIONS: u32 = 10_000_000;
pub const MIN_SESSION_LIFETIME_SECS: u64 = 60;
pub const DEFAULT_REFRESH_LIFETIME_SECS: u64 = 7 * 24 * 60 * 60;
pub const MAX_SESSION_LIFETIME_SECS: u64 = 30 * 24 * 60 * 60;
pub const MAX_SECRET_BYTES: usize = 4096;

/// The transport expected to carry the session cookie.
///
/// HTTPS uses the hardened `__Host-` name and `Secure`. Local development over
/// loopback HTTP must use the unprefixed, non-Secure form because browsers do
/// not send Secure cookies over plain HTTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookieTransport {
    LoopbackHttp,
    Https,
}

impl CookieTransport {
    fn encode(self) -> u8 {
        match self {
            Self::LoopbackHttp => 1,
            Self::Https => 2,
        }
    }

    fn decode(value: u8) -> Result<Self, AuthError> {
        match value {
            1 => Ok(Self::LoopbackHttp),
            2 => Ok(Self::Https),
            _ => Err(AuthError::InvalidConfig),
        }
    }

    fn cookie_name(self) -> &'static str {
        match self {
            Self::LoopbackHttp => "routrix_session",
            Self::Https => "__Host-routrix_session",
        }
    }

    fn refresh_cookie_name(self) -> &'static str {
        match self {
            Self::LoopbackHttp => "routrix_refresh",
            Self::Https => "__Host-routrix_refresh",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthError {
    InvalidConfig,
    InvalidSecret,
    AuthenticationFailed,
    RandomGenerationFailed,
    InvalidSession,
    InvalidCookie,
    Io,
}

impl fmt::Display for AuthError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidConfig => "invalid authentication configuration",
            Self::InvalidSecret => "invalid authentication secret input",
            Self::AuthenticationFailed => "authentication failed",
            Self::RandomGenerationFailed => "secure random generation failed",
            Self::InvalidSession => "invalid session",
            Self::InvalidCookie => "invalid cookie header",
            Self::Io => "authentication configuration file operation failed",
        })
    }
}

impl std::error::Error for AuthError {}

#[derive(Clone)]
pub struct AuthConfig {
    transport: CookieTransport,
    iterations: u32,
    session_lifetime_secs: u64,
    canonical_origin: String,
    password_salt: [u8; SALT_LEN],
    password_verifier: [u8; VERIFIER_LEN],
    cli_salt: [u8; SALT_LEN],
    cli_verifier: [u8; VERIFIER_LEN],
    session_key: [u8; SESSION_KEY_LEN],
}

impl fmt::Debug for AuthConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AuthConfig")
            .field("transport", &self.transport)
            .field("iterations", &self.iterations)
            .field("session_lifetime_secs", &self.session_lifetime_secs)
            .field("canonical_origin", &REDACTED)
            .field("password_salt", &REDACTED)
            .field("password_verifier", &REDACTED)
            .field("cli_salt", &REDACTED)
            .field("cli_verifier", &REDACTED)
            .field("session_key", &REDACTED)
            .finish()
    }
}

impl AuthConfig {
    /// Exact version-1 binary format, in network byte order:
    ///
    /// `ROUAUTH1` magic (8 bytes), version (1), cookie mode (1), PBKDF2
    /// iterations (u32), session lifetime seconds (u64), origin length (u16),
    /// canonical UTF-8 origin, password salt (16), password PBKDF2-HMAC-SHA256
    /// verifier (32), CLI salt (16), CLI verifier (32), and session
    /// HMAC-SHA256 key (32). The origin length determines the exact total;
    /// extensions and trailing data require a new version.
    pub fn load(path: &Path) -> Result<Self, AuthError> {
        validate_private_path(path).map_err(|_| AuthError::Io)?;
        let mut file = open_config_file(path)?;
        let metadata = file.metadata().map_err(|_| AuthError::Io)?;
        if !metadata.is_file()
            || metadata.len() < CONFIG_FIXED_LEN as u64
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

    fn provision_with_random<R: RandomSource + ?Sized>(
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

        let mut password_salt = [0u8; SALT_LEN];
        let mut cli_salt = [0u8; SALT_LEN];
        let mut session_key = [0u8; SESSION_KEY_LEN];
        random.fill_bytes(&mut password_salt)?;
        random.fill_bytes(&mut cli_salt)?;
        random.fill_bytes(&mut session_key)?;

        let iterations = NonZeroU32::new(iterations).ok_or(AuthError::InvalidConfig)?;
        let mut password_verifier = [0u8; VERIFIER_LEN];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            iterations,
            &password_salt,
            password,
            &mut password_verifier,
        );
        let mut cli_verifier = [0u8; VERIFIER_LEN];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            iterations,
            &cli_salt,
            cli_token,
            &mut cli_verifier,
        );

        let config = Self {
            transport,
            iterations: iterations.get(),
            session_lifetime_secs,
            canonical_origin: canonical_origin.to_owned(),
            password_salt,
            password_verifier,
            cli_salt,
            cli_verifier,
            session_key,
        };
        create_new_private_file(path, &config.encode()).map_err(|_| AuthError::Io)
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
        self.verify_secret(candidate, &self.password_salt, &self.password_verifier)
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
            .max(DEFAULT_REFRESH_LIFETIME_SECS)
            .min(MAX_SESSION_LIFETIME_SECS)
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

    fn format_cookie(&self, name: &str, value: &str, max_age: u64) -> String {
        let secure = match self.transport {
            CookieTransport::LoopbackHttp => "",
            CookieTransport::Https => "; Secure",
        };
        format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}")
    }

    pub fn session_cookie(&self, token: &SessionToken) -> String {
        self.format_cookie(
            self.transport.cookie_name(),
            &token.encoded,
            self.session_lifetime_secs,
        )
    }

    pub fn clear_session_cookie(&self) -> String {
        self.format_cookie(self.transport.cookie_name(), "", 0)
    }

    pub fn refresh_cookie(&self, token: &RefreshToken) -> String {
        self.format_cookie(
            self.transport.refresh_cookie_name(),
            &token.encoded,
            self.refresh_lifetime_secs(),
        )
    }

    pub fn clear_refresh_cookie(&self) -> String {
        self.format_cookie(self.transport.refresh_cookie_name(), "", 0)
    }

    /// Parses every supplied Cookie header. At most `MAX_COOKIE_HEADER_COUNT`
    /// values and `MAX_COOKIE_HEADER_BYTES` aggregate bytes are accepted. A
    /// semicolon may be followed by SP/HTAB before the next cookie name; no
    /// whitespace is removed from names or values. Any malformed pair fails the
    /// whole request, and the target cookie must occur at most once.
    fn parse_cookie_headers_for(
        &self,
        header_values: &[&[u8]],
        target_name: &str,
        expected_len: usize,
    ) -> Result<Option<String>, AuthError> {
        if header_values.len() > MAX_COOKIE_HEADER_COUNT {
            return Err(AuthError::InvalidCookie);
        }
        let mut total_bytes = 0usize;
        for header in header_values {
            total_bytes = total_bytes
                .checked_add(header.len())
                .ok_or(AuthError::InvalidCookie)?;
            if total_bytes > MAX_COOKIE_HEADER_BYTES {
                return Err(AuthError::InvalidCookie);
            }
        }

        let mut target = None;
        for header in header_values {
            let header = std::str::from_utf8(header).map_err(|_| AuthError::InvalidCookie)?;
            if header.is_empty() {
                return Err(AuthError::InvalidCookie);
            }
            for (index, raw_pair) in header.split(';').enumerate() {
                let pair = if index == 0 {
                    raw_pair
                } else {
                    raw_pair.trim_start_matches([' ', '\t'])
                };
                let (name, value) = pair.split_once('=').ok_or(AuthError::InvalidCookie)?;
                if !is_cookie_name(name) || !value.as_bytes().iter().copied().all(is_cookie_octet) {
                    return Err(AuthError::InvalidCookie);
                }
                if name == target_name {
                    if target.is_some() || value.len() != expected_len {
                        return Err(AuthError::InvalidCookie);
                    }
                    target = Some(value.to_owned());
                }
            }
        }
        Ok(target)
    }

    pub fn parse_session_cookie_headers(
        &self,
        header_values: &[&[u8]],
    ) -> Result<Option<SessionToken>, AuthError> {
        let Some(value) = self.parse_cookie_headers_for(
            header_values,
            self.transport.cookie_name(),
            SESSION_TOKEN_ENCODED_LEN,
        )?
        else {
            return Ok(None);
        };
        SessionToken::from_cookie_value(&value)
            .map(Some)
            .map_err(|_| AuthError::InvalidCookie)
    }

    pub fn parse_refresh_cookie_headers(
        &self,
        header_values: &[&[u8]],
    ) -> Result<Option<RefreshToken>, AuthError> {
        let Some(value) = self.parse_cookie_headers_for(
            header_values,
            self.transport.refresh_cookie_name(),
            REFRESH_TOKEN_ENCODED_LEN,
        )?
        else {
            return Ok(None);
        };
        RefreshToken::from_cookie_value(&value)
            .map(Some)
            .map_err(|_| AuthError::InvalidCookie)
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

    fn parse(bytes: &[u8]) -> Result<Self, AuthError> {
        if !(CONFIG_FIXED_LEN..=MAX_CONFIG_BYTES).contains(&bytes.len())
            || bytes.get(..CONFIG_MAGIC.len()) != Some(CONFIG_MAGIC)
        {
            return Err(AuthError::InvalidConfig);
        }
        let mut cursor = CONFIG_MAGIC.len();
        let version = take_u8(bytes, &mut cursor)?;
        if version != CONFIG_VERSION {
            return Err(AuthError::InvalidConfig);
        }
        let transport = CookieTransport::decode(take_u8(bytes, &mut cursor)?)?;
        let iterations = take_u32(bytes, &mut cursor)?;
        let session_lifetime_secs = take_u64(bytes, &mut cursor)?;
        validate_ranges(iterations, session_lifetime_secs)?;
        let origin_len = take_u16(bytes, &mut cursor)? as usize;
        if origin_len > MAX_ORIGIN_BYTES {
            return Err(AuthError::InvalidConfig);
        }
        let origin_end = cursor
            .checked_add(origin_len)
            .ok_or(AuthError::InvalidConfig)?;
        let canonical_origin = std::str::from_utf8(
            bytes
                .get(cursor..origin_end)
                .ok_or(AuthError::InvalidConfig)?,
        )
        .map_err(|_| AuthError::InvalidConfig)?
        .to_owned();
        cursor = origin_end;
        validate_origin(transport, &canonical_origin)?;
        let password_salt = take_array(bytes, &mut cursor)?;
        let password_verifier = take_array(bytes, &mut cursor)?;
        let cli_salt = take_array(bytes, &mut cursor)?;
        let cli_verifier = take_array(bytes, &mut cursor)?;
        let session_key = take_array(bytes, &mut cursor)?;
        if cursor != bytes.len() {
            return Err(AuthError::InvalidConfig);
        }
        Ok(Self {
            transport,
            iterations,
            session_lifetime_secs,
            canonical_origin,
            password_salt,
            password_verifier,
            cli_salt,
            cli_verifier,
            session_key,
        })
    }

    fn encode(&self) -> Vec<u8> {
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
    fn encode_for_test(&self) -> Vec<u8> {
        self.encode()
    }
}

#[cfg(unix)]
fn open_config_file(path: &Path) -> Result<File, AuthError> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| AuthError::Io)
}

#[cfg(not(unix))]
fn open_config_file(path: &Path) -> Result<File, AuthError> {
    OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(|_| AuthError::Io)
}

trait RandomSource {
    fn fill_bytes(&self, destination: &mut [u8]) -> Result<(), AuthError>;
}

impl<T: SecureRandom + ?Sized> RandomSource for T {
    fn fill_bytes(&self, destination: &mut [u8]) -> Result<(), AuthError> {
        self.fill(destination)
            .map_err(|_| AuthError::RandomGenerationFailed)
    }
}

fn validate_secret(secret: &[u8]) -> Result<(), AuthError> {
    if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
        return Err(AuthError::InvalidSecret);
    }
    Ok(())
}

fn validate_origin(transport: CookieTransport, origin: &str) -> Result<(), AuthError> {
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
        CookieTransport::LoopbackHttp => {
            if parsed.scheme() != "http" {
                return Err(AuthError::InvalidConfig);
            }
            let loopback = match parsed.host() {
                Some(url::Host::Ipv4(address)) => address.is_loopback(),
                Some(url::Host::Ipv6(address)) => address.is_loopback(),
                Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
                None => false,
            };
            if !loopback {
                return Err(AuthError::InvalidConfig);
            }
        }
        CookieTransport::Https if parsed.scheme() != "https" => {
            return Err(AuthError::InvalidConfig);
        }
        CookieTransport::Https => {}
    }
    Ok(())
}

fn validate_ranges(iterations: u32, lifetime_secs: u64) -> Result<(), AuthError> {
    if !(MIN_PBKDF2_ITERATIONS..=MAX_PBKDF2_ITERATIONS).contains(&iterations)
        || !(MIN_SESSION_LIFETIME_SECS..=MAX_SESSION_LIFETIME_SECS).contains(&lifetime_secs)
    {
        return Err(AuthError::InvalidConfig);
    }
    Ok(())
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
    encoded: String,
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
    key: [u8; SESSION_KEY_LEN],
    lifetime_secs: u64,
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

    fn issue_with_random<R: RandomSource>(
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

#[derive(Clone, PartialEq, Eq)]
pub struct RefreshToken {
    encoded: String,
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
    key: [u8; SESSION_KEY_LEN],
    lifetime_secs: u64,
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

    fn issue_with_random<R: RandomSource>(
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

fn is_cookie_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

fn is_cookie_octet(byte: u8) -> bool {
    matches!(byte, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

fn hex_decode(encoded: &str) -> Result<Vec<u8>, AuthError> {
    if encoded.is_empty() || encoded.len() % 2 != 0 {
        return Err(AuthError::InvalidSession);
    }
    let mut decoded = Vec::with_capacity(encoded.len() / 2);
    for pair in encoded.as_bytes().chunks_exact(2) {
        let high = decode_nibble(pair[0]).ok_or(AuthError::InvalidSession)?;
        let low = decode_nibble(pair[1]).ok_or(AuthError::InvalidSession)?;
        decoded.push((high << 4) | low);
    }
    Ok(decoded)
}

fn decode_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn take_u8(bytes: &[u8], cursor: &mut usize) -> Result<u8, AuthError> {
    let value = *bytes.get(*cursor).ok_or(AuthError::InvalidConfig)?;
    *cursor += 1;
    Ok(value)
}

fn take_u16(bytes: &[u8], cursor: &mut usize) -> Result<u16, AuthError> {
    Ok(u16::from_be_bytes(take_array(bytes, cursor)?))
}

fn take_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32, AuthError> {
    Ok(u32::from_be_bytes(take_array(bytes, cursor)?))
}

fn take_u64(bytes: &[u8], cursor: &mut usize) -> Result<u64, AuthError> {
    Ok(u64::from_be_bytes(take_array(bytes, cursor)?))
}

fn take_array<const N: usize>(bytes: &[u8], cursor: &mut usize) -> Result<[u8; N], AuthError> {
    let end = cursor.checked_add(N).ok_or(AuthError::InvalidConfig)?;
    let value = bytes
        .get(*cursor..end)
        .ok_or(AuthError::InvalidConfig)?
        .try_into()
        .map_err(|_| AuthError::InvalidConfig)?;
    *cursor = end;
    Ok(value)
}

fn put(destination: &mut [u8], cursor: &mut usize, value: &[u8]) {
    let end = *cursor + value.len();
    destination[*cursor..end].copy_from_slice(value);
    *cursor = end;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };

    struct DeterministicRandom(AtomicU64);

    impl DeterministicRandom {
        fn new(seed: u64) -> Self {
            Self(AtomicU64::new(seed))
        }
    }

    impl RandomSource for DeterministicRandom {
        fn fill_bytes(&self, destination: &mut [u8]) -> Result<(), AuthError> {
            let start = self
                .0
                .fetch_add(destination.len() as u64, Ordering::Relaxed);
            for (offset, byte) in destination.iter_mut().enumerate() {
                *byte = start.wrapping_add(offset as u64) as u8;
            }
            Ok(())
        }
    }

    fn test_path(name: &str) -> std::path::PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "routrix-auth-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ))
    }

    fn provisioned(mode: CookieTransport) -> AuthConfig {
        provisioned_with_origin(mode, default_origin(mode))
    }

    fn default_origin(mode: CookieTransport) -> &'static str {
        match mode {
            CookieTransport::LoopbackHttp => "http://localhost:8080",
            CookieTransport::Https => "https://localhost:8443",
        }
    }

    fn provisioned_with_origin(mode: CookieTransport, origin: &str) -> AuthConfig {
        let path = test_path("config");
        AuthConfig::provision_with_random(
            &path,
            b"synthetic password",
            b"synthetic cli token",
            mode,
            origin,
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(1),
        )
        .unwrap();
        let config = AuthConfig::load(&path).unwrap();
        fs::remove_file(path).unwrap();
        config
    }

    #[test]
    fn config_provision_load_roundtrip_and_verifiers() {
        let config = provisioned(CookieTransport::LoopbackHttp);
        assert_eq!(config.cookie_transport(), CookieTransport::LoopbackHttp);
        assert_eq!(config.session_lifetime_secs(), MIN_SESSION_LIFETIME_SECS);
        assert_eq!(
            config.canonical_origin(),
            default_origin(CookieTransport::LoopbackHttp)
        );
        assert!(config.verify_password(b"synthetic password").is_ok());
        assert!(config.verify_password(b"wrong password").is_err());
        assert!(config.verify_cli_token(b"synthetic cli token").is_ok());
        assert!(config.verify_cli_token(b"wrong cli token").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn provisioned_config_has_0600_mode() {
        use std::os::unix::fs::PermissionsExt;
        let path = test_path("mode");
        AuthConfig::provision_with_random(
            &path,
            b"synthetic password",
            b"synthetic cli token",
            CookieTransport::Https,
            default_origin(CookieTransport::Https),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(2),
        )
        .unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn provisioned_file_contains_no_plaintext_inputs() {
        let path = test_path("plaintext");
        let password = b"synthetic-password-marker";
        let cli = b"synthetic-cli-marker";
        AuthConfig::provision_with_random(
            &path,
            password,
            cli,
            CookieTransport::LoopbackHttp,
            default_origin(CookieTransport::LoopbackHttp),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(3),
        )
        .unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(!bytes.windows(password.len()).any(|part| part == password));
        assert!(!bytes.windows(cli.len()).any(|part| part == cli));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn config_rejects_malformed_truncated_trailing_unknown_and_out_of_range() {
        let path = test_path("mutations");
        AuthConfig::provision_with_random(
            &path,
            b"synthetic password",
            b"synthetic cli token",
            CookieTransport::LoopbackHttp,
            default_origin(CookieTransport::LoopbackHttp),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(4),
        )
        .unwrap();
        let valid = fs::read(&path).unwrap();

        let mut cases = vec![Vec::new(), valid[..valid.len() - 1].to_vec()];
        let mut trailing = valid.clone();
        trailing.push(0);
        cases.push(trailing);
        let mut bad_magic = valid.clone();
        bad_magic[0] ^= 1;
        cases.push(bad_magic);
        let mut bad_version = valid.clone();
        bad_version[8] = 2;
        cases.push(bad_version);
        let mut bad_mode = valid.clone();
        bad_mode[9] = 9;
        cases.push(bad_mode);
        let mut weak_iterations = valid.clone();
        weak_iterations[10..14].copy_from_slice(&(MIN_PBKDF2_ITERATIONS - 1).to_be_bytes());
        cases.push(weak_iterations);
        let mut high_iterations = valid.clone();
        high_iterations[10..14].copy_from_slice(&(MAX_PBKDF2_ITERATIONS + 1).to_be_bytes());
        cases.push(high_iterations);
        let mut short_lifetime = valid.clone();
        short_lifetime[14..22].copy_from_slice(&(MIN_SESSION_LIFETIME_SECS - 1).to_be_bytes());
        cases.push(short_lifetime);
        let mut long_lifetime = valid.clone();
        long_lifetime[14..22].copy_from_slice(&(MAX_SESSION_LIFETIME_SECS + 1).to_be_bytes());
        cases.push(long_lifetime);

        for bytes in cases {
            fs::write(&path, bytes).unwrap();
            assert!(AuthConfig::load(&path).is_err());
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn config_parser_rejects_wrong_length_fields() {
        let config = provisioned(CookieTransport::Https);
        let encoded = config.encode_for_test();
        for length in [encoded.len() - 1, encoded.len() + 1] {
            let mut candidate = encoded.clone();
            candidate.resize(length, 0);
            assert!(AuthConfig::parse(&candidate).is_err());
        }
    }

    #[test]
    fn config_loader_rejects_oversized_file() {
        let path = test_path("oversized-file");
        fs::write(&path, vec![0u8; MAX_CONFIG_BYTES + 1]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(AuthConfig::load(&path).is_err());
        fs::remove_file(path).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn config_loader_rejects_symlink_and_insecure_permissions() {
        use std::os::unix::{fs::PermissionsExt, fs::symlink};

        let real = test_path("real-config");
        AuthConfig::provision_with_random(
            &real,
            b"synthetic password",
            b"synthetic cli token",
            CookieTransport::Https,
            default_origin(CookieTransport::Https),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(6),
        )
        .unwrap();
        let link = test_path("config-link");
        symlink(&real, &link).unwrap();
        assert!(AuthConfig::load(&link).is_err());

        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(AuthConfig::load(&real).is_err());
        fs::set_permissions(&real, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(AuthConfig::load(&real).is_err());

        fs::remove_file(link).unwrap();
        fs::remove_file(real).unwrap();
    }

    #[test]
    fn config_rejects_malformed_mismatched_and_oversized_origins() {
        for (mode, origin) in [
            (CookieTransport::LoopbackHttp, "https://localhost:8080"),
            (CookieTransport::LoopbackHttp, "http://example.com"),
            (CookieTransport::LoopbackHttp, "http://localhost/path"),
            (CookieTransport::LoopbackHttp, "http://user@localhost"),
            (CookieTransport::LoopbackHttp, "http://localhost?query"),
            (CookieTransport::LoopbackHttp, "http://localhost#fragment"),
            (CookieTransport::Https, "http://localhost:8443"),
            (CookieTransport::Https, "https://example.com/path"),
            (CookieTransport::Https, "not-an-origin"),
        ] {
            assert!(validate_origin(mode, origin).is_err(), "accepted {origin}");
        }
        let oversized = format!("https://{}.example", "a".repeat(MAX_ORIGIN_BYTES));
        assert!(validate_origin(CookieTransport::Https, &oversized).is_err());
        assert!(validate_origin(CookieTransport::LoopbackHttp, "http://[::1]:8080").is_ok());
        assert!(validate_origin(CookieTransport::Https, "https://example.com").is_ok());

        let mut mismatched = provisioned(CookieTransport::LoopbackHttp).encode_for_test();
        mismatched[9] = CookieTransport::Https.encode();
        assert!(AuthConfig::parse(&mismatched).is_err());
        let origin_len = u16::from_be_bytes(mismatched[22..24].try_into().unwrap()) as usize;
        mismatched[22..24].copy_from_slice(&((origin_len + 1) as u16).to_be_bytes());
        assert!(AuthConfig::parse(&mismatched).is_err());
    }

    #[test]
    fn provisioning_rejects_empty_and_oversized_secrets() {
        let path = test_path("secret-size");
        let rng = DeterministicRandom::new(5);
        for (password, cli) in [
            (&[][..], &b"valid"[..]),
            (&b"valid"[..], &[][..]),
            (&vec![b'x'; MAX_SECRET_BYTES + 1][..], &b"valid"[..]),
            (&b"valid"[..], &vec![b'x'; MAX_SECRET_BYTES + 1][..]),
        ] {
            assert!(
                AuthConfig::provision_with_random(
                    &path,
                    password,
                    cli,
                    CookieTransport::LoopbackHttp,
                    default_origin(CookieTransport::LoopbackHttp),
                    MIN_PBKDF2_ITERATIONS,
                    MIN_SESSION_LIFETIME_SECS,
                    &rng,
                )
                .is_err()
            );
            assert!(!path.exists());
        }
    }

    #[test]
    fn debug_and_errors_do_not_expose_secret_material() {
        let config = provisioned(CookieTransport::Https);
        let debug = format!("{config:?}");
        assert!(!debug.contains("synthetic password"));
        assert!(!debug.contains("synthetic cli token"));
        assert!(!debug.contains(config.canonical_origin()));
        assert!(debug.contains("REDACTED"));

        let error = config.verify_password(b"error-secret-marker").unwrap_err();
        let rendered = format!("{error:?} {error}");
        assert!(!rendered.contains("error-secret-marker"));
    }

    #[test]
    fn sessions_are_distinct_and_round_trip() {
        let config = provisioned(CookieTransport::LoopbackHttp);
        let codec = config.session_codec();
        let rng = DeterministicRandom::new(10);
        let first = codec.issue_with_random(1_000, &rng).unwrap();
        let second = codec.issue_with_random(1_000, &rng).unwrap();
        assert!(first != second, "issued sessions must be distinct");
        let first_claims = codec.verify(&first, 1_000).unwrap();
        let second_claims = codec.verify(&second, 1_000).unwrap();
        assert!(
            first_claims.id() != second_claims.id(),
            "session identifiers must be distinct"
        );
        assert_eq!(first_claims.issued_at(), 1_000);
        assert_eq!(first_claims.expires_at(), 1_000 + MIN_SESSION_LIFETIME_SECS);
        assert!(
            first_claims.csrf_binding() != second_claims.csrf_binding(),
            "CSRF bindings must be distinct"
        );
    }

    #[test]
    fn session_expiry_boundary_future_issue_and_overflow_fail_closed() {
        let config = provisioned(CookieTransport::LoopbackHttp);
        let codec = config.session_codec();
        let token = codec
            .issue_with_random(1_000, &DeterministicRandom::new(20))
            .unwrap();
        assert!(codec.verify(&token, 999).is_err());
        assert!(
            codec
                .issue_with_random(0, &DeterministicRandom::new(19))
                .is_err()
        );
        assert!(
            codec
                .verify(&token, 1_000 + MIN_SESSION_LIFETIME_SECS - 1)
                .is_ok()
        );
        assert!(
            codec
                .verify(&token, 1_000 + MIN_SESSION_LIFETIME_SECS)
                .is_err()
        );
        assert!(
            codec
                .issue_with_random(u64::MAX, &DeterministicRandom::new(21))
                .is_err()
        );
    }

    #[test]
    fn session_rejects_tamper_wrong_key_malformed_hex_and_unknown_version() {
        let config = provisioned(CookieTransport::Https);
        let token = config
            .session_codec()
            .issue_with_random(2_000, &DeterministicRandom::new(30))
            .unwrap();

        let mut tampered = token.encoded.clone().into_bytes();
        let last = tampered.len() - 1;
        tampered[last] = if tampered[last] == b'a' { b'b' } else { b'a' };
        let tampered =
            SessionToken::from_cookie_value(std::str::from_utf8(&tampered).unwrap()).unwrap();
        assert!(config.session_codec().verify(&tampered, 2_000).is_err());

        let other_path = test_path("rotated-config");
        AuthConfig::provision_with_random(
            &other_path,
            b"synthetic password",
            b"synthetic cli token",
            CookieTransport::Https,
            default_origin(CookieTransport::Https),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(99),
        )
        .unwrap();
        let other = AuthConfig::load(&other_path).unwrap();
        fs::remove_file(other_path).unwrap();
        assert!(other.session_codec().verify(&token, 2_000).is_err());
        for malformed in ["", "0", "gg", "00"] {
            assert!(SessionToken::from_cookie_value(malformed).is_err());
        }

        let mut unknown = hex_decode(&token.encoded).unwrap();
        unknown[0] = 2;
        let tag_start = unknown.len() - SESSION_TAG_LEN;
        let tag = ring::hmac::sign(
            &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &config.session_key),
            &unknown[..tag_start],
        );
        unknown[tag_start..].copy_from_slice(tag.as_ref());
        let unknown = SessionToken {
            encoded: hex_encode(&unknown),
        };
        assert!(config.session_codec().verify(&unknown, 2_000).is_err());
    }

    #[test]
    fn cookie_flags_are_exact_for_each_transport_and_clear_form() {
        let loopback = provisioned(CookieTransport::LoopbackHttp);
        let token = loopback
            .session_codec()
            .issue_with_random(3_000, &DeterministicRandom::new(40))
            .unwrap();
        let cookie = loopback.session_cookie(&token);
        assert!(
            cookie.starts_with("routrix_session="),
            "loopback cookie must use the expected name"
        );
        assert!(
            cookie.ends_with(&format!(
                "; Path=/; HttpOnly; SameSite=Lax; Max-Age={MIN_SESSION_LIFETIME_SECS}"
            )),
            "loopback cookie attributes must be exact"
        );
        assert!(
            !cookie.contains("; Secure"),
            "loopback cookie must not be Secure"
        );
        let clear = loopback.clear_session_cookie();
        assert!(
            clear == "routrix_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0",
            "loopback clear-cookie attributes must be exact"
        );

        let https = provisioned(CookieTransport::Https);
        let token = https
            .session_codec()
            .issue_with_random(3_000, &DeterministicRandom::new(41))
            .unwrap();
        let cookie = https.session_cookie(&token);
        assert!(
            cookie.starts_with("__Host-routrix_session="),
            "HTTPS cookie must use the expected host-only name"
        );
        assert!(
            cookie.ends_with(&format!(
                "; Path=/; HttpOnly; SameSite=Lax; Max-Age={MIN_SESSION_LIFETIME_SECS}; Secure"
            )),
            "HTTPS cookie attributes must be exact"
        );
        let clear = https.clear_session_cookie();
        assert!(
            clear == "__Host-routrix_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure",
            "HTTPS clear-cookie attributes must be exact"
        );
    }

    #[test]
    fn cookie_parser_reads_all_headers_and_rejects_duplicate_or_malformed_values() {
        let config = provisioned(CookieTransport::LoopbackHttp);
        let token = config
            .session_codec()
            .issue_with_random(4_000, &DeterministicRandom::new(50))
            .unwrap();
        let target = format!("routrix_session={}", token.encoded);
        let parsed = config
            .parse_session_cookie_headers(&[b"other=ok", target.as_bytes()])
            .unwrap()
            .unwrap();
        assert!(parsed == token, "valid session cookie must round-trip");

        let duplicate = format!("{target}; routrix_session={}", token.encoded);
        assert!(
            config
                .parse_session_cookie_headers(&[duplicate.as_bytes()])
                .is_err()
        );
        for malformed in [
            &b"missing-equals"[..],
            &b"bad name=value"[..],
            &b"other=has space"[..],
            &b"other=has,comma"[..],
            &b"other=control\x01"[..],
            &b"other=value "[..],
            &b"other=value\t"[..],
            &[0xff][..],
        ] {
            assert!(config.parse_session_cookie_headers(&[malformed]).is_err());
        }
        let trailing_target_space = format!("{target} ");
        let trailing_target_tab = format!("{target}\t");
        assert!(
            config
                .parse_session_cookie_headers(&[trailing_target_space.as_bytes()])
                .is_err()
        );
        assert!(
            config
                .parse_session_cookie_headers(&[trailing_target_tab.as_bytes()])
                .is_err()
        );
        let separated = format!("other=ok; \t{target}");
        assert!(
            config
                .parse_session_cookie_headers(&[separated.as_bytes()])
                .unwrap()
                == Some(token),
            "valid separated session cookie must round-trip"
        );
    }

    #[test]
    fn cookie_parser_rejects_bounded_input_violations_before_token_decode() {
        let config = provisioned(CookieTransport::LoopbackHttp);
        let oversized_target = format!(
            "routrix_session={}",
            "a".repeat(SESSION_TOKEN_ENCODED_LEN + 1)
        );
        assert!(
            config
                .parse_session_cookie_headers(&[oversized_target.as_bytes()])
                .is_err()
        );

        let oversized_unrelated = vec![b'a'; MAX_COOKIE_HEADER_BYTES + 1];
        assert!(
            config
                .parse_session_cookie_headers(&[&oversized_unrelated])
                .is_err()
        );

        let headers = vec![&b"a=b"[..]; MAX_COOKIE_HEADER_COUNT + 1];
        assert!(config.parse_session_cookie_headers(&headers).is_err());
    }

    #[test]
    fn provisioning_rejects_existing_destination_without_changing_it() {
        let path = test_path("existing-destination");
        fs::write(&path, b"existing-marker").unwrap();
        assert!(
            AuthConfig::provision_with_random(
                &path,
                b"synthetic password",
                b"synthetic cli token",
                CookieTransport::LoopbackHttp,
                default_origin(CookieTransport::LoopbackHttp),
                MIN_PBKDF2_ITERATIONS,
                MIN_SESSION_LIFETIME_SECS,
                &DeterministicRandom::new(60),
            )
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), b"existing-marker");
        fs::remove_file(path).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn config_paths_reject_intermediate_symlink_and_traversal() {
        use std::os::unix::fs::symlink;

        let root = test_path("path-root");
        let real = root.join("real");
        fs::create_dir_all(&real).unwrap();
        let config_path = real.join("auth.bin");
        AuthConfig::provision_with_random(
            &config_path,
            b"synthetic password",
            b"synthetic cli token",
            CookieTransport::Https,
            default_origin(CookieTransport::Https),
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &DeterministicRandom::new(61),
        )
        .unwrap();
        let linked = root.join("linked");
        symlink(&real, &linked).unwrap();
        assert!(AuthConfig::load(&linked.join("auth.bin")).is_err());
        assert!(
            AuthConfig::provision_with_random(
                &linked.join("new.bin"),
                b"synthetic password",
                b"synthetic cli token",
                CookieTransport::Https,
                default_origin(CookieTransport::Https),
                MIN_PBKDF2_ITERATIONS,
                MIN_SESSION_LIFETIME_SECS,
                &DeterministicRandom::new(62),
            )
            .is_err()
        );
        assert!(AuthConfig::load(&real.join("..").join("real").join("auth.bin")).is_err());
        assert!(
            AuthConfig::provision_with_random(
                &real.join("..").join("real").join("new.bin"),
                b"synthetic password",
                b"synthetic cli token",
                CookieTransport::Https,
                default_origin(CookieTransport::Https),
                MIN_PBKDF2_ITERATIONS,
                MIN_SESSION_LIFETIME_SECS,
                &DeterministicRandom::new(63),
            )
            .is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refresh_tokens_round_trip_domain_separate_and_enforce_expiry_and_flags() {
        let loopback = provisioned(CookieTransport::LoopbackHttp);
        let refresh = loopback
            .refresh_codec()
            .issue_with_random(5_000, None, &DeterministicRandom::new(70))
            .unwrap();
        let claims = loopback.refresh_codec().verify(&refresh, 5_000).unwrap();
        assert_eq!(claims.issued_at(), 5_000);
        assert_eq!(
            claims.expires_at(),
            5_000 + loopback.refresh_lifetime_secs()
        );

        let rotated = loopback
            .refresh_codec()
            .issue_with_random(
                5_010,
                Some(claims.family_id()),
                &DeterministicRandom::new(71),
            )
            .unwrap();
        let rotated_claims = loopback.refresh_codec().verify(&rotated, 5_010).unwrap();
        assert_eq!(rotated_claims.family_id(), claims.family_id());
        assert_ne!(rotated_claims.id(), claims.id());

        assert!(
            loopback
                .refresh_codec()
                .verify(&refresh, 5_000 + loopback.refresh_lifetime_secs() - 1)
                .is_ok()
        );
        assert!(
            loopback
                .refresh_codec()
                .verify(&refresh, 5_000 + loopback.refresh_lifetime_secs())
                .is_err()
        );
        assert!(loopback.refresh_codec().verify(&refresh, 4_999).is_err());

        // Session tokens cannot parse/verify as refresh tokens and vice versa.
        assert!(
            RefreshToken::from_cookie_value(
                &loopback
                    .session_codec()
                    .issue_with_random(5_000, &DeterministicRandom::new(72))
                    .unwrap()
                    .encoded
            )
            .is_err()
        );
        assert!(SessionToken::from_cookie_value(&refresh.encoded).is_err());

        let cookie = loopback.refresh_cookie(&refresh);
        assert!(cookie.starts_with("routrix_refresh="));
        assert!(cookie.ends_with(&format!(
            "; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
            loopback.refresh_lifetime_secs()
        )));
        assert!(!cookie.contains("; Secure"));
        assert_eq!(
            loopback.clear_refresh_cookie(),
            "routrix_refresh=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
        );

        let parsed = loopback
            .parse_refresh_cookie_headers(&[
                format!("routrix_refresh={}", refresh.encoded).as_bytes()
            ])
            .unwrap()
            .unwrap();
        assert!(parsed == refresh);

        let https = provisioned(CookieTransport::Https);
        let https_refresh = https
            .refresh_codec()
            .issue_with_random(5_000, None, &DeterministicRandom::new(73))
            .unwrap();
        let https_cookie = https.refresh_cookie(&https_refresh);
        assert!(https_cookie.starts_with("__Host-routrix_refresh="));
        assert!(https_cookie.ends_with("; Secure"));
        assert_eq!(
            https.clear_refresh_cookie(),
            "__Host-routrix_refresh=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
        );
    }
}
