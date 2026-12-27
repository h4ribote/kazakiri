use super::{all_around, quick, sphere, yes};
use crate::quantity::*;
use crate::unit::Class;
use schemars::JsonSchema;
use serde::Deserialize;

/// Finds targets by looking at them, unnoticed by warning receivers and unhindered by jammers. Land hides what lies behind it, and haze limits the view. Switch: `on`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Optic {
    #[serde(default)]
    pub mount: Option<String>,
    /// Distance at which a target is recognized that looks 3 m wide and 3 m high. Larger ones are recognized farther away in proportion to their apparent width.
    #[schemars(extend("above" = "0m"))]
    pub range: Length,
    /// Half of the width of the watched sector around the direction of the mount.
    #[serde(default = "all_around")]
    #[schemars(extend("above" = "0deg", "most" = "180deg"))]
    pub azimuth: Angle,
    /// Lowest and highest watched elevation relative to the direction of the mount.
    #[serde(default = "sphere")]
    #[schemars(extend("least" = "-90deg", "most" = "90deg", "rising" = "strictly"))]
    pub elevation: [Angle; 2],
    /// Time between two looks at the same target.
    #[serde(default = "quick")]
    pub period: Duration,
    /// Classes of targets that are reported; empty means all except shells and decoys.
    #[serde(default)]
    pub detects: Vec<Class>,
    #[serde(default = "yes")]
    pub on: bool,
}
