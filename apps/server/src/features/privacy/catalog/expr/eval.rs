//! Runs a parsed expression against one finding. Never panics.

use std::cmp::Ordering;

use regex::bytes::Regex;

use super::ast::{BinOp, Field, Node};
use super::funcs;
use super::{FindingCtx, Tokenizer};

/// Deepest evaluation nesting. The parser already caps trees below this.
const MAX_EVAL_DEPTH: usize = 256;

/// A runtime error. The caller turns it into `false` (keep the finding).
#[derive(Debug)]
pub(super) struct EvalError(pub &'static str);

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    Nil,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Value>),
}

type Res = Result<Value, EvalError>;

pub(super) fn run(root: &Node, ctx: &FindingCtx, tokenizer: &dyn Tokenizer) -> bool {
    let mut ev = Evaluator {
        ctx,
        tokenizer,
        scope: Vec::new(),
        depth: 0,
    };
    matches!(ev.eval(root), Ok(Value::Bool(true)))
}

struct Evaluator<'a> {
    ctx: &'a FindingCtx,
    tokenizer: &'a dyn Tokenizer,
    scope: Vec<(&'a str, Value)>,
    depth: usize,
}

impl<'a> Evaluator<'a> {
    fn eval(&mut self, node: &'a Node) -> Res {
        self.depth += 1;
        let out = if self.depth > MAX_EVAL_DEPTH {
            Err(EvalError("expression too deep"))
        } else {
            self.eval_node(node)
        };
        self.depth -= 1;
        out
    }

    fn eval_node(&mut self, node: &'a Node) -> Res {
        match node {
            Node::Str(s) => Ok(Value::Str(s.clone())),
            Node::Num(n) => Ok(Value::Num(*n)),
            Node::Bool(b) => Ok(Value::Bool(*b)),
            Node::Nil => Ok(Value::Nil),
            Node::Array(items) => self.eval_all(items).map(Value::Arr),
            Node::Field(field) => Ok(self.field(*field)),
            Node::Capture(name) => Ok(self
                .ctx
                .captures
                .get(name)
                .map_or(Value::Nil, |s| Value::Str(s.clone()))),
            Node::Attr => Ok(Value::Str(String::new())),
            Node::Var(name) => self.lookup(name),
            Node::Let(name, value, body) => self.eval_let(name, value, body),
            Node::Not(inner) => Ok(Value::Bool(!self.eval_bool(inner)?)),
            Node::Neg(inner) => self.eval_neg(inner),
            Node::Bin(op, l, r) => self.binary(*op, l, r),
            Node::Ternary(c, a, b) => {
                let branch = if self.eval_bool(c)? { a } else { b };
                self.eval(branch)
            }
            Node::Index(obj, idx) => {
                let obj = self.eval(obj)?;
                let idx = self.eval(idx)?;
                index(&obj, &idx)
            }
            Node::Slice(obj, from, to) => self.eval_slice(obj, from.as_deref(), to.as_deref()),
            Node::Matches(inner, re) => self.eval_matches(inner, re),
            Node::MatchesAny(inner, re) => self.eval_matches_any(inner, re.as_ref()),
            Node::FindMatch(inner, re) => self.eval_find_match(inner, re),
            Node::Call(func, args) => {
                let values = self.eval_all(args)?;
                funcs::call(*func, &values, self.tokenizer)
            }
        }
    }

    fn eval_all(&mut self, nodes: &'a [Node]) -> Result<Vec<Value>, EvalError> {
        nodes.iter().map(|n| self.eval(n)).collect()
    }

    fn eval_let(&mut self, name: &'a str, value: &'a Node, body: &'a Node) -> Res {
        let v = self.eval(value)?;
        self.scope.push((name, v));
        let out = self.eval(body);
        self.scope.pop();
        out
    }

    fn eval_neg(&mut self, inner: &'a Node) -> Res {
        match self.eval(inner)? {
            Value::Num(n) => Ok(Value::Num(-n)),
            _ => Err(EvalError("`-` needs a number")),
        }
    }

    fn eval_matches(&mut self, inner: &'a Node, re: &Regex) -> Res {
        match self.eval(inner)? {
            Value::Str(s) => Ok(Value::Bool(re.is_match(s.as_bytes()))),
            _ => Err(EvalError("`matches` needs a string")),
        }
    }

    fn eval_matches_any(&mut self, inner: &'a Node, re: Option<&Regex>) -> Res {
        let v = self.eval(inner)?;
        let hit = re.is_some_and(|re| funcs::any_string(&v, |s| re.is_match(s.as_bytes())));
        Ok(Value::Bool(hit))
    }

    fn eval_find_match(&mut self, inner: &'a Node, re: &Regex) -> Res {
        match self.eval(inner)? {
            Value::Str(s) => {
                let found = re.find(s.as_bytes());
                Ok(Value::Str(found.map_or_else(String::new, |m| {
                    String::from_utf8_lossy(m.as_bytes()).into_owned()
                })))
            }
            _ => Err(EvalError("`findMatch` needs a string")),
        }
    }

    fn field(&self, field: Field) -> Value {
        let ctx = self.ctx;
        match field {
            Field::Secret => Value::Str(ctx.secret.clone()),
            Field::Match => Value::Str(ctx.matched.clone()),
            Field::Line => Value::Str(ctx.line.clone()),
            Field::FragmentRaw => Value::Str(ctx.fragment_raw.to_string()),
            Field::MatchStart => Value::Num(ctx.match_start as f64),
            Field::MatchEnd => Value::Num(ctx.match_end as f64),
            Field::LineStart => Value::Num(ctx.line_start as f64),
            Field::LineEnd => Value::Num(ctx.line_end as f64),
        }
    }

