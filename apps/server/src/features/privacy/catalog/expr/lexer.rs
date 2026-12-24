//! Splits filter source text into tokens.

use super::Unsupported;
use super::ast::BinOp;

/// Most tokens one filter may have. The largest catalog filter is far below this.
const MAX_TOKENS: usize = 4000;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tok {
    Str(String),
    Num(f64),
    Ident(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Question,
    Semi,
    Dot,
    Not,
    And,
    Or,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Assign,
}

pub(super) fn lex(src: &str) -> Result<Vec<Tok>, Unsupported> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if out.len() > MAX_TOKENS {
            return Err(Unsupported::new("filter has too many tokens"));
        }
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while chars.get(i).is_some_and(|&ch| ch != '\n') {
                i += 1;
            }
        } else if c == '"' || c == '\'' {
            out.push(Tok::Str(lex_quoted(&chars, &mut i, c)?));
        } else if c == '`' {
            out.push(Tok::Str(lex_raw(&chars, &mut i)?));
        } else if c.is_ascii_digit() {
            out.push(Tok::Num(lex_number(&chars, &mut i)?));
        } else if c.is_ascii_alphabetic() || c == '_' {
            out.push(Tok::Ident(lex_ident(&chars, &mut i)));
        } else {
            out.push(lex_operator(&chars, &mut i)?);
        }
    }
    Ok(out)
}

/// The binary operator a symbol token stands for at a precedence level (0 `||` ... 3 `+ -`).
pub(super) fn symbol_op(tok: &Tok, level: u8) -> Option<BinOp> {
    match (level, tok) {
        (0, Tok::Or) => Some(BinOp::Or),
        (1, Tok::And) => Some(BinOp::And),
        (2, Tok::Eq) => Some(BinOp::Eq),
        (2, Tok::Ne) => Some(BinOp::Ne),
        (2, Tok::Lt) => Some(BinOp::Lt),
        (2, Tok::Le) => Some(BinOp::Le),
        (2, Tok::Gt) => Some(BinOp::Gt),
        (2, Tok::Ge) => Some(BinOp::Ge),
        (3, Tok::Plus) => Some(BinOp::Add),
        (3, Tok::Minus) => Some(BinOp::Sub),
        _ => None,
    }
}

fn lex_ident(chars: &[char], i: &mut usize) -> String {
    let mut s = String::new();
    while let Some(&c) = chars.get(*i) {
        if !(c.is_ascii_alphanumeric() || c == '_') {
            break;
        }
        s.push(c);
        *i += 1;
    }
    s
}

fn lex_number(chars: &[char], i: &mut usize) -> Result<f64, Unsupported> {
    let mut s = String::new();
    take_digits(chars, i, &mut s);
    if chars.get(*i) == Some(&'.') && chars.get(*i + 1).is_some_and(char::is_ascii_digit) {
        s.push('.');
        *i += 1;
        take_digits(chars, i, &mut s);
    }
    if matches!(chars.get(*i), Some('e' | 'E')) {
        let sign = chars.get(*i + 1).filter(|c| matches!(c, '+' | '-'));
        let digit_at = *i + 1 + usize::from(sign.is_some());
        if chars.get(digit_at).is_some_and(char::is_ascii_digit) {
            s.push('e');
            if let Some(sign) = sign {
                s.push(*sign);
            }
            *i = digit_at;
            take_digits(chars, i, &mut s);
        }
    }
    s.parse::<f64>()
        .map_err(|_| Unsupported::new(format!("bad number `{s}`")))
}

fn take_digits(chars: &[char], i: &mut usize, out: &mut String) {
    while let Some(&c) = chars.get(*i) {
        if !c.is_ascii_digit() {
            break;
        }
        out.push(c);
        *i += 1;
    }
}

fn lex_raw(chars: &[char], i: &mut usize) -> Result<String, Unsupported> {
    *i += 1;
    let mut s = String::new();
    loop {
        let c = *chars
            .get(*i)
            .ok_or_else(|| Unsupported::new("unterminated raw string"))?;
        *i += 1;
        if c == '`' {
            return Ok(s);
        }
        s.push(c);
    }
}

fn lex_quoted(chars: &[char], i: &mut usize, quote: char) -> Result<String, Unsupported> {
    *i += 1;
    let mut s = String::new();
    loop {
        let c = *chars
            .get(*i)
            .ok_or_else(|| Unsupported::new("unterminated string"))?;
        *i += 1;
        if c == quote {
            return Ok(s);
        }
        if c == '\\' {
            s.push(read_escape(chars, i)?);
        } else {
            s.push(c);
        }
    }
}

fn read_escape(chars: &[char], i: &mut usize) -> Result<char, Unsupported> {
    let e = *chars
        .get(*i)
        .ok_or_else(|| Unsupported::new("unterminated escape"))?;
    *i += 1;
    match e {
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        '\\' | '\'' | '"' => Some(e),
        'x' => read_hex(chars, i, 2)
            .filter(|&v| v <= 0x7f)
            .and_then(char::from_u32),
        'u' => read_hex(chars, i, 4).and_then(char::from_u32),
        'U' => read_hex(chars, i, 8).and_then(char::from_u32),
        _ => None,
    }
    .ok_or_else(|| Unsupported::new(format!("unsupported escape `\\{e}`")))
}

fn read_hex(chars: &[char], i: &mut usize, len: usize) -> Option<u32> {
    let digits: String = chars.get(*i..i.checked_add(len)?)?.iter().collect();
    let value = u32::from_str_radix(&digits, 16).ok()?;
    *i += len;
    Some(value)
}

fn lex_operator(chars: &[char], i: &mut usize) -> Result<Tok, Unsupported> {
    let c = chars.get(*i).copied().unwrap_or_default();
    let next = chars.get(*i + 1).copied();
    let (tok, width) = two_char_operator(c, next)
        .map(|t| (t, 2))
        .or_else(|| one_char_operator(c).map(|t| (t, 1)))
        .ok_or_else(|| Unsupported::new(format!("unsupported character `{c}`")))?;
    *i += width;
    Ok(tok)
}

fn two_char_operator(c: char, next: Option<char>) -> Option<Tok> {
    match (c, next) {
        ('!', Some('=')) => Some(Tok::Ne),
        ('=', Some('=')) => Some(Tok::Eq),
        ('<', Some('=')) => Some(Tok::Le),
        ('>', Some('=')) => Some(Tok::Ge),
        ('&', Some('&')) => Some(Tok::And),
        ('|', Some('|')) => Some(Tok::Or),
        _ => None,
    }
}

fn one_char_operator(c: char) -> Option<Tok> {
    match c {
        '!' => Some(Tok::Not),
        '=' => Some(Tok::Assign),
        '<' => Some(Tok::Lt),
        '>' => Some(Tok::Gt),
        '+' => Some(Tok::Plus),
        '-' => Some(Tok::Minus),
        _ => punctuation(c),
    }
}

fn punctuation(c: char) -> Option<Tok> {
    match c {
        '(' => Some(Tok::LParen),
        ')' => Some(Tok::RParen),
        '[' => Some(Tok::LBracket),
        ']' => Some(Tok::RBracket),
        ',' => Some(Tok::Comma),
        ':' => Some(Tok::Colon),
        '?' => Some(Tok::Question),
        ';' => Some(Tok::Semi),
        '.' => Some(Tok::Dot),
        _ => None,
    }
}
