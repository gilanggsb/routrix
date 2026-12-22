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
        let tail_start = held_tail_start(&text, json_text);
        self.held = text.split_off(tail_start);
        restore(&text, map, json_text, stats)
    }

    /// Releases the held tail as is. It is not a whole placeholder, so there is nothing to
    /// restore.
    pub(in super::super) fn take_held(&mut self) -> String {
        std::mem::take(&mut self.held)
    }
}

fn restore(text: &str, map: &RedactionMap, json_text: bool, stats: &mut RestoreStats) -> String {
    stats.near_miss += count_near_misses(text);
    let restored = if json_text {
        map.restore_json_text(text)
    } else {
        map.restore_text(text)
    };
    stats.restored += restored.restored;
    stats.unresolved += restored.unresolved;
    restored.text
}

/// Byte index where the held tail starts, or `text.len()` when nothing must be held.
///
/// A tail starts at a `<`, or in JSON text at a `\` that may start a `\u003c` escape. The
/// earliest start that is still a possible placeholder wins. A start further back than
/// `MAX_HELD_BYTES` is never held.
fn held_tail_start(text: &str, json_text: bool) -> usize {
    let bytes = text.as_bytes();
    let window_start = bytes.len().saturating_sub(MAX_HELD_BYTES);
    for start in window_start..bytes.len() {
        let is_start = match bytes[start] {
            b'<' => true,
            b'\\' => json_text && backslash_may_start_escape(bytes, start, window_start),
            _ => false,
        };
        if is_start && may_become_placeholder(&bytes[start..], json_text) {
            return start;
        }
    }
    bytes.len()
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

/// True when `tail` (starting with `<` or, in JSON text, `\u003c`) is the start of
/// `<RTX_<TYPE>_<n>[_dddd]>` and the closing `>` is not there yet. Case does not matter:
/// look-alikes are held too, so a split `<rtx_email_1>` is still counted as a near miss.
fn may_become_placeholder(tail: &[u8], json_text: bool) -> bool {
    if tail.len() > MAX_HELD_BYTES {
        return false;
    }
    let after_open = match take_marker(tail, b'<', b'c', json_text) {
        Marker::Full(rest) => rest,
        Marker::Partial => return true,
        Marker::No => return false,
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
    let closing = &body[body_len..];
    closing.is_empty() || matches!(take_marker(closing, b'>', b'e', json_text), Marker::Partial)
}
