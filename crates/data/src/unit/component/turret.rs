use super::sphere;
use crate::Vec3;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// How a launcher or gun turns, measured from the direction of its mount.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Turret {
    /// Speed of turning about each of the two axes.
    #[schemars(extend("above" = "0deg/s"))]
    pub rate: AngularRate,
    /// Limits to the left (negative) and to the right. With a `base` they are measured from the direction of the base.
    #[schemars(extend("least" = "-180deg", "most" = "180deg", "rising" = "or equal"))]
    pub azimuth: [Angle; 2],
    /// Limits downward (negative) and upward.
    #[schemars(extend("least" = "-90deg", "most" = "90deg", "rising" = "or equal"))]
    pub elevation: [Angle; 2],
    /// Point of the model about which the mounts turn. Without it they turn about their middle.
    #[schemars(with = "Option<ModelPoint>")]
    pub pivot: Option<Vec3>,
    /// Component of the same unit whose turret carries this one and turns it to the sides.
    pub base: Option<String>,
}

impl Default for Turret {
    fn default() -> Self {
        Turret { rate: AngularRate(1.0), azimuth: [Angle(-std::f64::consts::PI), Angle(std::f64::consts::PI)], elevation: sphere(), pivot: None, base: None }
    }
}
