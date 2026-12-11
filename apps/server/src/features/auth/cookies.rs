use super::{
    AuthConfig, AuthError, CookieTransport, MAX_COOKIE_HEADER_BYTES, MAX_COOKIE_HEADER_COUNT,
    RefreshToken, SessionToken, refresh::REFRESH_TOKEN_ENCODED_LEN,
    session::SESSION_TOKEN_ENCODED_LEN,
};

impl AuthConfig {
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

    /// Parses every supplied Cookie header, enforcing bounded header count/bytes
    /// and rejecting any malformed pair or duplicate target cookie.
    fn parse_cookie_headers_for(
        &self,
        header_values: &[&[u8]],
        target_name: &str,
        expected_len: usize,
    ) -> Result<Option<String>, AuthError> {
        validate_cookie_bounds(header_values)?;
        let mut target = None;
        for header in header_values {
            let text = std::str::from_utf8(header).map_err(|_| AuthError::InvalidCookie)?;
            if text.is_empty() {
                return Err(AuthError::InvalidCookie);
            }
            extract_target_from_header(text, target_name, expected_len, &mut target)?;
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
}

fn validate_cookie_bounds(header_values: &[&[u8]]) -> Result<(), AuthError> {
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
    Ok(())
}

fn extract_target_from_header(
    header: &str,
    target_name: &str,
    expected_len: usize,
    target: &mut Option<String>,
) -> Result<(), AuthError> {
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
            *target = Some(value.to_owned());
        }
    }
    Ok(())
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
