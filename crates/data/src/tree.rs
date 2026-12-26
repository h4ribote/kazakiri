//! TOML content that remembers the file and line of every entry, also after definitions have been combined.

use crate::IndexMap;
use crate::problem::{Item, Problem, Step};
use std::path::PathBuf;
use std::sync::Arc;
use toml::de::{DeTable, DeValue};
use toml::{Spanned, Value};

/// A file of a pack.
#[derive(Debug)]
pub struct Source {
    pub path: PathBuf,
    pub pack: String,
}

#[derive(Clone, Debug)]
pub struct Origin {
    pub file: Arc<Source>,
    /// Counted from 1.
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub data: Data,
    /// Where the entry is written, or for a table from which something was removed, where that is written.
    pub origin: Origin,
}

pub type Entries = IndexMap<String, Node>;

#[derive(Clone, Debug)]
pub enum Data {
    Table(Entries),
    Array(Vec<Node>),
    /// Anything but tables and arrays.
    Value(Value),
}

/// Offsets of the line starts of a file.
struct Reader {
    file: Arc<Source>,
    lines: Vec<usize>,
    problems: Vec<Problem>,
}

impl Reader {
    fn line(&self, offset: usize) -> usize {
        self.lines.partition_point(|start| *start <= offset)
    }

    fn table(&mut self, table: DeTable, item: &Item) -> Data {
        let entry = |(key, value): (Spanned<std::borrow::Cow<str>>, Spanned<DeValue>)| {
            let offset = key.span().start;
            let key = key.into_inner().into_owned();
            let node = self.node(value.into_inner(), offset, &item.key(&key));
            (key, node)
        };
        Data::Table(table.into_iter().map(entry).collect())
    }

    fn node(&mut self, value: DeValue, offset: usize, item: &Item) -> Node {
        let data = match value {
            DeValue::Table(table) => self.table(table, item),
            DeValue::Array(list) => {
                let entry = |(i, value): (usize, Spanned<DeValue>)| {
                    let offset = value.span().start;
                    self.node(value.into_inner(), offset, &item.index(i))
                };
                Data::Array(list.into_iter().enumerate().map(entry).collect())
            }
            DeValue::String(text) => Data::Value(Value::String(text.into_owned())),
            DeValue::Boolean(b) => Data::Value(Value::Boolean(b)),
            DeValue::Datetime(d) => Data::Value(Value::Datetime(d)),
            DeValue::Float(number) => Data::Value(Value::Float(number.as_str().parse().unwrap_or(f64::NAN))),
            DeValue::Integer(number) => Data::Value(Value::Integer(i64::from_str_radix(number.as_str(), number.radix()).unwrap_or_else(|_| {
                let problem = Problem { line: Some(self.line(offset)), item: item.clone(), ..Problem::file(&self.file.path, format!("the number {number} is too large")) };
                self.problems.push(problem);
                0
            }))),
        };
        Node { data, origin: Origin { file: self.file.clone(), line: self.line(offset) } }
    }
}

impl Node {
    /// Reads the text of a file, or finds all of its syntax errors.
    pub fn parse(file: &Arc<Source>, text: &str) -> Result<Node, Vec<Problem>> {
        let lines = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let mut reader = Reader { file: file.clone(), lines, problems: vec![] };
        let (table, errors) = DeTable::parse_recoverable(text);
        if !errors.is_empty() {
            let problem = |e: &toml::de::Error| Problem { line: e.span().map(|s| reader.line(s.start)), ..Problem::file(&file.path, e.message()) };
            return Err(errors.iter().map(problem).collect());
        }
        let data = reader.table(table.into_inner(), &Item::default());
        if reader.problems.is_empty() { Ok(Node { data, origin: Origin { file: file.clone(), line: 1 } }) } else { Err(reader.problems) }
    }

    pub fn table(&self) -> Option<&Entries> {
        match &self.data {
            Data::Table(t) => Some(t),
            _ => None,
        }
    }

    pub fn table_mut(&mut self) -> Option<&mut Entries> {
        match &mut self.data {
            Data::Table(t) => Some(t),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match &self.data {
            Data::Value(Value::String(text)) => Some(text),
            _ => None,
        }
    }

    pub fn flag(&self) -> Option<bool> {
        match &self.data {
            Data::Value(Value::Boolean(b)) => Some(*b),
            _ => None,
        }
    }

    pub fn to_value(&self) -> Value {
        match &self.data {
            Data::Table(t) => Value::Table(t.iter().map(|(key, node)| (key.clone(), node.to_value())).collect()),
            Data::Array(list) => Value::Array(list.iter().map(Node::to_value).collect()),
            Data::Value(value) => value.clone(),
        }
    }

    /// The entry at a path, or the last one on the way to it that exists.
    pub fn find(&self, item: &Item) -> &Node {
        let mut node = self;
        for step in &item.0 {
            let next = match (step, &node.data) {
                (Step::Key(key), Data::Table(t)) => t.get(key),
                (Step::Index(i), Data::Array(list)) => list.get(*i),
                _ => None,
            };
            let Some(next) = next else { break };
            node = next;
        }
        node
    }

    /// What the entry is, in words.
    pub fn describe(&self) -> String {
        match &self.data {
            Data::Table(_) => "a table".into(),
            Data::Array(_) => "a list".into(),
            Data::Value(Value::String(text)) => format!("the text {text:?}"),
            Data::Value(Value::Datetime(d)) => format!("the date {d}"),
            Data::Value(value) => value.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Node, Vec<Problem>> {
        Node::parse(&Arc::new(Source { path: "x.toml".into(), pack: "x".into() }), text)
    }

    #[test]
    fn entries_know_their_line() {
        let node = parse("a = 1\n\n[b.c]\nd = [\n  0x10,\n  \"x\",\n]\n").unwrap();
        let d = Item::default().key("b").key("c").key("d");
        let line = |item: &Item| node.find(item).origin.line;
        assert_eq!((line(&Item::default().key("a")), line(&Item::default().key("b").key("c")), line(&d), line(&d.index(1))), (1, 3, 4, 6));
        assert_eq!(node.to_value()["b"]["c"]["d"][0], Value::Integer(16));
        assert_eq!(line(&d.index(7).key("e")), 4, "a missing entry is reported at its surroundings");
    }

    #[test]
    fn all_syntax_errors_are_found() {
        let problems = parse("a = \nb = 2\nb = 3\nc = 99999999999999999999\n").unwrap_err();
        assert_eq!(problems.iter().map(|p| p.line).collect::<Vec<_>>(), [Some(1), Some(3)]);
        assert!(parse("c = 99999999999999999999").unwrap_err()[0].to_string().starts_with("x.toml:1: c: the number"));
    }
}
