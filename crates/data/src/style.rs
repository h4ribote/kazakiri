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
    pub houses: IndexMap<String, House>,
    /// Width of the narrowest and of the widest plot along a street.
    #[schemars(extend("least" = "5m", "rising" = ""))]
    pub plot: [Length; 2],
    /// Smallest and largest distance of the houses from the edge of the street.
    #[schemars(extend("least" = "0m", "rising" = ""))]
    pub setback: [Length; 2],
    /// Surface of the ground around the houses.
    #[serde(default)]
    pub yard: Option<Id>,
    /// Walls and fences around the plots.
    #[serde(default)]
    pub fences: IndexMap<String, Border>,
    /// Plants on the plots.
    #[serde(default)]
    pub garden: Growths,
    /// Things that stand along the streets, such as lamps.
    #[serde(default)]
    pub furniture: IndexMap<String, Furniture>,
    /// Composition in the middle of the town, such as a square with a church.
    #[serde(default)]
    pub center: Option<Id>,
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
}

fn one() -> f64 {
    1.0
}

fn everywhere() -> [f64; 2] {
    [0.0, 1.0]
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Furniture {
    pub prop: Id,
    #[schemars(extend("least" = "5m"))]
    pub spacing: Length,
}
