//! Props: things that belong to a map and are not units, such as houses, walls and lamps.

use crate::quantity::{Angle, Length, ModelPoint};
use crate::{Color, Id, IndexMap, Text, Vec3};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Prop {
    pub name: Text,
    /// Shown model, whose origin stands on the ground.
    pub model: Id,
    /// Damage that destroys it.
    #[serde(default = "health")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub health: f64,
    /// Thickness of steel in millimetres that protects as well as its walls.
    #[serde(default)]
    #[schemars(range(min = 0.0))]
    pub armor: f64,
    /// Boxes that make up its body. Without any, nothing touches it.
    #[serde(default)]
    #[schemars(extend("maxProperties" = 100))]
    pub solids: IndexMap<String, Solid>,
    /// What happens to a vehicle that drives into it.
    #[serde(default)]
    pub vehicles: Obstacle,
    /// Its body stops shots.
    #[serde(default = "yes")]
    pub stops_shots: bool,
    /// Its body hides what is behind it.
    #[serde(default = "yes")]
    pub blocks_sight: bool,
    /// Leans with the slope of the ground instead of standing upright.
    #[serde(default)]
    pub leans: bool,
    /// Belongs in the sea, like a buoy or a pier. Other props there are reported as mistakes of the map.
    #[serde(default)]
    pub in_water: bool,
    /// Length from front to rear of a piece of a wall or a fence, which a line sets end to end.
    #[serde(default)]
    #[schemars(extend("least" = "0.5m", "most" = "100m"))]
    pub joint: Option<Length>,
    /// Points from which wires lead to the same points of the next prop in a line.
    #[serde(default)]
    #[schemars(with = "IndexMap<String, ModelPoint>")]
    pub wires: IndexMap<String, Vec3>,
    /// Colors of the model that differ from one prop to another.
    #[serde(default)]
    pub tints: IndexMap<String, Tint>,
    /// Prop that takes its place after its destruction. Without one, nothing is left.
    #[serde(default)]
    pub ruin: Option<Id>,
}

fn health() -> f64 {
    10.0
}

fn yes() -> bool {
    true
}

/// Upright box in the coordinates of the model.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Solid {
    /// Middle of its lower face.
    #[serde(default)]
    #[schemars(with = "ModelPoint")]
    pub at: Vec3,
    /// Width, height and length.
    #[schemars(extend("above" = "0m", "most" = "500m"))]
    pub size: [Length; 3],
    /// Turned clockwise as seen from above.
    #[serde(default)]
    pub heading: Angle,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Obstacle {
    /// The vehicle stops at it.
    #[default]
    Stops,
    /// It is run over, as far as the vehicle is fast enough.
    Falls,
    /// The vehicle passes through it.
    Yields,
}

/// Replaces one color of the model by one of several others, which is chosen for every prop. Lists of the same length go together: their first colors appear on the same props, and so on.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tint {
    /// Color in the model.
    pub color: Color,
    #[schemars(length(min = 1))]
    pub becomes: Vec<Color>,
}
