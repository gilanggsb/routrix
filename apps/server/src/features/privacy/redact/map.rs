use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

use super::super::known::SecretString;

/// Captures: 1 = type, 2 = number. The optional `_dddd` is the visible last 4 digits.
pub(super) fn placeholder_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"<RTX_([A-Z]+)_([0-9]+)(?:_[0-9]{4})?>")
            .expect("static placeholder pattern must compile")
    })
}

/// Original values by placeholder. Values are zeroized when the map is dropped.
#[derive(Default)]
pub struct RedactionMap {
    pub(super) values: HashMap<String, SecretString>,
    /// How many spans in the request were replaced (a repeated value counts each time).
    pub(super) redacted: u32,
}

impl std::fmt::Debug for RedactionMap {
    // Never print values.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedactionMap")
            .field("placeholders", &self.values.len())
            .field("redacted", &self.redacted)
            .finish()
    }
}

/// Result of putting values back into a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub text: String,
    /// Placeholders replaced by their value.
    pub restored: u32,
    /// Placeholder-shaped text that is not in this request's map. It is left as is.
    pub unresolved: u32,
}

impl RedactionMap {
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Number of replaced spans in the request.
    pub fn redacted_count(&self) -> u32 {
        self.redacted
    }

    /// Restores into plain text: the raw value is inserted.
    pub fn restore_text(&self, text: &str) -> Restored {
        self.restore_with(text, placeholder_regex(), |value| value.to_owned())
    }

    /// Restores into the inside of a JSON string literal (no surrounding quotes), such as
    /// a tool call `arguments` text: the value is JSON-escaped when inserted. A placeholder
    /// whose `<` or `>` is written as `\u003c` / `\u003e` (some providers escape HTML
    /// characters) is restored too.
    pub fn restore_json_text(&self, text: &str) -> Restored {
        self.restore_with(text, json_placeholder_regex(), json_escape)
    }

    fn restore_with(&self, text: &str, regex: &Regex, render: impl Fn(&str) -> String) -> Restored {
        let mut out = String::with_capacity(text.len());
        let (mut restored, mut unresolved) = (0u32, 0u32);
        let mut cursor = 0usize;
        // One pass over the original text: an inserted value is never scanned again.
        for found in regex.find_iter(text) {
            out.push_str(&text[cursor..found.start()]);
            cursor = found.end();
            if starts_with_escaped_backslash(text, found.start()) {
                // `\\u003c...`: the backslash is itself escaped, so this is literal text.
                out.push_str(found.as_str());
                continue;
            }
            match self
                .values
                .get(canonical_placeholder(found.as_str()).as_ref())
            {
                Some(value) => {
                    out.push_str(&render(&value.0));
                    restored += 1;
                }
                None => {
                    out.push_str(found.as_str());
                    unresolved += 1;
                }
            }
        }
        out.push_str(&text[cursor..]);
        Restored {
            text: out,
            restored,
            unresolved,
        }
    }
}

/// Placeholders inside JSON text: `<` and `>` may be written as `\u003c` / `\u003e`
/// (any hex case, mixed with the plain character).
fn json_placeholder_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?:<|\\u003[cC])RTX_([A-Z]+)_([0-9]+)(?:_[0-9]{4})?(?:>|\\u003[eE])")
            .expect("static json placeholder pattern must compile")
    })
}

/// The map key of a matched placeholder: plain `<` and `>`.
fn canonical_placeholder(found: &str) -> std::borrow::Cow<'_, str> {
    if !found.contains('\\') {
        return std::borrow::Cow::Borrowed(found);
    }
    let lowered = found.replace("\\u003c", "<").replace("\\u003C", "<");
    std::borrow::Cow::Owned(lowered.replace("\\u003e", ">").replace("\\u003E", ">"))
}

/// True when the match begins with a `\` that an odd number of backslashes before it makes
/// part of an escaped backslash (`\\` + `u003c`), not the start of a `\u` escape.
fn starts_with_escaped_backslash(text: &str, start: usize) -> bool {
    if !text[start..].starts_with('\\') {
        return false;
    }
    let before = text.as_bytes()[..start]
        .iter()
        .rev()
        .take_while(|byte| **byte == b'\\')
        .count();
    before % 2 == 1
}

fn json_escape(value: &str) -> String {
    let quoted = serde_json::to_string(value).unwrap_or_default();
    quoted
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or_default()
        .to_owned()
}
