//! Plants: trees and bushes, whose shape is computed instead of modelled.

use crate::quantity::Length;
use crate::{Color, IndexMap, Id, Text};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plant {
    pub name: Text,
    pub form: Form,
    /// Heights of the smallest and the largest one.
    #[schemars(extend("above" = "0m", "most" = "150m", "rising" = ""))]
    pub height: [Length; 2],
    /// Width of the crown as a share of the height.
    #[schemars(range(max = 3.0), extend("exclusiveMinimum" = 0))]
    pub width: f64,
    /// Height at which the crown begins as a share of the height.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 0.9))]
    pub crown: f64,
    /// Thickness of the trunk, which stops slow vehicles. Without one, every vehicle passes through the plant.
    #[serde(default)]
    #[schemars(extend("above" = "0m", "most" = "10m"))]
    pub trunk: Option<Length>,
    /// Colors of the darkest and the brightest one.
    pub leaves: [Color; 2],
    #[serde(default = "bark")]
    pub bark: Color,
    /// Share of a line of sight that the crown stops.
    #[serde(default = "opacity")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub opacity: f64,
}

fn bark() -> Color {
    Color::hex(0x5a4a3a)
}

fn opacity() -> f64 {
    0.7
}

/// Outline of the crown.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    /// Widest at the bottom and pointed at the top, like a spruce.
    Cone,
    /// Round, like an olive tree or a bush.
    Ball,
    /// Widest in the lower half and pointed at both ends, like a cypress.
    Spindle,
    /// Flat above a high trunk, like a stone pine.
    Umbrella,
    /// Leaves that hang from the top of a bare trunk.
    Palm,
    /// Narrow with a blunt top and leaves almost down to the ground, like a poplar.
    Column,
    /// Thin leaves in separate layers around a trunk that shows between them, like a birch.
    Loose,
    /// Several low humps without a trunk, like macchia.
    Thicket,
    /// Upright blades without a crown, like reed.
    Blades,
    /// Low wall of leaves between two posts along its row, like a vine.
    Trellis,
}

/// How densely one kind of plant grows.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Growth {
    pub plant: Id,
    /// Plants per square kilometre at places by chance. Either this or `spacing` is needed.
    #[serde(default)]
    #[schemars(range(min = 0.0, max = 20000.0))]
    pub density: Option<f64>,
    /// Distances between the rows and between the plants of a row, for orchards and vineyards.
    #[serde(default)]
    #[schemars(extend("least" = "1m"))]
    pub spacing: Option<[Length; 2]>,
}

/// Plants that grow together, by a name of their own.
pub type Growths = IndexMap<String, Growth>;
