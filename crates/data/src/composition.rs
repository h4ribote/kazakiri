//! Compositions: groups of props that belong together, such as a farm or a radar station.
//!
//! Positions in them are `[right, ahead]` from the middle of the group.

use crate::quantity::{Angle, Length, Point};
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

/// Level ground around the middle.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pad {
    #[schemars(extend("above" = "0m"))]
    pub radius: Length,
    /// Distance over which it passes into the ground around it.
    #[schemars(extend("above" = "0m"))]
    pub blend: Length,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Floor {
    pub surface: Id,
    /// Corners in order around a convex area.
    #[schemars(length(min = 3))]
    pub outline: Vec<Point>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub prop: Id,
    pub at: Point,
    /// Clockwise from the direction of the group.
    #[serde(default)]
    pub heading: Angle,
    /// Height above the ground, for what stands on something else.
    #[serde(default)]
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
    #[schemars(length(min = 2))]
    pub points: Vec<Point>,
    /// Distance between the props or plants. A prop with a `joint` needs none, because its pieces are set end to end.
    #[serde(default)]
    #[schemars(extend("least" = "0.5m"))]
    pub spacing: Option<Length>,
}
