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
    /// Dust that vehicles raise, relative to dry earth.
    #[serde(default = "one")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub dust: f64,
    /// Width of the irregular edge over which it passes into the natural ground. Without it, the edge is sharp.
    #[serde(default)]
    #[schemars(extend("least" = "0m", "most" = "1km"))]
    pub fade: Length,
    /// Strips of different brightness, which give a field a direction. Only patches of ground with sharp edges show them.
    #[serde(default)]
    pub rows: Option<Rows>,
    /// Shape of a road with this surface. Only surfaces with this entry can be used for roads.
    #[serde(default)]
    pub road: Option<Profile>,
    #[serde(default)]
    pub growth: Growths,
    /// Props that lie around by chance, such as rocks and hay bales.
    #[serde(default)]
    pub scatter: IndexMap<String, Scatter>,
    /// Divides an area into fields with surfaces of their own.
    #[serde(default)]
    pub plots: Option<Plots>,
}

fn resistance() -> f64 {
    1.3
}

/// Traces of the machines that work a field. They run in the direction of rows of plants.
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
    /// Prop with a `joint` that stands along the edge where the ground beside the road falls away steeply.
    #[serde(default)]
    pub rail: Option<Id>,
    /// Prop that stands where the road meets a wider one, and faces those who come along the road.
    #[serde(default)]
    pub sign: Option<Id>,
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
    #[schemars(extend("least" = "-50m", "most" = "50m"))]
    pub offset: Length,
    #[schemars(extend("above" = "0m", "most" = "60m"))]
    pub width: Length,
    pub color: Color,
    /// Lengths of the painted parts and of the gaps between them. Without it, the line is unbroken.
    #[serde(default)]
    #[schemars(extend("least" = "0.5m"))]
    pub broken: Option<[Length; 2]>,
}

/// Fields that lie next to each other. They follow the roads through the area, and on slopes their long sides run level.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plots {
    /// Usual width and length of a field.
    #[schemars(extend("least" = "10m", "most" = "5km"))]
    pub size: [Length; 2],
    /// Surfaces of the fields.
    pub fields: IndexMap<String, Field>,
    /// Steepest ground that is divided into fields. Steeper places keep the surface of the area.
    #[serde(default = "arable")]
    #[schemars(extend("above" = "0deg", "most" = "45deg"))]
    pub steepest: Angle,
    /// What stands along the edges of the fields.
    #[serde(default)]
    pub borders: IndexMap<String, Border>,
    /// Walls across the slope inside of the fields.
    #[serde(default)]
    pub terraces: Option<Terraces>,
}

fn arable() -> Angle {
    Angle(14f64.to_radians())
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub surface: Id,
    /// How often it is chosen in proportion to the others.
    #[serde(default = "one")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub weight: f64,
    /// Least and greatest slope of the ground on which it is chosen.
    #[serde(default = "any_slope")]
    #[schemars(extend("least" = "0deg", "most" = "90deg"))]
    pub slope: [Angle; 2],
}

fn one() -> f64 {
    1.0
}

fn any_slope() -> [Angle; 2] {
    [Angle(0.0), Angle(std::f64::consts::FRAC_PI_2)]
}

/// Wall, fence, hedge or row of plants along some edges.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Border {
    /// Prop with a `joint`.
    #[serde(default)]
    pub prop: Option<Id>,
    /// Plants in a row, which need `spacing`.
    #[serde(default)]
    pub plant: Option<Id>,
    /// Distance between the plants.
    #[serde(default)]
    #[schemars(extend("least" = "0.5m"))]
    pub spacing: Option<Length>,
    /// Share of the edges that have it.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub share: f64,
}

/// Walls that follow the lines of equal height.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Terraces {
    /// Prop with a `joint`. Its right side faces downhill.
    pub prop: Id,
    /// Slope of a field from which on it has terraces.
    #[schemars(extend("above" = "0deg", "most" = "45deg"))]
    pub from: Angle,
    /// Difference in height between two walls.
    #[schemars(extend("least" = "0.5m"))]
    pub rise: Length,
}

/// Props at places by chance.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scatter {
    pub prop: Id,
    /// Number per square kilometre.
    #[schemars(range(min = 0.0, max = 20000.0))]
    pub density: f64,
    /// Smallest and largest size relative to the model.
    #[serde(default = "same_size")]
    #[schemars(inner(range(min = 0.1, max = 10.0)))]
    pub scale: [f64; 2],
}

fn same_size() -> [f64; 2] {
    [1.0, 1.0]
}
