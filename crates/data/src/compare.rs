//! Limits of comparisons in the logic of units, which have the kind of quantity that their input carries.

use crate::problem::Item;
use crate::quantity::{Dimension, LENGTH, SPEED, TIME, measure};
use crate::shape::Finding;
use crate::tree::{Entries, Node};

/// Finds limits with a unit that does not fit the input. Plain numbers fit everything.
pub fn check(unit: &Node) -> Vec<Finding> {
    let Some(logic) = unit.table().and_then(|u| u.get("logic")?.table()) else { return vec![] };
    let mut found = vec![];
    for (name, block) in logic {
        let Some(input) = entry(block, "input").filter(|_| entry(block, "block") == Some("compare")) else { continue };
        let Some(wanted) = dimension(logic, input, &mut vec![]) else { continue };
        for limit in ["above", "below"] {
            let Some(node) = block.table().and_then(|b| b.get(limit)) else { continue };
            let Some((text, (_, given))) = node.text().and_then(|t| Some((t, measure(t)?))) else { continue };
            if given.si != wanted.si {
                let message = format!("\"{text}\" is {}, but \"{input}\" is {}; write the limit like \"{}\", or as a plain number in {}", given.name, wanted.name, wanted.example, wanted.si);
                found.push(Finding { item: Item::default().key("logic").key(name).key(limit), origin: node.origin.clone(), message });
            }
        }
    }
    found
}

fn entry<'a>(block: &'a Node, key: &str) -> Option<&'a str> {
    block.table()?.get(key)?.text()
}

/// What the number of a signal measures. Unknown signals and those without a number give nothing.
fn dimension(logic: &Entries, signal: &str, seen: &mut Vec<String>) -> Option<&'static Dimension> {
    match signal {
        "self.time" => return Some(&TIME),
        "self.altitude" | "self.height" => return Some(&LENGTH),
        "self.speed" => return Some(&SPEED),
        _ => {}
    }
    if seen.iter().any(|s| s == signal) {
        return None;
    }
    seen.push(signal.to_string());
    let block = logic.get(signal)?;
    let mut through = |input: Option<&str>| dimension(logic, input?, seen);
    match entry(block, "block")? {
        "range" => Some(&LENGTH),
        "hold" => through(entry(block, "input")),
        "when" => through(entry(block, "then")).or_else(|| through(entry(block, "otherwise"))),
        "select" => match &block.table()?.get("first")?.data {
            crate::tree::Data::Array(inputs) => inputs.iter().find_map(|i| through(i.text())),
            _ => None,
        },
        _ => None,
    }
}
