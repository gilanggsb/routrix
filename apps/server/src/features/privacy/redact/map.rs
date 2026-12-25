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
        self.restore_in_context(text, false, false)
    }

    /// Restores into the inside of a JSON string literal (no surrounding quotes), such as
    /// a tool call `arguments` text: the value is JSON-escaped when inserted. A placeholder
    /// whose `<` or `>` is written as `\u003c` / `\u003e` (some providers escape HTML
    /// characters) is restored too.
    pub fn restore_json_text(&self, text: &str) -> Restored {
        self.restore_in_context(text, true, false)
    }

    /// Restores one piece of a longer text. `after_word` tells that the text before this
    /// piece ended with a word character, so a bracket-less placeholder at its very start is
    /// part of a longer word and is left alone. Used by the stream, which sees pieces.
    pub(in super::super) fn restore_in_context(
        &self,
        text: &str,
        json_text: bool,
        after_word: bool,
    ) -> Restored {
        if json_text {
            self.restore_with(
                text,
                json_placeholder_regex(),
                json_escape,
                after_word,
                true,
            )
        } else {
            self.restore_with(
                text,
                loose_placeholder_regex(),
                str::to_owned,
                after_word,
                false,
            )
        }
    }

    fn restore_with(
        &self,
        text: &str,
        regex: &Regex,
        render: impl Fn(&str) -> String,
        after_word: bool,
        json_text: bool,
    ) -> Restored {
        let mut out = String::with_capacity(text.len());
        let (mut restored, mut unresolved) = (0u32, 0u32);
        let mut cursor = 0usize;
        // One pass over the original text: an inserted value is never scanned again.
        for found in regex.find_iter(text) {
            out.push_str(&text[cursor..found.start()]);
            cursor = found.end();
            let matched = found.as_str();
            let bare = is_bare(matched);
            let literal = starts_with_escaped_backslash(text, found.start())
                || (after_word && found.start() == 0 && bare)
                || (json_text && bare && glued_to_word(text, found.start()));
            if literal {
                // `\\u003c...`: the backslash is itself escaped, so this is literal text.
                // Or a bare placeholder glued to the word before it.
                out.push_str(matched);
                continue;
            }
            let key = loose_key(matched);
            match self.values.get(&key) {
                Some(value) => {
                    out.push_str(&render(&value.0));
                    restored += 1;
                }
                None => {
                    out.push_str(matched);
                    // Only the exact form is counted: a loose look-alike is just text.
                    if canonical_placeholder(matched) == key {
                        unresolved += 1;
                    }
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

/// `RTX_<TYPE>_<n>[_dddd]` in any case, without brackets.
const LOOSE_BODY: &str = r"(?i-u:RTX_[A-Z]+)_[0-9]+(?:_[0-9]{4})?";

/// Plain text, exact or loose: `<RTX_EMAIL_1>`, `<rtx_email_1>`, `< RTX_EMAIL_1 >` (up to two
/// blanks inside the brackets) or `RTX_EMAIL_1` with no brackets. Brackets come in pairs. A
/// bracket-less form needs a word boundary on both sides. Only ids in the map are restored.
fn loose_placeholder_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"<[ \t]{{0,2}}{LOOSE_BODY}[ \t]{{0,2}}>|\b{LOOSE_BODY}\b"
        ))
        .expect("static loose placeholder pattern must compile")
    })
}

/// Placeholders inside JSON text: `<` and `>` may be written as `\u003c` / `\u003e`
/// (any hex case, mixed with the plain character). Loose forms as in plain text.
fn json_placeholder_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let open = r"(?:<|\\u003[cC])";
        let close = r"(?:>|\\u003[eE])";
        // No `\b` before the bare form: the regex crate has no lookbehind, and a JSON escape
        // letter (`\n`) is a word char. `glued_to_word` checks the left side by hand.
        Regex::new(&format!(
            r"{open}[ \t]{{0,2}}{LOOSE_BODY}[ \t]{{0,2}}{close}|{LOOSE_BODY}\b"
        ))
        .expect("static json placeholder pattern must compile")
    })
}

/// True for a match without brackets.
fn is_bare(matched: &str) -> bool {
    matched.starts_with(['R', 'r'])
}

/// The map key of a loose match: plain `<`, upper case, no blanks, plain `>`.
fn loose_key(matched: &str) -> String {
    let plain = canonical_placeholder(matched);
    let body: String = plain
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ' ' | '\t'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    format!("<{body}>")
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

/// True when a bare placeholder at `at` follows a word char that is not the end of a JSON
/// escape (`\n` `\t` `\r` `\b` `\f`, or `\uXXXX`, with an odd run of backslashes).
fn glued_to_word(text: &str, at: usize) -> bool {
    let Some(prev) = text[..at].chars().next_back() else {
        return false;
    };
    if !(prev.is_alphanumeric() || prev == '_') {
        return false;
    }
    let bytes = &text.as_bytes()[..at];
    // True when a backslash at `index` ends an odd run of backslashes.
    let odd_run_ends_at = |index: usize| {
        bytes[..=index]
            .iter()
            .rev()
            .take_while(|byte| **byte == b'\\')
            .count()
            % 2
            == 1
    };
    if at >= 2
        && matches!(bytes[at - 1], b'n' | b't' | b'r' | b'b' | b'f')
        && bytes[at - 2] == b'\\'
        && odd_run_ends_at(at - 2)
    {
        return false;
    }
    let digits = if at >= 6 { &bytes[at - 4..] } else { &[][..] };
    // `\u003c` / `\u003e` are the bracket markers, not letter escapes.
    if at >= 6
        && bytes[at - 5] == b'u'
        && bytes[at - 6] == b'\\'
        && digits.iter().all(u8::is_ascii_hexdigit)
        && !digits.eq_ignore_ascii_case(b"003c")
        && !digits.eq_ignore_ascii_case(b"003e")
        && odd_run_ends_at(at - 6)
    {
        return false;
    }
    true
}

fn json_escape(value: &str) -> String {
    let quoted = serde_json::to_string(value).unwrap_or_default();
    quoted
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or_default()
        .to_owned()
}
