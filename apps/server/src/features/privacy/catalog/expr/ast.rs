//! Expression tree.

use regex::bytes::Regex;

use super::funcs::Func;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Secret,
    Match,
    Line,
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
    Matches(Box<Node>, Regex),
    /// `None` means an empty pattern list (never matches).
    MatchesAny(Box<Node>, Option<Regex>),
    FindMatch(Box<Node>, Regex),
    Call(Func, Vec<Node>),
}

pub(super) fn tree_depth(node: &Node) -> usize {
    let children: Vec<&Node> = match node {
        Node::Array(items) | Node::Call(_, items) => items.iter().collect(),
        Node::Let(_, a, b) | Node::Bin(_, a, b) | Node::Index(a, b) => vec![a, b],
        Node::Not(a) | Node::Neg(a) => vec![a],
        Node::Ternary(a, b, c) => vec![a, b, c],
        Node::Matches(a, _) | Node::MatchesAny(a, _) | Node::FindMatch(a, _) => vec![a],
        _ => Vec::new(),
    };
    1 + children.into_iter().map(tree_depth).max().unwrap_or(0)
}
