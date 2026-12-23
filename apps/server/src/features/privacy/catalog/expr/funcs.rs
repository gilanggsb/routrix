//! Built-in and catalog functions. Semantics follow Betterleaks
//! (internal/exprruntime/bindings_filter.go) and expr-lang v1.17.8 built-ins.

use super::Tokenizer;
use super::eval::{EvalError, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Func {
    Entropy,
    TokenRatio,
    ContainsAny,
    StartsWithAny,
    SetConfidence,
    Len,
    Max,
    Min,
    Replace,
    Split,
    Join,
    Lower,
}

/// `matchesAny` and `findMatch` need a literal regex, so the parser handles them.
pub(super) fn lookup(name: &str) -> Option<Func> {
    Some(match name {
        "entropy" => Func::Entropy,
        "tokenRatio" => Func::TokenRatio,
        "containsAny" => Func::ContainsAny,
        "startsWithAny" => Func::StartsWithAny,
        "setConfidence" => Func::SetConfidence,
        "len" => Func::Len,
        "max" => Func::Max,
        "min" => Func::Min,
        "replace" => Func::Replace,
        "split" => Func::Split,
        "join" => Func::Join,
        "lower" => Func::Lower,
        _ => return None,
    })
}

impl Func {
    /// Allowed argument counts.
    pub(super) fn accepts(self, n: usize) -> bool {
        match self {
            Func::Entropy | Func::TokenRatio | Func::SetConfidence | Func::Len | Func::Lower => {
                n == 1
            }
            Func::ContainsAny | Func::StartsWithAny | Func::Split | Func::Join => n == 2,
            Func::Replace => n == 3 || n == 4,
            Func::Max | Func::Min => n >= 1,
        }
    }
}

fn bad_args() -> EvalError {
    EvalError("wrong argument types")
}

pub(super) fn call(
    func: Func,
    args: &[Value],
    tokenizer: &dyn Tokenizer,
) -> Result<Value, EvalError> {
    match (func, args) {
        (Func::Entropy, [Value::Str(s)]) => Ok(Value::Num(entropy(s))),
        (Func::TokenRatio, [Value::Str(s)]) => Ok(Value::Num(token_ratio(s, tokenizer))),
        (Func::ContainsAny, [values, terms]) => Ok(Value::Bool(contains_any(values, terms))),
        (Func::StartsWithAny, [values, prefixes]) => {
            Ok(Value::Bool(starts_with_any(values, prefixes)))
        }
        // Go validates low/medium/high and stores it. Nothing reads it here.
        (Func::SetConfidence, [Value::Str(_)]) => Ok(Value::Bool(true)),
        (Func::Len, [Value::Str(s)]) => Ok(Value::Num(s.chars().count() as f64)),
        (Func::Len, [Value::Arr(items)]) => Ok(Value::Num(items.len() as f64)),
        (Func::Max, nums) => extreme(nums, f64::max),
        (Func::Min, nums) => extreme(nums, f64::min),
        (Func::Replace, [Value::Str(s), Value::Str(old), Value::Str(new)]) => {
            Ok(Value::Str(s.replace(old.as_str(), new)))
        }
        (
            Func::Replace,
            [
                Value::Str(s),
                Value::Str(old),
                Value::Str(new),
                Value::Num(n),
            ],
        ) => Ok(Value::Str(replace_n(s, old, new, *n))),
        (Func::Split, [Value::Str(s), Value::Str(sep)]) => Ok(Value::Arr(split(s, sep))),
        (Func::Join, [Value::Arr(items), Value::Str(sep)]) => join(items, sep),
        (Func::Lower, [Value::Str(s)]) => Ok(Value::Str(s.to_lowercase())),
        _ => Err(bad_args()),
    }
}

/// Shannon entropy in bits per byte (ShannonEntropy in Go). Empty string is 0.
pub(super) fn entropy(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut freq = [0f64; 256];
    for &b in s.as_bytes() {
        if let Some(slot) = freq.get_mut(usize::from(b)) {
            *slot += 1.0;
        }
    }
    let n = s.len() as f64;
    let mut h = 0.0;
    for &f in &freq {
        if f > 0.0 {
            let p = f / n;
            h -= p * p.log2();
        }
    }
    h
}

/// Bytes per token. CR and LF are dropped from short values. Zero tokens gives 0.
pub(super) fn token_ratio(s: &str, tokenizer: &dyn Tokenizer) -> f64 {
    let stripped;
    let analyzed = if s.len() < 20 && s.contains(['\n', '\r']) {
        stripped = s.replace(['\n', '\r'], "");
        stripped.as_str()
    } else {
        s
    };
    match tokenizer.count(analyzed) {
        0 => 0.0,
        tokens => analyzed.len() as f64 / tokens as f64,
    }
}

/// Applies `test` to a string, or to each string of a list. Mixed lists give false.
pub(super) fn any_string(value: &Value, test: impl Fn(&str) -> bool) -> bool {
    match value {
        Value::Str(s) => test(s),
        Value::Arr(items) => strings_of(items).is_some_and(|all| all.into_iter().any(test)),
        _ => false,
    }
}

fn string_list(value: &Value) -> Vec<&str> {
    match value {
        Value::Arr(items) => strings_of(items).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// All items as strings, or `None` if any item is not a string.
fn strings_of(items: &[Value]) -> Option<Vec<&str>> {
    items
        .iter()
        .map(|v| {
            if let Value::Str(s) = v {
                Some(s.as_str())
            } else {
                None
            }
        })
        .collect()
}

/// Case-insensitive substring test. Empty terms never match.
fn contains_any(values: &Value, terms: &Value) -> bool {
    let terms: Vec<String> = string_list(terms)
        .into_iter()
        .filter(|t| !t.is_empty())
        .map(str::to_lowercase)
        .collect();
    !terms.is_empty()
        && any_string(values, |v| {
            let lower = v.to_lowercase();
            terms.iter().any(|t| lower.contains(t.as_str()))
        })
}

fn starts_with_any(values: &Value, prefixes: &Value) -> bool {
    let prefixes = string_list(prefixes);
    !prefixes.is_empty() && any_string(values, |v| prefixes.iter().any(|p| v.starts_with(p)))
}

fn extreme(args: &[Value], pick: fn(f64, f64) -> f64) -> Result<Value, EvalError> {
    let nums: Vec<f64> = match args {
        [Value::Arr(items)] => items.iter().map(as_num).collect::<Result<_, _>>()?,
        _ => args.iter().map(as_num).collect::<Result<_, _>>()?,
    };
    nums.into_iter()
        .reduce(pick)
        .map(Value::Num)
        .ok_or_else(bad_args)
}

fn as_num(v: &Value) -> Result<f64, EvalError> {
    match v {
        Value::Num(n) => Ok(*n),
        _ => Err(bad_args()),
    }
}

/// Go `strings.Replace`: a negative count replaces all.
fn replace_n(s: &str, old: &str, new: &str, n: f64) -> String {
    if n.is_nan() || n < 0.0 {
        return s.replace(old, new);
    }
    s.replacen(old, new, n as usize)
}

/// Go `strings.Split`: an empty separator splits into characters.
fn split(s: &str, sep: &str) -> Vec<Value> {
    if sep.is_empty() {
        return s.chars().map(|c| Value::Str(c.to_string())).collect();
    }
    s.split(sep).map(|p| Value::Str(p.to_string())).collect()
}

fn join(items: &[Value], sep: &str) -> Result<Value, EvalError> {
    let parts: Vec<&str> = items
        .iter()
        .map(|v| {
            if let Value::Str(s) = v {
                Ok(s.as_str())
            } else {
                Err(bad_args())
            }
        })
        .collect::<Result<_, _>>()?;
    Ok(Value::Str(parts.join(sep)))
}
