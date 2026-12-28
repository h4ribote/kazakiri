use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Falls into the water, goes to its depth and stays there on its anchor, or floats. On land it breaks.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Buoy {
    /// Depth of its middle. Where the water is shallower, it lies on the ground. At 0 it floats on the surface.
    #[schemars(extend("least" = "0m", "most" = "200m"))]
    pub depth: Length,
    /// Speed to which a parachute slows the fall from an aircraft. Without it the buoy falls freely.
    #[serde(default)]
    #[schemars(extend("above" = "0m/s", "most" = "100m/s"))]
    pub parachute: Option<Speed>,
    /// Time after the release at which it sinks. Without it the buoy stays.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "600min"))]
    pub lifetime: Option<Duration>,
}
