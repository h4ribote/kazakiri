//! Positions in missions and maps that are written as the name of a place on the map.

use crate::pack::{Entry, Id};
use crate::problem::{Item, NAME_PATTERN, hint};
use crate::quantity::Point;
use crate::shape::Finding;
use crate::tree::{Data, Node};
use crate::{IndexMap, Map};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::BTreeMap;
use toml::Value;

/// Schema of a position that may be written as a name. The loader replaces names by coordinates, so that loaded definitions contain only these.
pub struct Place;

impl JsonSchema for Place {
    fn schema_name() -> Cow<'static, str> {
        "Place".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "[east, north], or the name of a place on the map",
            "anyOf": [generator.subschema_for::<Point>(), { "type": "string", "description": "The name of a place on the map", "pattern": NAME_PATTERN }]
        })
    }
}

/// Where the entries of a table contain positions.
struct Rule {
    table: &'static str,
    /// Keys that lead from an entry to the position.
    path: &'static [&'static str],
    /// There is a list of positions instead of a single one.
    list: bool,
}

const fn one(table: &'static str, path: &'static [&'static str]) -> Rule {
    Rule { table, path, list: false }
}

const fn many(table: &'static str, path: &'static [&'static str]) -> Rule {
    Rule { table, path, list: true }
}

const IN_MISSIONS: [Rule; 6] = [one("units", &["start", "at"]), one("units", &["orders", "beach", "at"]), one("zones", &["at"]), one("fields", &["at"]), one("objectives", &["mark", "at"]), many("routes", &["points"])];
/// Path from an action of a trigger to the position in its orders.
const IN_ACTIONS: [&str; 4] = ["order", "orders", "beach", "at"];
const IN_MAPS: [Rule; 7] = [many("roads", &["through"]), one("towns", &["at"]), one("areas", &["at"]), many("areas", &["outline"]), many("lines", &["points"]), one("groups", &["at"]), one("objects", &["at"])];

/// Entry of a table at a path of keys.
fn entry<'a>(node: &'a mut Node, path: &[&str]) -> Option<&'a mut Node> {
    path.iter().try_fold(node, |node, key| node.table_mut()?.get_mut(*key))
}

/// Position that is written as a name.
struct Name<'a> {
    item: Item,
    node: &'a mut Node,
    /// The entry measures its position from an airfield.
    relative: bool,
}

/// Everything in the content of a definition that is written as a name instead of a position.
fn names<'a>(content: &'a mut Node, rules: &[Rule]) -> Vec<Name<'a>> {
    let mut found = vec![];
    for (table, content) in content.table_mut().into_iter().flatten() {
        for (name, content) in content.table_mut().into_iter().flatten() {
            let relative = content.table().is_some_and(|t| t.contains_key("airfield"));
            // Several rules of one table concern different entries.
            for (key, node) in content.table_mut().into_iter().flatten() {
                if table == "triggers" && key == "do" {
                    if let Data::Array(actions) = &mut node.data {
                        let at = Item::default().key(table).key(name).key(key);
                        let places = actions.iter_mut().enumerate().filter_map(|(i, action)| Some((i, entry(action, &IN_ACTIONS)?))).filter(|(_, node)| node.text().is_some());
                        found.extend(places.map(|(i, node)| Name { item: IN_ACTIONS.iter().fold(at.index(i), |item, key| item.key(key)), node, relative: false }));
                    }
                    continue;
                }
                let Some(rule) = rules.iter().find(|r| r.table == table && r.path[0] == key) else { continue };
                let item = rule.path.iter().fold(Item::default().key(table).key(name), |item, key| item.key(key));
                let Some(node) = entry(node, &rule.path[1..]) else { continue };
                if !rule.list {
                    found.extend(node.text().is_some().then_some(Name { item, node, relative }));
                } else if let Data::Array(points) = &mut node.data {
                    found.extend(points.iter_mut().enumerate().filter(|(_, p)| p.text().is_some()).map(|(i, node)| Name { item: item.index(i), node, relative }));
                }
            }
        }
    }
    found
}

/// Replaces names by the coordinates of the places. An unknown name stands for the center, and so do all names without known places, where none of them is a mistake.
fn replace(content: &mut Node, rules: &[Rule], known: Option<&IndexMap<String, Point>>) -> Vec<Finding> {
    let mut findings = vec![];
    for Name { item, node, relative } in names(content, rules) {
        let name = node.text().unwrap_or_default();
        let found = known.and_then(|places| places.get(name));
        let message = match (known, found) {
            (Some(_), _) if relative => Some(format!("the place \"{name}\" cannot be used together with \"airfield\", from which positions are measured as [right, along the runway]")),
            (Some(places), None) => Some(format!("the map has no place \"{name}\"; {}", hint(name, places.keys().map(String::as_str)))),
            _ => None,
        };
        findings.extend(message.map(|message| Finding { item, origin: node.origin.clone(), message }));
        let point = found.copied().unwrap_or_default();
        let number = |value: f64| Node { data: Data::Value(Value::Float(value)), origin: node.origin.clone() };
        node.data = Data::Array(vec![number(point.east), number(point.north)]);
    }
    findings
}

/// Replaces the names in a mission. An unknown map is a mistake of its own.
pub(crate) fn resolve_mission(mission: &mut Node, maps: &BTreeMap<Id, Entry<Map>>) -> Vec<Finding> {
    let map = entry(mission, &["map"]).and_then(|m| maps.get(&Id::from(m.text()?)));
    let known: Option<IndexMap<String, Point>> = map.map(|m| m.value.places.iter().map(|(name, place)| (name.clone(), place.at())).collect());
    replace(mission, &IN_MISSIONS, known.as_ref())
}

/// Replaces the names in a map by its own places.
pub(crate) fn resolve_map(map: &mut Node) -> Vec<Finding> {
    let point = |node: &Node| Point::deserialize(node.table().and_then(|t| t.get("at")).unwrap_or(node).to_value()).ok();
    let places = map.table().and_then(|t| t.get("places")).and_then(Node::table);
    let known: IndexMap<String, Point> = places.into_iter().flatten().filter_map(|(name, place)| Some((name.clone(), point(place)?))).collect();
    replace(map, &IN_MAPS, Some(&known))
}
