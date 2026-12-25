//! Hold-back buffer of one stream channel: holds the tail that may still become a placeholder.

use super::super::redact::RedactionMap;
use super::super::restore::{RestoreStats, count_near_misses};

/// The longest tail kept back. A real placeholder (`<RTX_CARD_12_4321>`) is about 20 bytes.
pub(in super::super) const MAX_HELD_BYTES: usize = 40;

/// What follows the opening `<` of a placeholder.
const PLACEHOLDER_NAME: &[u8] = b"RTX_";

/// Hold-back buffer of one channel. It is format-agnostic: it only sees text.
#[derive(Debug, Default)]
pub(in super::super) struct HoldBuffer {
    held: String,
    /// The last character released before `held` is a word character. A bracket-less
    /// placeholder right after it is part of a longer word.
    last_word: bool,
}

impl HoldBuffer {
    pub(in super::super) fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// Adds a delta and returns the text that is safe to send now, restored.
    /// `json_text` inserts JSON-escaped values (tool arguments).
    pub(in super::super) fn push(
        &mut self,
        delta: &str,
        map: &RedactionMap,
        json_text: bool,
        stats: &mut RestoreStats,
    ) -> String {
        let mut text = std::mem::take(&mut self.held);
        text.push_str(delta);
        let tail_start = held_tail_start(&text, json_text, self.last_word);
        self.held = text.split_off(tail_start);
        let out = restore(&text, map, json_text, self.last_word, stats);
        if let Some(last) = text.chars().next_back() {
            self.last_word = is_word_char(last);
        }
        out
    }

