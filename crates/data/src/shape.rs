//! Comparing content with the schema of its type. Unlike reading it into the type, this finds all mistakes at once and knows the exact place of each one.

use crate::problem::{Item, Step, hint, list, similar};
use crate::quantity;
use crate::schema;
use crate::tree::{Data, Entries, Node, Origin};
use regex_lite::Regex;
use schemars::JsonSchema;
use serde_json::Value;
use std::collections::BTreeMap;

/// Schema of a type, prepared for comparisons.
pub struct Shape {
    root: Value,
    patterns: BTreeMap<String, Regex>,
}

/// A mistake at an entry.
pub struct Finding {
    pub item: Item,
    pub origin: Origin,
    pub message: String,
}

/// What came out of combining definitions so far.
#[derive(Default)]
pub struct Merging {
    pub findings: Vec<Finding>,
    /// Entries that one of the files has removed.
    removed: Vec<Item>,
}

impl Merging {
    /// State with which a definition continues from its parent, whose mistakes are reported already.
    pub fn inherited(&self) -> Merging {
        Merging { findings: vec![], removed: self.removed.clone() }
    }
}

/// Properties of a table in a schema.
fn properties(form: &Value) -> impl Iterator<Item = (&str, &Value)> {
    form["properties"].as_object().into_iter().flatten().map(|(k, v)| (k.as_str(), v))
}

fn required(form: &Value) -> impl Iterator<Item = &str> {
    form["required"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// Name of the entry that tells the forms of a table apart, such as `type`.
fn tag<'a>(forms: &[&'a Value]) -> Option<&'a str> {
    let constants = |form: &'a Value| properties(form).filter(|(_, v)| v.get("const").is_some()).map(|(k, _)| k);
    let first = *forms.first()?;
    constants(first).find(|key| forms.iter().all(|f| constants(f).any(|k| k == *key)))
}

/// The only entry of a form whose name decides about it, such as `destroyed = [...]`.
fn variant(form: &Value) -> Option<&str> {
    let mut names = properties(form).map(|(k, _)| k);
    let name = names.next()?;
    (names.next().is_none() && required(form).eq([name]) && form["properties"][name].get("const").is_none()).then_some(name)
}

fn tables<'a>(forms: &[&'a Value]) -> Vec<&'a Value> {
    forms.iter().copied().filter(|f| f["type"] == "object").collect()
}

/// Whether a form has a place for every entry of a table.
fn fits(form: &Value, table: &Entries) -> bool {
    form["additionalProperties"].is_object() || table.keys().all(|key| form["properties"].get(key).is_some())
}

/// How badly a form explains the entries of a table. Misspelled entries count less than foreign ones.
fn strangeness(form: &Value, table: &Entries) -> usize {
    if fits(form, table) {
        return 0;
    }
    let names = || properties(form).map(|(k, _)| k);
    let unknown = table.keys().filter(|key| !names().any(|n| n == *key));
    unknown.map(|key| if similar(key, names()).is_empty() { 2 } else { 1 }).sum()
}

/// Whether the schema allows the type of a node.
fn accepts(form: &Value, node: &Node) -> bool {
    let kinds: &[&str] = match &node.data {
        Data::Table(_) => &["object"],
        Data::Array(_) => &["array"],
        Data::Value(toml::Value::String(_)) => &["string"],
        Data::Value(toml::Value::Integer(_)) => &["integer", "number"],
        Data::Value(toml::Value::Float(_)) => &["number"],
        Data::Value(toml::Value::Boolean(_)) => &["boolean"],
        Data::Value(_) => &[],
    };
    match form.get("type") {
        Some(Value::String(kind)) => kinds.contains(&kind.as_str()),
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).any(|kind| kinds.contains(&kind)),
        _ => true,
    }
}

/// What a schema asks for, in words.
fn expectation(form: &Value) -> String {
    if form["format"] == "color" {
        return "a color as \"#rrggbb\"".into();
    }
    if let (Some(_), Some(text)) = (form.get("pattern"), form["description"].as_str()) {
        return text[..1].to_lowercase() + &text[1..];
    }
    let kind = form["type"].as_str().or_else(|| form["type"].as_array()?.iter().filter_map(Value::as_str).find(|k| *k != "null"));
    match kind {
        Some("object") => "a table",
        Some("array") => "a list",
        Some("string") => "text",
        Some("integer") => "a whole number",
        Some("number") => "a number",
        Some("boolean") => "true or false",
        _ => "something else",
    }
    .into()
}

