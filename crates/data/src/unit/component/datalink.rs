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
    /// Whether the unit tells the others on the net what it finds, hears what they find, or both.
    #[serde(default)]
    pub mode: LinkMode,
    /// Passes on what this link hears over the other links of the unit, and what those hear over this one. What was passed on once is not passed on again.
    #[serde(default)]
    pub relays: bool,
    /// Time in which the antenna comes out after it has been switched on, and goes back after it has been switched off. It works only while it is all the way out.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub setup: Option<Duration>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkMode {
    /// Tells and hears.
    #[default]
    Exchange,
    /// Only tells.
    Send,
    /// Only hears.
    Listen,
}

impl LinkMode {
    pub fn tells(self) -> bool {
        self != LinkMode::Listen
    }

    pub fn hears(self) -> bool {
        self != LinkMode::Send
    }
}
