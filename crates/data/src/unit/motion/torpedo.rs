use crate::Vec3;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Falls into the water and runs there, where its logic steers it.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Torpedo {
    /// Point about which the model turns.
    #[serde(default)]
    #[schemars(with = "ModelPoint")]
    pub center: Vec3,
    /// Speed that its engine reaches and holds.
    #[schemars(extend("above" = "0m/s", "most" = "100m/s"))]
    pub speed: Speed,
    /// Radius of its sharpest turn at that speed, to every side.
    #[schemars(extend("above" = "0m", "most" = "1km"))]
    pub turning_radius: Length,
    /// Way through the water after which it stops and sinks.
    #[schemars(extend("above" = "0m", "most" = "100km"))]
    pub run: Length,
    /// Speed to which a parachute slows the fall from an aircraft. It comes off in the water. Without it the torpedo falls freely.
    #[serde(default)]
    #[schemars(extend("above" = "0m/s", "most" = "100m/s"))]
    pub parachute: Option<Speed>,
}
