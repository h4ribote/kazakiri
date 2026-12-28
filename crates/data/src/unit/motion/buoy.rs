use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Falls into the water, goes to its depth and stays there on its anchor. On land it breaks.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Buoy {
    /// Depth of its middle. Where the water is shallower, it lies on the ground.
    #[schemars(extend("above" = "0m", "most" = "200m"))]
    pub depth: Length,
}
