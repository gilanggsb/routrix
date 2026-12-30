//! Turns a parsed call `name(args)` into a tree node. Regex arguments must be literals.

use super::Unsupported;
use super::ast::Node;
use super::funcs;
use super::pattern::compile as compile_regex;

pub(super) fn build_call(name: &str, args: Vec<Node>) -> Result<Node, Unsupported> {
    match name {
        "matchesAny" => build_matches_any(args),
        "findMatch" => {
            let (value, pattern) = two_args(name, args)?;
            let Node::Str(pattern) = pattern else {
                return Err(Unsupported::new("`findMatch` needs a literal pattern"));
            };
            Ok(Node::FindMatch(Box::new(value), compile_regex(&pattern)?))
        }
        _ => {
            let func = funcs::lookup(name)
                .ok_or_else(|| Unsupported::new(format!("unknown function `{name}`")))?;
            if !func.accepts(args.len()) {
                return Err(Unsupported::new(format!(
                    "wrong argument count for `{name}`"
                )));
            }
            Ok(Node::Call(func, args))
        }
    }
}

fn two_args(name: &str, args: Vec<Node>) -> Result<(Node, Node), Unsupported> {
    let mut it = args.into_iter();
    match (it.next(), it.next(), it.next()) {
        (Some(a), Some(b), None) => Ok((a, b)),
        _ => Err(Unsupported::new(format!("`{name}` takes 2 arguments"))),
    }
}

/// Go joins the patterns as `(?:p1)|(?:p2)`; so does this.
fn build_matches_any(args: Vec<Node>) -> Result<Node, Unsupported> {
    let (value, list) = two_args("matchesAny", args)?;
    let Node::Array(items) = list else {
        return Err(Unsupported::new(
            "`matchesAny` needs a literal pattern list",
        ));
    };
    let mut parts = Vec::with_capacity(items.len());
    for item in items {
        let Node::Str(pattern) = item else {
            return Err(Unsupported::new("`matchesAny` needs literal patterns"));
        };
        parts.push(format!("(?:{pattern})"));
    }
    let regex = if parts.is_empty() {
        None
    } else {
        Some(compile_regex(&parts.join("|"))?)
    };
    Ok(Node::MatchesAny(Box::new(value), regex))
}
