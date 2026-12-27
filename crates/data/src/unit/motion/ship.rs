use crate::Vec3;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Ship whose model floats with the waterline at y = 0.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ship {
    #[schemars(extend("above" = "0m", "most" = "1km"))]
    pub length: Length,
    #[schemars(extend("above" = "0m", "most" = "200m"))]
    pub beam: Length,
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub draft: Length,
    /// Middle of the hull, about which the ship turns and at which weapons aim.
    #[schemars(with = "ModelPoint")]
    pub center: Vec3,
    #[schemars(extend("above" = "0m/s", "most" = "200kt"))]
    pub max_speed: Speed,
    /// Time to reach nine tenths of the ordered speed from rest.
    #[schemars(extend("above" = "0s"))]
    pub response: Duration,
    /// Radius of the turning circle at full rudder.
    #[schemars(extend("above" = "0m", "most" = "20km"))]
    pub turning_radius: Length,
    /// Time from destruction until the ship has disappeared.
    #[serde(default = "sinking")]
    #[schemars(extend("above" = "0s"))]
    pub sinks_in: Duration,
}

fn sinking() -> Duration {
    Duration(90.0)
}
