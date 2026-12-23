//! Builds the expression tree. Regexes are compiled here, once.

use super::Unsupported;
use super::ast::{BinOp, Field, Node, tree_depth};
use super::calls::build_call;
use super::lexer::{Tok, lex};
use super::pattern::compile as compile_regex;

/// Deepest nesting (parens, calls, chains) a filter may have.
const MAX_DEPTH: usize = 128;

pub(super) fn parse(src: &str) -> Result<Node, Unsupported> {
    let mut p = Parser {
        toks: lex(src)?,
        pos: 0,
        scope: Vec::new(),
        depth: 0,
    };
    let root = p.parse_expr()?;
    if let Some(tok) = p.peek() {
        return Err(Unsupported::new(format!("unexpected token {tok:?}")));
    }
    if tree_depth(&root) > MAX_DEPTH {
        return Err(Unsupported::new("expression too deep"));
    }
    Ok(root)
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    scope: Vec<String>,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let tok = self.toks.get(self.pos).cloned();
        self.pos += 1;
        tok
    }

    fn eat(&mut self, want: &Tok) -> bool {
        if self.peek() == Some(want) {
            self.pos += 1;
            return true;
        }
        false
    }

    fn expect(&mut self, want: &Tok) -> Result<(), Unsupported> {
        if self.eat(want) {
            return Ok(());
        }
        Err(Unsupported::new(format!(
            "expected {want:?}, got {:?}",
            self.peek()
        )))
    }

    fn enter(&mut self) -> Result<(), Unsupported> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Unsupported::new("expression nested too deep"));
        }
        Ok(())
    }

    fn parse_expr(&mut self) -> Result<Node, Unsupported> {
        self.enter()?;
        let node = if matches!(self.peek(), Some(Tok::Ident(w)) if w == "let") {
            self.parse_let()
        } else {
            self.parse_ternary()
        };
        self.depth -= 1;
        node
    }

    fn parse_let(&mut self) -> Result<Node, Unsupported> {
        self.pos += 1;
        let Some(Tok::Ident(name)) = self.next() else {
            return Err(Unsupported::new("expected a name after `let`"));
        };
        self.expect(&Tok::Assign)?;
        let value = self.parse_expr()?;
        self.expect(&Tok::Semi)?;
        self.scope.push(name.clone());
        let body = self.parse_expr();
        self.scope.pop();
        Ok(Node::Let(name, Box::new(value), Box::new(body?)))
    }

    fn parse_ternary(&mut self) -> Result<Node, Unsupported> {
        let cond = self.parse_binary(0)?;
        if !self.eat(&Tok::Question) {
            return Ok(cond);
        }
        let yes = self.parse_ternary()?;
        self.expect(&Tok::Colon)?;
        let no = self.parse_ternary()?;
        Ok(Node::Ternary(Box::new(cond), Box::new(yes), Box::new(no)))
    }

    /// Levels: 0 `||`, 1 `&&`, 2 comparisons and word operators, 3 `+ -`.
    fn parse_binary(&mut self, level: u8) -> Result<Node, Unsupported> {
        if level > 3 {
            return self.parse_unary();
        }
        let mut left = self.parse_binary(level + 1)?;
        loop {
            if level == 2
                && let Some(word) = self.word_operator()
            {
                left = self.finish_word(word, left)?;
                continue;
            }
            let Some(op) = self.peek().and_then(|t| symbol_op(t, level)) else {
                return Ok(left);
            };
            self.pos += 1;
            let right = self.parse_binary(level + 1)?;
            left = Node::Bin(op, Box::new(left), Box::new(right));
        }
    }

    fn word_operator(&self) -> Option<&'static str> {
        match self.peek() {
            Some(Tok::Ident(w)) => ["matches", "contains", "startsWith", "endsWith"]
                .into_iter()
                .find(|k| *k == w.as_str()),
            _ => None,
        }
    }

    fn finish_word(&mut self, word: &str, left: Node) -> Result<Node, Unsupported> {
        self.pos += 1;
        let right = self.parse_binary(3)?;
        let op = match word {
            "contains" => BinOp::Contains,
            "startsWith" => BinOp::StartsWith,
            "endsWith" => BinOp::EndsWith,
            _ => {
                let Node::Str(pattern) = right else {
                    return Err(Unsupported::new("`matches` needs a literal pattern"));
                };
                return Ok(Node::Matches(Box::new(left), compile_regex(&pattern)?));
            }
        };
        Ok(Node::Bin(op, Box::new(left), Box::new(right)))
    }

    fn parse_unary(&mut self) -> Result<Node, Unsupported> {
        self.enter()?;
        let node = if self.eat(&Tok::Not) {
            self.parse_unary().map(|n| Node::Not(Box::new(n)))
        } else if self.eat(&Tok::Minus) {
            self.parse_unary().map(|n| Node::Neg(Box::new(n)))
        } else {
            self.parse_postfix()
        };
        self.depth -= 1;
        node
    }

    fn parse_postfix(&mut self) -> Result<Node, Unsupported> {
        let mut node = self.parse_primary()?;
        loop {
            if self.eat(&Tok::LBracket) {
                if self.peek() == Some(&Tok::Colon) {
                    return Err(Unsupported::new("slices are not supported"));
                }
                let index = self.parse_expr()?;
                if self.peek() == Some(&Tok::Colon) {
                    return Err(Unsupported::new("slices are not supported"));
                }
                self.expect(&Tok::RBracket)?;
                node = Node::Index(Box::new(node), Box::new(index));
            } else if self.peek() == Some(&Tok::Dot) {
                return Err(Unsupported::new("member access is not supported"));
            } else {
                return Ok(node);
            }
        }
    }

    fn parse_primary(&mut self) -> Result<Node, Unsupported> {
        match self.next() {
            Some(Tok::Str(s)) => Ok(Node::Str(s)),
            Some(Tok::Num(n)) => Ok(Node::Num(n)),
            Some(Tok::LParen) => {
                let inner = self.parse_expr()?;
                self.expect(&Tok::RParen)?;
                Ok(inner)
            }
            Some(Tok::LBracket) => self.parse_list(&Tok::RBracket).map(Node::Array),
            Some(Tok::Ident(name)) => self.parse_ident(name),
            other => Err(Unsupported::new(format!("unexpected token {other:?}"))),
        }
    }

    fn parse_ident(&mut self, name: String) -> Result<Node, Unsupported> {
        match name.as_str() {
            "true" => return Ok(Node::Bool(true)),
            "false" => return Ok(Node::Bool(false)),
            "nil" => return Ok(Node::Nil),
            "finding" => return self.parse_finding(),
            "attributes" => return self.parse_attributes(),
            _ => {}
        }
        if self.eat(&Tok::LParen) {
            let args = self.parse_list(&Tok::RParen)?;
            return build_call(&name, args);
        }
        if self.scope.contains(&name) {
            return Ok(Node::Var(name));
        }
        Err(Unsupported::new(format!("unknown identifier `{name}`")))
    }

    /// Comma list up to `close`. A trailing comma is fine.
    fn parse_list(&mut self, close: &Tok) -> Result<Vec<Node>, Unsupported> {
        let mut items = Vec::new();
        while !self.eat(close) {
            items.push(self.parse_expr()?);
            if !self.eat(&Tok::Comma) {
                self.expect(close)?;
                break;
            }
        }
        Ok(items)
    }

    /// Reads `["name"]` or `.name` after `finding` / `attributes`.
    fn parse_key(&mut self) -> Result<String, Unsupported> {
        if self.eat(&Tok::Dot) {
            return match self.next() {
                Some(Tok::Ident(key)) => Ok(key),
                _ => Err(Unsupported::new("expected a field name")),
            };
        }
        self.expect(&Tok::LBracket)?;
        let Some(Tok::Str(key)) = self.next() else {
            return Err(Unsupported::new("expected a literal field name"));
        };
        self.expect(&Tok::RBracket)?;
        Ok(key)
    }

    fn parse_finding(&mut self) -> Result<Node, Unsupported> {
        match self.parse_key()?.as_str() {
            "secret" => Ok(Node::Field(Field::Secret)),
            "match" => Ok(Node::Field(Field::Match)),
            "line" => Ok(Node::Field(Field::Line)),
            "captures" => Ok(Node::Capture(self.parse_key()?)),
            other => Err(Unsupported::new(format!(
                "unsupported finding field `{other}`"
            ))),
        }
    }

    fn parse_attributes(&mut self) -> Result<Node, Unsupported> {
        self.parse_key()?;
        Ok(Node::Attr)
    }
}

fn symbol_op(tok: &Tok, level: u8) -> Option<BinOp> {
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
