//! Expression tree.

use regex::bytes::Regex;

use super::funcs::Func;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Secret,
    Match,
    Line,
    /// The scanned text around the match (a window of it, see `FindingCtx`).
    FragmentRaw,
    MatchStart,
    MatchEnd,
    LineStart,
    LineEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BinOp {
    And,
    Or,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Contains,
    StartsWith,
    EndsWith,
}

#[derive(Debug)]
pub(super) enum Node {
    Str(String),
    Num(f64),
    Bool(bool),
    Nil,
    Array(Vec<Node>),
    Field(Field),
    Capture(String),
    /// `attributes[...]`: always the empty string for prompt text.
    Attr,
    Var(String),
    Let(String, Box<Node>, Box<Node>),
    Not(Box<Node>),
    Neg(Box<Node>),
    Bin(BinOp, Box<Node>, Box<Node>),
    Ternary(Box<Node>, Box<Node>, Box<Node>),
    Index(Box<Node>, Box<Node>),
    /// `obj[from:to]`; either end may be missing.
    Slice(Box<Node>, Option<Box<Node>>, Option<Box<Node>>),
    Matches(Box<Node>, Regex),
    /// `None` means an empty pattern list (never matches).
    MatchesAny(Box<Node>, Option<Regex>),
    FindMatch(Box<Node>, Regex),
    Call(Func, Vec<Node>),
}

fn children(node: &Node) -> Vec<&Node> {
    match node {
        Node::Array(items) | Node::Call(_, items) => items.iter().collect(),
        Node::Let(_, a, b) | Node::Bin(_, a, b) | Node::Index(a, b) => vec![a, b],
        Node::Slice(a, from, to) => [Some(a), from.as_ref(), to.as_ref()]
            .into_iter()
            .flatten()
            .map(|b| &**b)
            .collect(),
        Node::Not(a) | Node::Neg(a) => vec![a],
        Node::Ternary(a, b, c) => vec![a, b, c],
        Node::Matches(a, _) | Node::MatchesAny(a, _) | Node::FindMatch(a, _) => vec![a],
        _ => Vec::new(),
    }
}

pub(super) fn tree_depth(node: &Node) -> usize {
    1 + children(node)
        .into_iter()
        .map(tree_depth)
        .max()
        .unwrap_or(0)
}

/// `true` when the tree reads `fragment_raw` or a match offset.
pub(super) fn reads_fragment(node: &Node) -> bool {
    matches!(node, Node::Field(f) if !matches!(f, Field::Secret | Field::Match | Field::Line))
        || children(node).into_iter().any(reads_fragment)
}
