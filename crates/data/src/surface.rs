//! Surfaces: what covers the ground, such as roads, squares, fields and woods.

use crate::plant::Growths;
use crate::quantity::{Angle, Length};
use crate::{Color, Id, IndexMap, Text};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    pub name: Text,
    /// One of them is chosen for every road, field or area.
    #[schemars(length(min = 1))]
    pub colors: Vec<Color>,
    /// Rolling resistance at high speed relative to asphalt, for wheels. Tracks suffer half of the difference.
    #[serde(default = "resistance")]
    #[schemars(range(min = 1.0, max = 5.0))]
    pub resistance: f64,
    /// Width of the irregular edge over which it passes into the natural ground. Without it, the edge is sharp.
    #[serde(default)]
    #[schemars(extend("least" = "0m"))]
    pub fade: Length,
    /// Strips of different brightness, which give a field a direction. Only patches of ground with sharp edges show them.
    #[serde(default)]
    pub rows: Option<Rows>,
    /// Shape of a road with this surface. Only surfaces with this entry can be used for roads.
    #[serde(default)]
    pub road: Option<Profile>,
    #[serde(default)]
    pub growth: Growths,
    /// Divides an area into fields with surfaces of their own.
    #[serde(default)]
    pub plots: Option<Plots>,
}

fn resistance() -> f64 {
    1.3
}

/// Traces of the machines that work a field. They run along its longest edge.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rows {
    /// Width of a strip.
    #[schemars(extend("least" = "2m", "most" = "50m"))]
    pub width: Length,
    /// Difference in brightness between the strips, as a share of the color.
    #[serde(default = "contrast")]
    #[schemars(range(min = 0.0, max = 0.5))]
    pub contrast: f64,
}

fn contrast() -> f64 {
    0.16
}

/// Cross section of a road.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    #[schemars(extend("least" = "1m", "most" = "60m"))]
    pub width: Length,
    /// Width of the strip on each side.
    #[serde(default)]
    #[schemars(extend("least" = "0m", "most" = "20m"))]
    pub shoulder: Length,
    /// Color of the strips; that of the road by default.
    #[serde(default)]
    pub shoulder_color: Option<Color>,
    /// Steepest slope along the road. The ground is cut and filled where it is steeper.
    #[serde(default = "steepest")]
    #[schemars(extend("above" = "0deg", "most" = "30deg"))]
    pub steepest: Angle,
    /// Painted lines.
    #[serde(default)]
    pub marks: IndexMap<String, Stripe>,
}

fn steepest() -> Angle {
    Angle(6f64.to_radians())
}

/// Line that is painted along a road.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stripe {
    /// Distance from the middle of the road to the right.
    #[serde(default)]
    pub offset: Length,
    #[schemars(extend("above" = "0m"))]
    pub width: Length,
    pub color: Color,
    /// Lengths of the painted parts and of the gaps between them. Without it, the line is unbroken.
    #[serde(default)]
    #[schemars(extend("above" = "0m"))]
    pub broken: Option<[Length; 2]>,
}

/// Fields that lie next to each other.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plots {
    /// Usual width and length of a field.
    #[schemars(extend("least" = "10m"))]
    pub size: [Length; 2],
    /// Surfaces of the fields.
    pub fields: IndexMap<String, Field>,
    /// Props along the edges of the fields.
    #[serde(default)]
    pub borders: IndexMap<String, Border>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub surface: Id,
    /// How often it is chosen in proportion to the others.
    #[serde(default = "one")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub weight: f64,
}

fn one() -> f64 {
    1.0
}

/// Wall, fence or hedge along some edges.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Border {
    /// Prop with a `joint`.
    pub prop: Id,
    /// Share of the edges that have it.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub share: f64,
}