    fn eval_slice(&mut self, obj: &'a Node, from: Option<&'a Node>, to: Option<&'a Node>) -> Res {
        let obj = self.eval(obj)?;
        let from = from.map(|n| self.eval(n)).transpose()?;
        let to = to.map(|n| self.eval(n)).transpose()?;
        slice(&obj, from.as_ref(), to.as_ref())
    }

    fn lookup(&self, name: &str) -> Res {
        self.scope
            .iter()
            .rev()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
            .ok_or(EvalError("unbound variable"))
    }

    fn eval_bool(&mut self, node: &'a Node) -> Result<bool, EvalError> {
        match self.eval(node)? {
            Value::Bool(b) => Ok(b),
            _ => Err(EvalError("expected a boolean")),
        }
    }

    fn binary(&mut self, op: BinOp, l: &'a Node, r: &'a Node) -> Res {
        match op {
            BinOp::And => {
                let both = self.eval_bool(l)? && self.eval_bool(r)?;
                return Ok(Value::Bool(both));
            }
            BinOp::Or => {
                let either = self.eval_bool(l)? || self.eval_bool(r)?;
                return Ok(Value::Bool(either));
            }
            _ => {}
        }
        let left = self.eval(l)?;
        let right = self.eval(r)?;
        apply(op, &left, &right)
    }
}

fn apply(op: BinOp, left: &Value, right: &Value) -> Res {
    match (op, left, right) {
        (BinOp::Eq, a, b) => Ok(Value::Bool(a == b)),
        (BinOp::Ne, a, b) => Ok(Value::Bool(a != b)),
        (BinOp::Add, Value::Num(a), Value::Num(b)) => Ok(Value::Num(a + b)),
        (BinOp::Add, Value::Str(a), Value::Str(b)) => Ok(Value::Str(format!("{a}{b}"))),
        (BinOp::Sub, Value::Num(a), Value::Num(b)) => Ok(Value::Num(a - b)),
        (BinOp::Contains, Value::Str(a), Value::Str(b)) => Ok(Value::Bool(a.contains(b.as_str()))),
        (BinOp::Contains, Value::Arr(items), item) => Ok(Value::Bool(items.contains(item))),
        (BinOp::StartsWith, Value::Str(a), Value::Str(b)) => {
            Ok(Value::Bool(a.starts_with(b.as_str())))
        }
        (BinOp::EndsWith, Value::Str(a), Value::Str(b)) => Ok(Value::Bool(a.ends_with(b.as_str()))),
        (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, a, b) => compare(op, a, b),
        _ => Err(EvalError("operator does not fit these values")),
    }
}

fn compare(op: BinOp, left: &Value, right: &Value) -> Res {
    let ord = match (left, right) {
        (Value::Num(a), Value::Num(b)) => a.partial_cmp(b),
        (Value::Str(a), Value::Str(b)) => Some(a.cmp(b)),
        _ => return Err(EvalError("cannot compare these values")),
    };
    // A NaN has no order, so every comparison is false.
    let result = match (op, ord) {
        (_, None) => false,
        (BinOp::Lt, Some(o)) => o == Ordering::Less,
        (BinOp::Le, Some(o)) => o != Ordering::Greater,
        (BinOp::Gt, Some(o)) => o == Ordering::Greater,
        (_, Some(o)) => o != Ordering::Less,
    };
    Ok(Value::Bool(result))
}

/// `list[i]`. A negative index counts from the end (expr-lang). Out of range is an error.
fn index(obj: &Value, idx: &Value) -> Res {
    let (Value::Arr(items), Value::Num(n)) = (obj, idx) else {
        return Err(EvalError("cannot index this value"));
    };
    if !n.is_finite() || n.fract() != 0.0 {
        return Err(EvalError("index is not an integer"));
    }
    let pos = if *n < 0.0 { items.len() as f64 + n } else { *n };
    if pos < 0.0 {
        return Err(EvalError("index out of range"));
    }
    items
        .get(pos as usize)
        .cloned()
        .ok_or(EvalError("index out of range"))
}

/// One slice end as a position in `0..=len`. A negative number counts from the end.
/// Out of range ends are clamped, so a slice never panics. A missing end is `default`.
fn slice_end(end: Option<&Value>, len: usize, default: usize) -> Result<usize, EvalError> {
    let n = match end {
        None => return Ok(default),
        Some(Value::Num(n)) if n.is_finite() && n.fract() == 0.0 => *n,
        Some(_) => return Err(EvalError("slice end is not an integer")),
    };
    let pos = if n < 0.0 { len as f64 + n } else { n };
    Ok(pos.clamp(0.0, len as f64) as usize)
}

/// `obj[from:to]` on a string (by characters, like expr-lang) or a list.
/// `from > to` gives an empty result.
fn slice(obj: &Value, from: Option<&Value>, to: Option<&Value>) -> Res {
    match obj {
        Value::Str(s) => {
            let chars: Vec<(usize, char)> = s.char_indices().collect();
            let a = slice_end(from, chars.len(), 0)?;
            let b = slice_end(to, chars.len(), chars.len())?;
            if a >= b {
                return Ok(Value::Str(String::new()));
            }
            let start = chars.get(a).map_or(s.len(), |(i, _)| *i);
            let end = chars.get(b).map_or(s.len(), |(i, _)| *i);
            Ok(Value::Str(
                s.get(start..end).unwrap_or_default().to_string(),
            ))
        }
        Value::Arr(items) => {
            let a = slice_end(from, items.len(), 0)?;
            let b = slice_end(to, items.len(), items.len())?;
            Ok(Value::Arr(
                items.get(a..b.max(a)).unwrap_or_default().to_vec(),
            ))
        }
        _ => Err(EvalError("cannot slice this value")),
    }
}
