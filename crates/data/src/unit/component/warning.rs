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
}

fn far_hearing() -> f64 {
    3.0
}
