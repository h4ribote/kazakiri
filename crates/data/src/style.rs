//! Styles: how towns and villages are built.

use crate::plant::Growths;
use crate::quantity::Length;
use crate::surface::Border;
use crate::{Id, IndexMap, Text};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub name: Text,
    /// Surface of the streets that a town adds to the roads through it.
    pub street: Id,
    /// Surface of the streets in the outer half of the town; that of the others by default.
    #[serde(default)]
    pub lane: Option<Id>,
    /// Smallest and largest distance between streets that run side by side.
    #[serde(default = "block")]
    #[schemars(extend("least" = "30m", "most" = "1km", "rising" = ""))]
    pub block: [Length; 2],
    pub houses: IndexMap<String, House>,
    /// Smallest and largest distance between neighbouring houses that do not stand in rows.
    #[schemars(extend("least" = "0m", "most" = "200m", "rising" = ""))]
    pub gap: [Length; 2],
    /// Smallest and largest distance of these houses from the edge of the street.
    #[schemars(extend("least" = "0m", "most" = "200m", "rising" = ""))]
    pub setback: [Length; 2],
    /// Smallest and largest depth of the plots behind these houses.
    #[schemars(extend("least" = "0m", "most" = "200m", "rising" = ""))]
    pub back: [Length; 2],
    /// Surface of the whole town between streets and plots.
    pub ground: Id,
    /// Surface of the plots with a fence, or of all plots if the style has no fences.
    #[serde(default)]
    pub yard: Option<Id>,
    /// Walls, fences and hedges around the plots.
    #[serde(default)]
    pub fences: IndexMap<String, Border>,
    /// Plants on the plots.
    #[serde(default)]
    pub garden: Growths,
    /// Things that belong to single houses, such as sheds and cars.
    #[serde(default)]
    pub extras: IndexMap<String, Extra>,
    /// Things that stand along the streets, such as lamps.
    #[serde(default)]
    pub furniture: IndexMap<String, Furniture>,
    /// Composition beside a road in the middle of the town, such as a square with a church. Streets lead around it, and its front faces the road.
    #[serde(default)]
    pub center: Option<Id>,
}

fn block() -> [Length; 2] {
    [Length(60.0), Length(90.0)]
}

/// Kind of house.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct House {
    pub prop: Id,
    /// How often it is chosen in proportion to the others.
    #[serde(default = "one")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub weight: f64,
    /// Nearest and farthest place at which it stands, from 0 in the middle of the town to 1 at its edge.
    #[serde(default = "everywhere")]
    #[schemars(inner(range(min = 0.0, max = 1.0)))]
    pub within: [f64; 2],
    /// Stands in a row at the edge of the street, wall to wall with its neighbours and without a plot.
    #[serde(default)]
    pub row: bool,
    /// Exact number in every town instead of a choice by chance, for example one school.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub count: Option<u32>,
}

fn one() -> f64 {
    1.0
}

fn everywhere() -> [f64; 2] {
    [0.0, 1.0]
}

/// Thing that belongs to a house.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Extra {
    pub prop: Id,
    /// Share of the houses that have it.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub share: f64,
    pub place: Spot,
}

/// Where a thing stands that belongs to a house.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    /// On the plot behind the house.
    Back,
    /// On the plot in front of the house or beside it.
    Front,
    /// Beside the roadway in front of the house, along the street.
    Street,
}

/// Props or plants along the streets.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Furniture {
    /// Its front faces the street. With `wires`, it looks along the street instead, and the wires connect it to its neighbours.
    #[serde(default)]
    pub prop: Option<Id>,
    #[serde(default)]
    pub plant: Option<Id>,
    #[schemars(extend("least" = "5m"))]
    pub spacing: Length,
    /// Nearest and farthest place at which it stands, from 0 in the middle of the town to 1 at its edge.
    #[serde(default = "everywhere")]
    #[schemars(inner(range(min = 0.0, max = 1.0)))]
    pub within: [f64; 2],
}
