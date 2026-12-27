use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Shares the detections of units of the same side on the same net. Signal: `track` (the assigned target).
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Datalink {
    #[serde(default)]
    pub mount: Option<String>,
    /// Name of the net.
    pub net: String,
    /// Longest distance to another member; the shorter one of both members counts.
    #[schemars(extend("above" = "0m"))]
    pub range: Length,
    /// Time from a measurement of this unit until the others receive it.
    #[serde(default)]
    pub delay: Duration,
}
