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
    /// Passes on what this link hears over the other links of the unit, and what those hear over this one. What was passed on once is not passed on again.
    #[serde(default)]
    pub relays: bool,
    /// Time in which the antenna comes out after it has been switched on, and goes back after it has been switched off. It works only while it is all the way out.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub setup: Option<Duration>,
}