fn mismatch(forms: &[&Value], node: &Node) -> String {
    let mut wanted: Vec<String> = forms.iter().map(|f| expectation(f)).collect();
    wanted.dedup();
    let combines = matches!(node.data, Data::Array(_)) && tables(forms).into_iter().filter_map(variant).any(|v| v == "all");
    let advice = if combines { "; combine several with { all = [...] } or { any = [...] }" } else { "" };
    format!("expected {}, found {}{advice}", wanted.join(" or "), node.describe())
}

/// Rule for the order of two values.
pub fn order(rising: &str) -> &'static str {
    if rising == "strictly" { "the second value must be above the first" } else { "the second value must not be below the first" }
}

/// Allowed range of a value in words, such as "above 0 and at most 90".
pub fn range(above: Option<&str>, least: Option<&str>, most: Option<&str>) -> String {
    match (above, least, most) {
        (_, Some(least), Some(most)) => format!("between {least} and {most}"),
        (Some(above), _, Some(most)) => format!("above {above} and at most {most}"),
        (Some(above), _, None) => format!("above {above}"),
        (None, Some(least), None) => format!("at least {least}"),
        (None, None, Some(most)) => format!("at most {most}"),
        (None, None, None) => "a number".into(),
    }
}

impl Shape {
    pub fn new<T: JsonSchema>() -> Shape {
        fn collect(schema: &Value, patterns: &mut BTreeMap<String, Regex>) {
            if let Some(pattern) = schema.get("pattern").and_then(Value::as_str) {
                patterns.entry(pattern.to_string()).or_insert_with(|| Regex::new(pattern).expect("schemas contain valid patterns"));
            }
            match schema {
                Value::Object(o) => o.values().for_each(|v| collect(v, patterns)),
                Value::Array(list) => list.iter().for_each(|v| collect(v, patterns)),
                _ => {}
            }
        }
        let root = schema::complete::<T>();
        let mut patterns = BTreeMap::new();
        collect(&root, &mut patterns);
        Shape { root, patterns }
    }

    /// Mistakes of a definition. A partial one may lack entries, because others complete it.
    pub fn check(&self, node: &Node, partial: bool) -> Vec<Finding> {
        let mut check = Check { shape: self, top: node, partial, findings: vec![] };
        check.value(node, &self.root, &Item::default());
        check.findings
    }

    /// Lays `over` on top of `base`. Tables are combined entry by entry unless they change to another form, everything else is replaced, and `{ remove = true }` deletes an entry.
    pub fn merge(&self, base: &mut Node, over: Node, merging: &mut Merging) {
        self.combine(base, over, &self.root, &Item::default(), merging);
    }

    /// Number of entries at the top that the type knows.
    pub fn familiar(&self, node: &Node) -> usize {
        node.table().map_or(0, |t| t.keys().filter(|key| self.root["properties"].get(key).is_some()).count())
    }

    fn matches(&self, pattern: &Value, text: &str) -> bool {
        pattern.as_str().and_then(|p| self.patterns.get(p)).is_none_or(|p| p.is_match(text))
    }

    /// Schema of an entry of a table.
    fn entry<'a>(&'a self, schema: &'a Value, table: &Entries, key: &str) -> &'a Value {
        let forms = tables(&schema::forms(&self.root, schema));
        let form = match tag(&forms) {
            Some(tag) => forms.iter().find(|f| table.get(tag).and_then(Node::text) == f["properties"][tag]["const"].as_str()),
            None => forms.iter().find(|f| fits(f, table)),
        };
        // An unfinished table does not tell its form; any form with such an entry describes it well enough.
        let form = form.or_else(|| forms.iter().find(|f| f["properties"].get(key).is_some()));
        form.map_or(&Value::Null, |f| f["properties"].get(key).unwrap_or(&f["additionalProperties"]))
    }

