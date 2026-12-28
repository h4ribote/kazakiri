use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Cloud of reflecting particles in the air, or of bubbles in the water if it was released there. It keeps the speed of its launcher only for a moment, so that it falls behind and hardly moves over the ground.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cloud {
    /// Speed at which the cloud falls in the end.
    #[schemars(extend("most" = "300m/s"))]
    pub sink: Speed,
    /// Time in which the air or the water takes most of the initial speed.
    #[serde(default = "slowing")]
    pub slowing: Duration,
    /// Time until the cloud has spread to its full radar cross section.
    pub bloom: Duration,
    /// Time after which nothing is left; the echo fades during the second half of it.
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub lifetime: Duration,
    /// Time from the release in which the cloud is as warm as its `heat` says.
    #[serde(default)]
    #[schemars(extend("most" = "60min"))]
    pub burns: Duration,
}

fn slowing() -> Duration {
    Duration(0.4)
}
