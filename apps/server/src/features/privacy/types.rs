use std::fmt;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Email,
    Phone,
    Nik,
    Card,
    Ip,
    Person,
    Address,
    Credential,
    /// Secrets found by shape or by custom rules (not known to Routrix).
    Secret,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Nik => "nik",
            Self::Card => "card",
            Self::Ip => "ip",
            Self::Person => "person",
            Self::Address => "address",
            Self::Credential => "credential",
            Self::Secret => "secret",
        }
    }

    /// Type name used inside redaction placeholders, for example `EMAIL` in `<RTX_EMAIL_1>`.
    pub fn placeholder_type(self) -> &'static str {
        match self {
            Self::Email => "EMAIL",
            Self::Phone => "PHONE",
            Self::Nik => "NIK",
            Self::Card => "CARD",
            Self::Ip => "IP",
            Self::Person => "PERSON",
            Self::Address => "ADDRESS",
            Self::Credential => "SECRET",
            Self::Secret => "SECRET",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Segment {
    Key(String),
    Index(usize),
}

/// Location of a scanned string inside a request, rendered like `messages[4].content`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct FieldPath(Vec<Segment>);

impl FieldPath {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.0.push(Segment::Key(key.into()));
        self
    }

    pub fn index(mut self, index: usize) -> Self {
        self.0.push(Segment::Index(index));
        self
    }

    pub fn push_key(&mut self, key: &str) {
        self.0.push(Segment::Key(key.to_string()));
    }

    pub fn push_index(&mut self, index: usize) {
        self.0.push(Segment::Index(index));
    }

    pub fn pop(&mut self) {
        self.0.pop();
    }

    pub fn segments(&self) -> &[Segment] {
        &self.0
    }
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, segment) in self.0.iter().enumerate() {
            match segment {
                Segment::Key(key) if i == 0 => write!(f, "{key}")?,
                Segment::Key(key) => write!(f, ".{key}")?,
                Segment::Index(index) => write!(f, "[{index}]")?,
            }
        }
        Ok(())
    }
}

/// A detected value. It holds a position only, never the value itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub category: Category,
    pub rule_id: std::sync::Arc<str>,
    pub field: FieldPath,
    /// Byte range inside the scanned (decoded) string at `field`.
    pub range: Range<usize>,
}
