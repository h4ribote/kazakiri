use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Wire from a torpedo to the unit that has released it, which tells it where the target is.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wire {
    /// Way of both together after which the wire breaks.
    #[schemars(extend("above" = "0m", "most" = "100km"))]
    pub length: Length,
    /// Speed of the unit above which the wire breaks.
    #[schemars(extend("above" = "0m/s", "most" = "100m/s"))]
    pub breaks_above: Speed,
}
