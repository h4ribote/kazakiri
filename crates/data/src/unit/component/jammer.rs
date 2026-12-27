use super::all_around;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

/// Hides targets behind noise. Switch: `on`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Jammer {
    #[serde(default)]
    pub mount: Option<String>,
    /// Name of the frequency band of the jammed radars.
    pub band: String,
    /// Distance at which the noise equals the internal noise of a radar that looks at the jammer.
    #[schemars(extend("above" = "0m"))]
    pub range: Length,
    /// Half of the width of the covered sector around the direction of the mount.
    #[serde(default = "all_around")]
    #[schemars(extend("above" = "0deg", "most" = "180deg"))]
    pub azimuth: Angle,
    #[serde(default)]
    pub on: bool,
    /// Time in which the antenna comes out after it has been switched on, and goes back after it has been switched off. It works only while it is all the way out.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub setup: Option<Duration>,
}
