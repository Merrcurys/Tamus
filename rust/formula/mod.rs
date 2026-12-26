//! Ramus Eval and bounded user expressions over project data.
//! Formula targets and dependencies use stable RSF IDs.
mod calc;
mod parser;
mod portable;
mod references;
mod value;
use crate::Id;
use anyhow::{Result, bail};
pub use parser::Expression;
pub use references::supports;
pub use value::Value;
pub(crate) fn reserved_function(name: &str) -> bool {
    value::accepts(&name.to_uppercase(), 0).is_some()
}

/// Attribute in the current record, absolute cell, nested table field, or
/// the current record itself (ELEMENT). Names are translated on entry only.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Reference {
    Attribute(Id),
    Cell(Id, Id),
    Table(Id, Id),
    Element,
}
impl Reference {
    fn from_code(name: &str) -> Option<Self> {
        if name == "ELEMENT" || name == "ЭЛЕМЕНТ" {
            return Some(Self::Element);
        }
        let num = |s: &str| s.parse::<Id>().ok().filter(|n| *n >= 0);
        if let Some(s) = name.strip_prefix('E') {
            let (id, attr) = s.split_once('A')?;
            return Some(Self::Cell(num(id)?, num(attr)?));
        }
        let s = name.strip_prefix('A')?;
        if let Some((a, b)) = s.split_once('A') {
            Some(Self::Table(num(a)?, num(b)?))
        } else {
            Some(Self::Attribute(num(s)?))
        }
    }
    pub(crate) fn code(self) -> String {
        match self {
            Self::Cell(e, a) => format!("E{e}A{a}"),
            Self::Attribute(a) => format!("A{a}"),
            Self::Table(t, a) => format!("A{t}A{a}"),
            Self::Element => "ELEMENT".into(),
        }
    }
}

pub fn evaluate(source: &str) -> Result<Value> {
    Expression::parse(source)?.evaluate(|r| bail!("Для {} нужен проект", r.code()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Target {
    Cell {
        element: Id,
        attribute: Id,
    },
    Column {
        qualifier: Id,
        attribute: Id,
    },
    Table {
        qualifier: Id,
        table: Id,
        attribute: Id,
    },
}

impl Target {
    pub fn attribute(self) -> Id {
        match self {
            Self::Cell { attribute, .. }
            | Self::Column { attribute, .. }
            | Self::Table { attribute, .. } => attribute,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formula {
    pub source: String,
    pub automatic: bool,
}
