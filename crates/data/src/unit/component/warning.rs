use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Reports the radars that shine on the unit. Signal: `threat` (direction of the most dangerous one).
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Warning {
    #[serde(default)]
    pub mount: Option<String>,
    /// Frequency bands of the radars that are heard.
    pub bands: Vec<String>,
    /// Distance at which a radar is heard, as a multiple of its range against 1 m2.
    #[serde(default = "far_hearing")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub reach: f64,
    /// Standard deviation of the direction from which the places of heard radars are found. The distance is found three times less precisely, and both improve while the unit listens. Without it the receiver only tells directions.
    #[serde(default)]
    #[schemars(extend("above" = "0deg", "most" = "20deg"))]
    pub locates: Option<Angle>,
    /// Time in which the antenna comes out after it has been switched on, and goes back after it has been switched off. It works only while it is all the way out.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub setup: Option<Duration>,
}

fn far_hearing() -> f64 {
    3.0
}