    fn same_form(&self, schema: &Value, old: &Entries, new: &Entries) -> bool {
        let forms = tables(&schema::forms(&self.root, schema));
        if let Some(tag) = tag(&forms) {
            return match (old.get(tag), new.get(tag)) {
                (Some(old), Some(new)) => old.text() == new.text(),
                _ => true,
            };
        }
        let own = forms.iter().find(|f| fits(f, old));
        own.is_none_or(|own| forms.iter().all(|f| strangeness(own, new) <= strangeness(f, new)))
    }

    fn combine(&self, base: &mut Node, over: Node, schema: &Value, item: &Item, merging: &mut Merging) {
        let (Some(table), Data::Table(new)) = (base.table_mut(), over.data) else { return };
        let mut removal = None;
        for (key, value) in new {
            let at = item.key(&key);
            let removes = value.table().and_then(|t| Some((t.len(), t.get("remove")?.flag())));
            match removes {
                Some((1, Some(true))) => {
                    if table.shift_remove(&key).is_some() {
                        removal = Some(value.origin);
                        merging.removed.push(at);
                    } else if !merging.removed.contains(&at) {
                        let message = format!("there is no \"{key}\" to remove; {}", hint(&key, table.keys().map(String::as_str)));
                        merging.findings.push(Finding { item: at, origin: value.origin, message });
                    }
                    continue;
                }
                Some(_) => {
                    merging.findings.push(Finding { item: at, origin: value.origin, message: "an entry is removed with exactly { remove = true }".into() });
                    continue;
                }
                None => {}
            }
            let schema = self.entry(schema, table, &key);
            match table.get_mut(&key) {
                Some(old) if let (Some(a), Some(b)) = (old.table(), value.table()) && self.same_form(schema, a, b) => self.combine(old, value, schema, &at, merging),
                _ => {
                    table.insert(key, value);
                }
            }
        }
        if let Some(origin) = removal {
            base.origin = origin;
        }
    }
}

struct Check<'a> {
    shape: &'a Shape,
    /// The whole definition.
    top: &'a Node,
    partial: bool,
    findings: Vec<Finding>,
}

impl<'a> Check<'a> {
    fn report(&mut self, node: &Node, item: &Item, message: impl Into<String>) {
        self.findings.push(Finding { item: item.clone(), origin: node.origin.clone(), message: message.into() });
    }

    fn value(&mut self, node: &Node, schema: &'a Value, item: &Item) {
        let forms = schema::forms(&self.shape.root, schema);
        let fitting: Vec<&Value> = forms.iter().copied().filter(|f| accepts(f, node)).collect();
        let before = self.findings.len();
        match &node.data {
            Data::Value(toml::Value::String(text)) => self.text(node, text, &forms, &fitting, item),
            _ if fitting.is_empty() => self.report(node, item, mismatch(&forms, node)),
            Data::Table(table) => self.table(node, table, &fitting, item),
            Data::Array(list) => self.list(node, list, fitting[0], item),
            Data::Value(value) => self.number(node, value, fitting[0], item),
        }
        if self.findings.len() == before {
            self.quantities(node, schema, item);
        }
    }

    /// Compares a quantity, or a list of them, with the limits that the entry itself sets. They are written with units, because schemas have no words for that.
    fn quantities(&mut self, node: &Node, schema: &Value, item: &Item) {
        let limit = |key: &str| schema.get(key).and_then(Value::as_str);
        let value = |text: &str| quantity::measure(text).map(|m| m.0);
        let (above, least, most) = (limit("above"), limit("least"), limit("most"));
        let mut one = |node: &Node, item: &Item| {
            let Some((text, v)) = node.text().and_then(|t| Some((t, value(t)?))) else { return };
            let beyond = |limit: Option<&str>, wrong: fn(&f64, &f64) -> bool| limit.and_then(value).is_some_and(|l| wrong(&v, &l));
            if beyond(above, f64::le) || beyond(least, f64::lt) || beyond(most, f64::gt) {
                self.report(node, item, format!("\"{text}\" is out of range; the value must be {}", range(above, least, most)));
            }
        };
        let Data::Array(list) = &node.data else { return one(node, item) };
        list.iter().enumerate().for_each(|(i, entry)| one(entry, &item.index(i)));
        let Some(rising) = limit("rising") else { return };
        if let [Some(first), Some(second)] = [0, 1].map(|i| list.get(i).and_then(Node::text))
            && let (Some(a), Some(b)) = (value(first), value(second))
            && (b < a || (b == a && rising == "strictly"))
        {
            self.report(node, item, format!("{}, found \"{first}\" and \"{second}\"", order(rising)));
        }
    }

