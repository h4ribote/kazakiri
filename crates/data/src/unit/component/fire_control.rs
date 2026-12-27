use super::Turret;
use crate::quantity::*;
use crate::unit::Class;
use schemars::JsonSchema;
use serde::Deserialize;

/// Engages hostile contacts without a human, using what the side knows.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FireControl {
    #[serde(default)]
    pub mount: Option<String>,
    /// Names of launchers and guns of the same unit.
    pub weapons: Vec<String>,
    /// Classes of targets, most important first.
    pub engages: Vec<Class>,
    /// Time from the first detection to the first shot.
    pub reaction: Duration,
    /// Launches of missiles at one target before the result is known. Cannons go on firing.
    #[serde(default = "single")]
    #[schemars(range(min = 1))]
    pub salvo: u32,
    /// Targets that launchers of missiles engage at the same time. Every gun and every cannon takes one more target on its own.
    #[serde(default = "single")]
    #[schemars(range(min = 1))]
    pub channels: u32,
    /// Radars of the same unit that light up targets. Each serves one channel, points at its target and is on only during that time. If names are given, launchers of missiles need a working one.
    #[serde(default)]
    pub directors: Vec<String>,
    /// How the directors turn.
    #[serde(default)]
    pub director_turret: Turret,
    /// The fire control does nothing while a human commands the unit, and leaves its weapons to them.
    #[serde(default)]
    pub rests_when_manned: bool,
}

fn single() -> u32 {
    1
}
