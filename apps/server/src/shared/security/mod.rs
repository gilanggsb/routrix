//! Shared security primitives: redaction, AEAD secret envelopes, SSRF policy,
//! and symlink-safe private filesystem helpers.

mod bundle;
mod fs_private;
mod redaction;
mod ssrf;
#[cfg(test)]
mod tests;

use std::fmt;

pub const REDACTED: &str = "[REDACTED]";
pub const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecurityError {
    InvalidInput,
    InvalidToken,
    InvalidKey,
    AuthenticationFailed,
    UnsafeUrl,
    Io,
}

impl fmt::Display for SecurityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidInput => "invalid security input",
            Self::InvalidToken => "invalid CLI token",
            Self::InvalidKey => "invalid secret key",
            Self::AuthenticationFailed => "secret authentication failed",
            Self::UnsafeUrl => "unsafe URL",
            Self::Io => "secure file operation failed",
        })
    }
}

impl std::error::Error for SecurityError {}

pub use bundle::{
    BUNDLE_FORMAT_V2, MAX_PASSPHRASE_BYTES, MIN_PASSPHRASE_CHARS, is_bundle_v2,
    passphrase_is_acceptable, unwrap_bundle, wrap_bundle,
};
pub use fs_private::{
    create_new_private_file, create_private_dir, open_private_file_readonly, replace_private_file,
    set_file_mode, validate_private_path, verify_existing_private_file, write_private_file,
};
pub use redaction::{
    CliTokenVerifier, Redactor, SecretEnvelope, scrub_inline_error_secrets,
    scrub_inline_secrets_in_value, zeroize_bytes,
};
pub use ssrf::{
    AllowedUrl, Resolver, is_non_public_ip, parse_and_validate_url_base, validate_redirect_chain,
    validate_url_for_save, validate_url_for_use, validate_url_literal,
};
