//! Compositions: groups of props that belong together, such as a farm or a radar station.
//!
//! Positions in them are `[right, ahead]` from the middle of the group.

use crate::quantity::{Angle, Length, Offset, Point};
use crate::{Id, IndexMap, Text};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Composition {
    pub name: Text,
    /// Levels the ground, so that everything stands at the same height.
    #[serde(default)]
    pub pad: Option<Pad>,
    /// Paved or otherwise covered ground.
    #[serde(default)]
    pub floors: IndexMap<String, Floor>,
    #[serde(default)]
    pub props: IndexMap<String, Piece>,
    /// Walls, fences and rows of props or plants.
    #[serde(default)]
    pub lines: IndexMap<String, Row>,
}

impl Composition {
    /// Places of all parts with the kind and the name of each of them.
    pub(crate) fn points(&self) -> impl Iterator<Item = (String, Point)> {
        let floors = self.floors.iter().flat_map(|(name, f)| f.outline.iter().map(move |p| (format!("floor \"{name}\""), *p)));
        let props = self.props.iter().map(|(name, p)| (format!("prop \"{name}\""), p.at));
        let lines = self.lines.iter().flat_map(|(name, l)| l.points.iter().map(move |p| (format!("line \"{name}\""), *p)));
        floors.chain(props).chain(lines)
    }
}

/// Level ground around the middle.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pad {
    #[schemars(extend("above" = "0m", "most" = "2km"))]
    pub radius: Length,
    /// Distance over which it passes into the ground around it.
    #[schemars(extend("least" = "1m", "most" = "2km"))]
    pub blend: Length,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Floor {
    pub surface: Id,
    /// Corners in order around a convex area.
    #[schemars(with = "Vec<Offset>", length(min = 3, max = 500))]
    pub outline: Vec<Point>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub prop: Id,
    #[schemars(with = "Offset")]
    pub at: Point,
    /// Clockwise from the direction of the group.
    #[serde(default)]
    pub heading: Angle,
    /// Height above the ground, for what stands on something else.
    #[serde(default)]
    #[schemars(extend("least" = "-1km", "most" = "1km"))]
    pub height: Length,
    #[serde(default = "one")]
    #[schemars(range(min = 0.1, max = 10.0))]
    pub scale: f64,
}

fn one() -> f64 {
    1.0
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Row {
    #[serde(default)]
    pub prop: Option<Id>,
    #[serde(default)]
    pub plant: Option<Id>,
    #[schemars(with = "Vec<Offset>", length(min = 2, max = 1000))]
    pub points: Vec<Point>,
    /// Distance between the props or plants. A prop with a `joint` needs none, because its pieces are set end to end.
    #[serde(default)]
    #[schemars(extend("least" = "0.5m"))]
    pub spacing: Option<Length>,
}
