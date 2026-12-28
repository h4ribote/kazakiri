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
    /// Highest speed on the surface.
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
    /// Makes the ship a submarine.
    #[serde(default)]
    pub dive: Option<Dive>,
    /// Lets water come in through holes at and below the waterline. Without it the hull stays tight.
    #[serde(default)]
    pub flooding: Option<Flooding>,
}

/// How a hull stands holes.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Flooding {
    /// Watertight compartments from the bow to the stern.
    #[schemars(range(min = 2, max = 30))]
    pub compartments: u32,
    /// Number of full compartments whose water sinks the ship.
    #[schemars(range(max = 30), extend("exclusiveMinimum" = 0))]
    pub sinks_with: f64,
    /// Time in which the pumps empty a full compartment.
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub pumps: Duration,
}

/// How a submarine dives. Depths tell how much deeper than afloat the hull lies.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Dive {
    /// Depth at which only the raised masts are above the water.
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub periscope: Length,
    /// Greatest depth.
    #[schemars(extend("above" = "0m", "most" = "2km"))]
    pub limit: Length,
    /// Fastest change of the depth.
    #[schemars(extend("above" = "0m/s", "most" = "20m/s"))]
    pub rate: Speed,
    /// Highest speed under water.
    #[schemars(extend("above" = "0m/s", "most" = "200kt"))]
    pub max_speed: Speed,
    /// Height of the sail above the waterline when afloat.
    #[schemars(extend("above" = "0m", "most" = "50m"))]
    pub top: Length,
}

fn sinking() -> Duration {
    Duration(90.0)
}