    fn text(&mut self, node: &Node, text: &str, forms: &[&Value], fitting: &[&'a Value], item: &Item) {
        let names = |form: &&'a Value| form["enum"].as_array().into_iter().flatten().chain(form.get("const")).filter_map(Value::as_str).collect::<Vec<_>>();
        let known: Vec<&str> = fitting.iter().flat_map(names).collect();
        let free = |form: &&Value| form.get("enum").is_none() && form.get("const").is_none() && self.shape.matches(&form["pattern"], text);
        if known.contains(&text) || fitting.iter().any(free) {
            return;
        }
        let variants: Vec<&str> = tables(forms).into_iter().filter_map(variant).collect();
        let message = if variants.contains(&text) {
            format!("\"{text}\" needs a value and is written as {{ {text} = ... }}")
        } else if !known.is_empty() || !variants.is_empty() {
            format!("unknown name \"{text}\"; {}", hint(text, known.into_iter().chain(variants)))
        } else {
            mismatch(forms, node)
        };
        self.report(node, item, message);
    }

    fn number(&mut self, node: &Node, value: &toml::Value, form: &Value, item: &Item) {
        let Some(number) = value.as_float().or_else(|| value.as_integer().map(|v| v as f64)) else { return };
        // Limits of the type count only where they are exceeded.
        let (low, high) = match form["format"].as_str() {
            Some("uint32") => (0.0, u32::MAX as f64),
            Some("int32") => (i32::MIN as f64, i32::MAX as f64),
            _ => (f64::MIN, f64::MAX),
        };
        let above = form["exclusiveMinimum"].as_f64();
        let least = form["minimum"].as_f64().or((number < low).then_some(low));
        let most = form["maximum"].as_f64().or((number > high).then_some(high));
        if !number.is_finite() {
            self.report(node, item, format!("expected a finite number, found {value}"));
        } else if above.is_some_and(|l| number <= l) || least.is_some_and(|l| number < l) || most.is_some_and(|l| number > l) {
            let [above, least, most] = [above, least, most].map(|l| l.map(|l| l.to_string()));
            let shown = if number.abs() < 1e15 { value.to_string() } else { format!("{number:e}") };
            self.report(node, item, format!("{shown} is out of range; the value must be {}", range(above.as_deref(), least.as_deref(), most.as_deref())));
        }
    }

    fn list(&mut self, node: &Node, entries: &[Node], form: &'a Value, item: &Item) {
        let count = |key: &str| form[key].as_u64().map(|n| n as usize);
        let (least, most) = (count("minItems").unwrap_or(0), count("maxItems").unwrap_or(usize::MAX));
        if !(least..=most).contains(&entries.len()) {
            let wanted = match most {
                _ if least == most => format!("{least}"),
                usize::MAX => format!("at least {least}"),
                _ => format!("between {least} and {most}"),
            };
            let what = if least == 1 { "value" } else { "values" };
            self.report(node, item, format!("expected {wanted} {what}, found {}", entries.len()));
        }
        if let Some(schema) = form.get("items") {
            entries.iter().enumerate().for_each(|(i, entry)| self.value(entry, schema, &item.index(i)));
        }
    }

    fn table(&mut self, node: &Node, table: &Entries, forms: &[&'a Value], item: &Item) {
        if let Some(tag) = tag(forms) {
            let name = |form: &'a Value| form["properties"][tag]["const"].as_str().unwrap_or_default();
            let known: Vec<&str> = forms.iter().map(|f| name(f)).collect();
            return match table.get(tag) {
                Some(chosen) => match forms.iter().find(|f| chosen.text() == Some(name(f))) {
                    Some(form) => self.entries(node, table, form, item),
                    None => {
                        let message = match chosen.text() {
                            Some(text) => format!("unknown name \"{text}\"; {}", hint(text, known)),
                            None => format!("expected a name, found {}; {}", chosen.describe(), list(&known)),
                        };
                        self.report(chosen, &item.key(tag), message);
                    }
                },
                None if self.partial => self.closest(node, table, forms, item),
                None => match similar(tag, table.keys().map(String::as_str)).first() {
                    Some(wrong) => self.report(&table[*wrong], &item.key(wrong), format!("unknown name \"{wrong}\"; did you mean \"{tag}\"?")),
                    None => {
                        // Without quotes, a dot in a name opens a table inside of another one.
                        let inner = table.iter().find(|(_, v)| v.table().is_some_and(|t| t.contains_key(tag))).map(|(key, _)| key);
                        let message = match (inner, item.0.last()) {
                            (Some(inner), Some(Step::Key(outer))) => format!("\"{tag}\" is missing; a name with a dot is written in quotes, as in \"{outer}.{inner}\""),
                            _ => format!("\"{tag}\" is missing; {}", list(&known)),
                        };
                        self.report(node, item, message);
                    }
                },
            };
        }
        let variants: Vec<&str> = forms.iter().filter_map(|f| variant(f)).collect();
        if forms.len() < 2 || variants.len() < forms.len() {
            return self.closest(node, table, forms, item);
        }
        let unknown: Vec<_> = table.iter().filter(|(key, _)| !variants.contains(&key.as_str())).collect();
        for (key, value) in &unknown {
            self.report(value, &item.key(key), format!("unknown name \"{key}\"; {}", hint(key, variants.iter().copied())));
        }
        match table.len() {
            _ if !unknown.is_empty() => {}
            0 if self.partial => {}
            0 => self.report(node, item, format!("one entry is missing; {}", list(&variants))),
            1 => {
                let chosen = forms.iter().find(|f| fits(f, table)).expect("the only entry names a form");
                self.entries(node, table, chosen, item);
            }
            _ => {
                let message = format!("only one entry is allowed, found {}", table.keys().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(" and "));
                // An entry that another file adds to an inherited table is the one too many.
                match table.iter().find(|(_, n)| n.origin.file.path != node.origin.file.path) {
                    Some((key, added)) => self.report(added, &item.key(key), message),
                    None => self.report(node, item, message),
                }
            }
        }
    }

    /// Compares with the form whose entries resemble those of the table most.
    fn closest(&mut self, node: &Node, table: &Entries, forms: &[&'a Value], item: &Item) {
        let missing = |form: &Value| required(form).filter(|name| !table.contains_key(*name)).count();
        if let Some(form) = forms.iter().min_by_key(|f| strangeness(f, table) + missing(f)) {
            self.entries(node, table, form, item);
        }
    }

    fn entries(&mut self, node: &Node, table: &Entries, form: &'a Value, item: &Item) {
        if let Some(most) = form["maxProperties"].as_u64().filter(|most| table.len() as u64 > *most) {
            self.report(node, item, format!("expected at most {most} entries, found {}", table.len()));
        }
        let mut meant = vec![];
        for (key, value) in table {
            let at = item.key(key);
            if let Some(schema) = form["properties"].get(key) {
                self.value(value, schema, &at);
            } else if form["additionalProperties"].is_object() {
                let names = &form["propertyNames"];
                if !self.shape.matches(&names["pattern"], key) {
                    self.report(value, &at, format!("\"{key}\" is not a valid name; expected {}", names["description"].as_str().unwrap_or_default()));
                }
                self.value(value, &form["additionalProperties"], &at);
            } else if form["additionalProperties"] == false {
                let all: Vec<&str> = properties(form).map(|(k, _)| k).collect();
                // Entries of the top of the file end up in the last table when they are written below its heading, unless the file has the same entry at its top already.
                let written = self.top.table().and_then(|t| t.get(key)).is_some_and(|n| n.origin.file.path == value.origin.file.path);
                let top = !item.0.is_empty() && !written && self.shape.root["properties"].get(key).is_some();
                let hint = if top { "it belongs to the top of the file, above the first [table]".into() } else { hint(key, all.iter().copied()) };
                self.report(value, &at, format!("unknown name \"{key}\"; {hint}"));
                meant.extend(similar(key, all));
            }
        }
        if self.partial {
            return;
        }
        // A misspelled entry is not reported as missing once more.
        for name in required(form).filter(|name| !table.contains_key(*name) && !meant.contains(name)) {
            self.report(node, item, format!("\"{name}\" is missing"));
        }
    }
}
