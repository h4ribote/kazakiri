//! Equipment of units. A component that sits on a mount of the model can be destroyed by a hit nearby.

use super::Class;
use crate::Id;
use crate::quantity::*;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Component {
    Radar(Radar),
    Jammer(Jammer),
    Warning(Warning),
    Datalink(Datalink),
    Launcher(Launcher),
    Gun(Gun),
    FireControl(FireControl),
    Warhead(Warhead),
}

impl Component {
    /// Mount that carries the component, or its first mount.
    pub fn mount(&self) -> Option<&str> {
        match self {
            Component::Radar(c) => c.mount.as_deref(),
            Component::Jammer(c) => c.mount.as_deref(),
            Component::Warning(c) => c.mount.as_deref(),
            Component::Datalink(c) => c.mount.as_deref(),
            Component::Launcher(c) => c.mounts.first().map(|m| m.as_str()),
            Component::Gun(c) => c.mount.as_deref(),
            Component::FireControl(c) => c.mount.as_deref(),
            Component::Warhead(_) => None,
        }
    }
}

/// Finds targets by their echo. Signals: `track` (strongest target) and `jam` (direction of the strongest jammer). Switch: `on`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Radar {
    #[serde(default)]
    pub mount: Option<String>,
    /// Name of the frequency band. Jammers and warning receivers work against radars of the same band.
    pub band: String,
    /// Distance at which a target of 1 m2 is just detected.
    pub range: Length,
    /// Half of the width of the covered sector around the nose.
    #[serde(default = "all_around")]
    pub azimuth: Angle,
    /// Lowest and highest covered elevation.
    #[serde(default = "sphere")]
    pub elevation: [Angle; 2],
    /// Time between two looks at the same target.
    #[serde(default = "quick")]
    pub period: Duration,
    /// Classes of targets that the radar looks for; empty means all.
    #[serde(default)]
    pub detects: Vec<Class>,
    /// Echoes with a smaller radial speed over the ground are rejected as clutter.
    #[serde(default)]
    pub minimum_speed: Option<Speed>,
    /// A radar that guides weapons makes warning receivers report a threat.
    #[serde(default)]
    pub role: RadarRole,
    #[serde(default = "yes")]
    pub on: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum RadarRole {
    #[default]
    Search,
    Fire,
    Seeker,
}

/// Hides targets behind noise. Switch: `on`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Jammer {
    #[serde(default)]
    pub mount: Option<String>,
    pub band: String,
    /// Distance at which the noise equals the internal noise of a radar that looks at the jammer.
    pub range: Length,
    #[serde(default = "all_around")]
    pub azimuth: Angle,
    #[serde(default)]
    pub on: bool,
}

/// Reports the radars that shine on the unit. Signal: `threat` (direction of the most dangerous one).
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Warning {
    #[serde(default)]
    pub mount: Option<String>,
    pub bands: Vec<String>,
    /// Distance at which a radar is heard, as a multiple of its range against 1 m2.
    #[serde(default = "far_hearing")]
    pub reach: f64,
}

/// Shares the detections of units on the same net. Signal: `track` (the assigned target).
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Datalink {
    #[serde(default)]
    pub mount: Option<String>,
    pub net: String,
    pub range: Length,
    #[serde(default)]
    pub delay: Duration,
}

/// Releases other units: missiles, decoys or anything else.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Launcher {
    pub unit: Id,
    pub count: u32,
    /// Mounts that are used in turn. With `shown`, each carries one of the first units visibly.
    #[serde(default)]
    pub mounts: Vec<String>,
    /// Loaded units are visible on their mounts.
    #[serde(default)]
    pub shown: bool,
    /// Shortest time between two releases.
    #[serde(default = "quick")]
    pub interval: Duration,
    /// The release needs a target.
    #[serde(default = "yes")]
    pub needs_target: bool,
    /// Shortest and longest distance to the target.
    #[serde(default = "any_distance")]
    pub range: [Length; 2],
    /// Speed added along the direction of the mount.
    #[serde(default)]
    pub speed: Speed,
}

/// Rapid fire at short range.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Gun {
    #[serde(default)]
    pub mount: Option<String>,
    pub range: Length,
    /// Rounds per second.
    pub rate: f64,
    pub rounds: u32,
    /// Damage of one round.
    pub damage: f64,
    /// Standard deviation of the shots around the target.
    pub spread: Angle,
    /// Half of the width of the covered sector around the direction of the mount.
    #[serde(default = "all_around")]
    pub azimuth: Angle,
}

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
    /// Launches at one target before the result is known.
    #[serde(default = "single")]
    pub salvo: u32,
    /// Targets that are engaged at the same time.
    #[serde(default = "single")]
    pub channels: u32,
}

/// Explodes near the target or on impact. Switch: `detonate`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Warhead {
    /// Damage at the center of the explosion.
    pub damage: f64,
    /// Distance at which the damage has faded away.
    pub radius: Length,
    /// Distance to a hostile unit at which the warhead goes off.
    pub fuse: Length,
    /// Time after the launch before which nothing goes off.
    #[serde(default = "arming")]
    pub arming: Duration,
}

fn all_around() -> Angle {
    Angle(std::f64::consts::PI)
}

fn sphere() -> [Angle; 2] {
    [Angle(-std::f64::consts::FRAC_PI_2), Angle(std::f64::consts::FRAC_PI_2)]
}

fn quick() -> Duration {
    Duration(0.5)
}

fn arming() -> Duration {
    Duration(1.0)
}

fn any_distance() -> [Length; 2] {
    [Length(0.0), Length(1e7)]
}

fn far_hearing() -> f64 {
    3.0
}

fn yes() -> bool {
    true
}

fn single() -> u32 {
    1
}
