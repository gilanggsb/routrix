//! Compiles filter regexes with the catalog settings and Go (RE2) syntax fixes.
//!
//! Go reads a `{` that is not a valid `{n}`, `{n,}` or `{n,m}` as a plain
//! character, and reads `[`, `&` and `~` inside a class as plain characters.
//! The Rust `regex` crate rejects or reinterprets these. `go_to_rust` escapes
//! them so the same text means the same thing.

use regex::bytes::{Regex, RegexBuilder};

use super::{REGEX_SIZE_LIMIT, Unsupported};

/// Bytes regex, ASCII mode, same size limit as the catalog regexes.
pub(super) fn compile(pattern: &str) -> Result<Regex, Unsupported> {
    RegexBuilder::new(&go_to_rust(pattern))
        .unicode(false)
        .size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| Unsupported::new(format!("invalid regex: {e}")))
}

fn go_to_rust(pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::with_capacity(pattern.len() + 8);
    let mut in_class = false;
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        i += 1;
        if c == '\\' {
            out.push(c);
            if let Some(&escaped) = chars.get(i) {
                out.push(escaped);
                i += 1;
            }
        } else if in_class {
            i = class_char(&chars, i, c, &mut in_class, &mut out);
        } else if c == '[' {
            in_class = true;
            i = open_class(&chars, i, &mut out);
        } else if c == '{' && !starts_repetition(chars.get(i..).unwrap_or_default()) {
            out.push_str("\\{");
        } else {
            out.push(c);
        }
    }
    out
}

/// After `[`: copy an optional `^` and escape a leading `]` (a literal in Go).
fn open_class(chars: &[char], mut i: usize, out: &mut String) -> usize {
    out.push('[');
    if chars.get(i) == Some(&'^') {
        out.push('^');
        i += 1;
    }
    if chars.get(i) == Some(&']') {
        out.push_str("\\]");
        i += 1;
    }
    i
}

/// One unescaped character inside a class. Returns the next index.
fn class_char(chars: &[char], i: usize, c: char, in_class: &mut bool, out: &mut String) -> usize {
    match c {
        ']' => {
            *in_class = false;
            out.push(c);
        }
        '[' if chars.get(i) == Some(&':') => {
            // POSIX class such as `[:alpha:]`: copy through its closing `:]`.
            out.push(c);
            let mut j = i;
            while let Some(&p) = chars.get(j) {
                out.push(p);
                j += 1;
                if p == ']' {
                    break;
                }
            }
            return j;
        }
        '[' | '&' | '~' => {
            out.push('\\');
            out.push(c);
        }
        _ => out.push(c),
    }
    i
}

/// `rest` starts right after a `{`. True for `n}`, `n,}` and `n,m}`.
fn starts_repetition(rest: &[char]) -> bool {
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    let mut tail = rest.get(digits..).unwrap_or_default().iter();
    match tail.next() {
        Some('}') => true,
        Some(',') => tail.find(|c| !c.is_ascii_digit()) == Some(&'}'),
        _ => false,
    }
}
