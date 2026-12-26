//! Positions in missions that are written as the name of a place on the map.

use crate::pack::{Entry, Id};
use crate::problem::{Item, NAME_PATTERN, hint};
use crate::quantity::Point;
use crate::shape::Finding;
use crate::tree::{Data, Node};
use crate::{IndexMap, Map};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use std::borrow::Cow;
use std::collections::BTreeMap;
use toml::Value;

/// Schema of a position in the file of a mission. The loader replaces names by coordinates, so that a loaded mission contains only these.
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

/// Entry of a table at a path of keys.
fn entry<'a>(node: &'a mut Node, path: &[&str]) -> Option<&'a mut Node> {
    path.iter().try_fold(node, |node, key| node.table_mut()?.get_mut(*key))
}

/// Everything in the content of a mission that is a position.
fn positions(mission: &mut Node) -> Vec<(Item, &mut Node)> {
    let mut found = vec![];
    let Some(tables) = mission.table_mut() else { return found };
    for (table, content) in tables {
        let path: &[&str] = match table.as_str() {
            "units" => &["start", "at"],
            "zones" => &["at"],
            "objectives" => &["mark", "at"],
            "routes" => &["points"],
            _ => continue,
        };
        for (name, content) in content.table_mut().into_iter().flatten() {
            let item = path.iter().fold(Item::default().key(table).key(name), |item, key| item.key(key));
            if table != "routes" {
                found.extend(entry(content, path).map(|node| (item, node)));
            } else if let Some(Node { data: Data::Array(points), .. }) = entry(content, path) {
                found.extend(points.iter_mut().enumerate().map(|(i, p)| (item.index(i), p)));
            }
        }
    }
    found
}

/// Replaces the names of places in the content of a mission by their coordinates. On an unknown map, which is a mistake of its own, every name stands for the center.
pub(crate) fn resolve(mission: &mut Node, maps: &BTreeMap<Id, Entry<Map>>) -> Vec<Finding> {
    let map = entry(mission, &["map"]).and_then(|m| maps.get(&Id::from(m.text()?)));
    let known: Option<&IndexMap<String, Point>> = map.map(|m| &m.value.places);
    let mut findings = vec![];
    for (item, node) in positions(mission) {
        let Some(name) = node.text() else { continue };
        let point = match known {
            Some(places) => match places.get(name) {
                Some(point) => *point,
                None => {
                    let message = format!("the map has no place \"{name}\"; {}", hint(name, places.keys().map(String::as_str)));
                    findings.push(Finding { item, origin: node.origin.clone(), message });
                    continue;
                }
            },
            None => Point::default(),
        };
        let number = |value: f64| Node { data: Data::Value(Value::Float(value)), origin: node.origin.clone() };
        node.data = Data::Array(vec![number(point.east), number(point.north)]);
    }
    findings
}