    /// Releases the held tail at the end of its channel. A bracket-less placeholder can still
    /// be whole here (it ends where the text ends), so the tail is restored like any text.
    pub(in super::super) fn take_held(
        &mut self,
        map: &RedactionMap,
        json_text: bool,
        stats: &mut RestoreStats,
    ) -> String {
        let text = std::mem::take(&mut self.held);
        restore(&text, map, json_text, self.last_word, stats)
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn restore(
    text: &str,
    map: &RedactionMap,
    json_text: bool,
    after_word: bool,
    stats: &mut RestoreStats,
) -> String {
    stats.near_miss += count_near_misses(text);
    let restored = map.restore_in_context(text, json_text, after_word);
    stats.restored += restored.restored;
    stats.unresolved += restored.unresolved;
    restored.text
}

/// Byte index where the held tail starts, or `text.len()` when nothing must be held.
///
/// A tail starts at a `<`, at an `R`/`r` that may begin a bracket-less placeholder, or in JSON
/// text at a `\` that may start a `\u003c` escape. The earliest start that is still a
/// possible placeholder wins. A start further back than `MAX_HELD_BYTES` is never held.
fn held_tail_start(text: &str, json_text: bool, last_word: bool) -> usize {
    let bytes = text.as_bytes();
    let window_start = bytes.len().saturating_sub(MAX_HELD_BYTES);
    for start in window_start..bytes.len() {
        let is_start = match bytes[start] {
            b'<' => true,
            b'\\' => json_text && backslash_may_start_escape(bytes, start, window_start),
            b'R' | b'r' => starts_word(text, start, last_word),
            _ => false,
        };
        if is_start && may_become_placeholder(&bytes[start..], json_text) {
            return start;
        }
    }
    bytes.len()
}

/// True when the character before `at` is not a word character (`last_word` for the start of
/// the text), so a bracket-less placeholder can begin at `at`.
fn starts_word(text: &str, at: usize, last_word: bool) -> bool {
    match text[..at].chars().next_back() {
        Some(prev) => !is_word_char(prev),
        None => !last_word,
    }
}

/// True when the backslash at `at` may be the start of a held tail in JSON text.
///
/// The parity of a backslash run decides whether the `u003c` after it is an escape. Two cases:
/// - The run starts inside the window: the held tail starts at the first backslash, so the
///   whole run is held and its parity is seen whole.
/// - The run starts before the window (longer than `MAX_HELD_BYTES`): it cannot be held whole.
///   Only its last backslash is held, and only when the run is odd (that backslash then
///   starts an escape). The released part is then always an even count, which is plain
///   escaped backslashes. So the held tail always has the right parity, and no state has to
///   be kept across pushes.
fn backslash_may_start_escape(bytes: &[u8], at: usize, window_start: usize) -> bool {
    if at == 0 || bytes[at - 1] != b'\\' {
        return true;
    }
    let run_start = bytes[..at]
        .iter()
        .rposition(|byte| *byte != b'\\')
        .map_or(0, |pos| pos + 1);
    let is_last_of_run = bytes.get(at + 1) != Some(&b'\\');
    let run_len = at - run_start + 1;
    run_start < window_start && is_last_of_run && run_len % 2 == 1
}

/// What `take_marker` found at the start of some bytes.
enum Marker<'a> {
    /// The whole marker, and the bytes after it.
    Full(&'a [u8]),
    /// The input ends inside the marker: more bytes may complete it.
    Partial,
    /// Not the marker.
    No,
}

/// Matches one character of a placeholder at the start of `input`: `plain` itself, or in
/// JSON text its escape `\u003<hex_last>` (hex digit in either case). The escape needs an
/// odd run of backslashes: with an even run the `u` is plain text after an escaped backslash.
fn take_marker(input: &[u8], plain: u8, hex_last: u8, json_text: bool) -> Marker<'_> {
    const ESCAPE_BODY: &[u8] = b"u003";
    match input.first() {
        None => Marker::Partial,
        Some(byte) if *byte == plain => Marker::Full(&input[1..]),
        Some(b'\\') if json_text => {
            let run = input.iter().take_while(|byte| **byte == b'\\').count();
            let rest = &input[run..];
            if rest.is_empty() {
                return Marker::Partial;
            }
            let mut wanted = ESCAPE_BODY.to_vec();
            wanted.push(hex_last);
            let compared = rest.len().min(wanted.len());
            if run % 2 == 0 || !rest[..compared].eq_ignore_ascii_case(&wanted[..compared]) {
                Marker::No
            } else if rest.len() < wanted.len() {
                Marker::Partial
            } else {
                Marker::Full(&rest[wanted.len()..])
            }
        }
        Some(_) => Marker::No,
    }
}

/// Skips up to two blanks. `None` when there are more: the pattern allows only two.
fn skip_blanks(bytes: &[u8]) -> Option<&[u8]> {
    let blanks = bytes
        .iter()
        .take_while(|byte| matches!(**byte, b' ' | b'\t'))
        .count();
    (blanks <= 2).then(|| &bytes[blanks..])
}

/// True when `tail` (starting with `R`/`r`) may still become a bracket-less placeholder
/// `RTX_<TYPE>_<n>[_dddd]`: only word characters so far, in that shape. A complete one is
/// still held, because the next character can extend it (`RTX_EMAIL_10`).
fn bare_may_become_placeholder(tail: &[u8]) -> bool {
    let name = PLACEHOLDER_NAME;
    if tail.len() <= name.len() {
        return name[..tail.len()].eq_ignore_ascii_case(tail);
    }
    if !tail[..name.len()].eq_ignore_ascii_case(name) {
        return false;
    }
    let mut parts = tail[name.len()..].split(|byte| *byte == b'_');
    let letters = parts.next().unwrap_or_default();
    let number = parts.next();
    let last4 = parts.next();
    letters.iter().all(u8::is_ascii_alphabetic)
        && number.is_none_or(|n| n.iter().all(u8::is_ascii_digit))
        && last4.is_none_or(|n| n.len() <= 4 && n.iter().all(u8::is_ascii_digit))
        && parts.next().is_none()
}

/// In JSON text a bare placeholder may follow a letter escape (`\n`, `\t`, `\r`, `\b`, `\f`) or
/// a `\uXXXX` escape. The escape is held with it, so both are restored in one piece.
/// `None` when `tail` is not such an escape (the `\u003c` marker logic then decides).
fn escape_then_bare(tail: &[u8]) -> Option<bool> {
    let run = tail.iter().take_while(|byte| **byte == b'\\').count();
    if run % 2 == 0 {
        return None;
    }
    let rest = &tail[run..];
    let after_bare = |after: &[u8]| {
        after.is_empty() || (matches!(after[0], b'R' | b'r') && bare_may_become_placeholder(after))
    };
    match rest.first()? {
        b'n' | b't' | b'r' | b'b' | b'f' => Some(after_bare(&rest[1..])),
        b'u' => {
            let digits = &rest[1..];
            let hex = digits
                .iter()
                .take(4)
                .take_while(|byte| byte.is_ascii_hexdigit())
                .count();
            if hex < 4 {
                // Still inside the digits (or not an escape at all).
                return (hex == digits.len()).then_some(true);
            }
            // `\u003c` / `\u003e` are the bracket markers, not letter escapes.
            if digits[..4].eq_ignore_ascii_case(b"003c")
                || digits[..4].eq_ignore_ascii_case(b"003e")
            {
                return None;
            }
            Some(after_bare(&digits[4..]))
        }
        _ => None,
    }
}

/// True when `tail` (starting with `<` or, in JSON text, `\u003c`, or a bare `R`/`r`) is the
/// start of `<RTX_<TYPE>_<n>[_dddd]>` and the closing `>` is not there yet. Up to two blanks
/// may sit inside the brackets. Case does not matter: look-alikes are held too.
fn may_become_placeholder(tail: &[u8], json_text: bool) -> bool {
    if tail.len() > MAX_HELD_BYTES {
        return false;
    }
    if matches!(tail.first(), Some(b'R' | b'r')) {
        return bare_may_become_placeholder(tail);
    }
    if json_text && let Some(held) = escape_then_bare(tail) {
        return held;
    }
    let after_open = match take_marker(tail, b'<', b'c', json_text) {
        Marker::Full(rest) => rest,
        Marker::Partial => return true,
        Marker::No => return false,
    };
    let Some(after_open) = skip_blanks(after_open) else {
        return false;
    };
    let name = PLACEHOLDER_NAME;
    if after_open.len() <= name.len() {
        // Still inside `RTX_`.
        return name[..after_open.len()].eq_ignore_ascii_case(after_open);
    }
    if !after_open[..name.len()].eq_ignore_ascii_case(name) {
        return false;
    }
    let body = &after_open[name.len()..];
    let body_len = body
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
        .count();
    // The rest must be the start of the closing `>`. A whole closing means the placeholder
    // is complete, so it is not a tail.
    let Some(closing) = skip_blanks(&body[body_len..]) else {
        return false;
    };
    closing.is_empty() || matches!(take_marker(closing, b'>', b'e', json_text), Marker::Partial)
}
