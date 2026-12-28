use super::{all_around, quick, sphere, yes};
use crate::quantity::*;
use crate::unit::Class;
use schemars::JsonSchema;
use serde::Deserialize;

/// Finds targets by their echo.
///
/// Signals: `track` (the followed target, which is the strongest echo at first and changes when another one becomes several times stronger; echoes that lie close together merge into one between them) and `jam` (direction of the strongest jammer). Switches: `on`, and `cue` (target near which the radar looks for its first echo, and to which a turning antenna points).
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Radar {
    #[serde(default)]
    pub mount: Option<String>,
    /// Name of the frequency band. Jammers and warning receivers work against radars of the same band.
    pub band: String,
    /// Distance at which a target of 1 m2 is just detected.
    #[schemars(extend("above" = "0m"))]
    pub range: Length,
    /// Half of the width of the covered sector around the direction of the mount. An antenna that covers all directions rotates once per `period`.
    #[serde(default = "all_around")]
    #[schemars(extend("above" = "0deg", "most" = "180deg"))]
    pub azimuth: Angle,
    /// Lowest and highest covered elevation relative to the direction of the mount.
    #[serde(default = "sphere")]
    #[schemars(extend("least" = "-90deg", "most" = "90deg", "rising" = "strictly"))]
    pub elevation: [Angle; 2],
    /// Rate at which the antenna turns toward its target. The antenna, and with it the sector, turns when it does not cover all directions and its mount sits on a moving part of the model.
    #[serde(default = "turn_rate")]
    pub turn_rate: AngularRate,
    /// Width of the beam. Noise from inside the beam hides targets, and a narrow beam measures directions more precisely.
    #[serde(default = "beam")]
    #[schemars(extend("above" = "0deg", "most" = "180deg"))]
    pub beam: Angle,
    /// Time between two looks at the same target.
    #[serde(default = "quick")]
    pub period: Duration,
    /// Classes of targets that the radar looks for; empty means all except shells, torpedoes and mines. A decoy looks like the unit that has released it. A radar that does not look for the class of that unit takes the decoy for an aircraft or a missile if it lists one of these, and does not see it otherwise.
    #[serde(default)]
    pub detects: Vec<Class>,
    /// Echoes with a smaller radial speed over the ground are suppressed like clutter, the more the slower they are. This removes most of the echo of a cloud, but also hides a target that flies across the line of sight.
    ///
    /// 0 suppresses nothing, like leaving the entry out.
    #[serde(default)]
    pub minimum_speed: Option<Speed>,
    /// Share of its range at which the radar still finds what flies over land so low that the beam shines on the ground as well. A radar that looks down from above has a small one.
    #[serde(default = "whole")]
    #[schemars(range(min = 0, max = 1))]
    pub over_land: f64,
    /// Follows shells and missiles back along their path and reports the vehicle or building that has fired them at its place. Each of them is worth one measurement from the second look at it on.
    #[serde(default)]
    pub traces: bool,
    /// A radar that guides weapons makes warning receivers report a threat.
    #[serde(default)]
    pub role: RadarRole,
    /// An automatic crew keeps the radar silent until a hostile target comes nearer than this, as long as a relay tells it what a search radar elsewhere sees.
    #[serde(default)]
    #[schemars(extend("above" = "0m"))]
    pub quiet_beyond: Option<Length>,
    /// An automatic crew switches the radar off when it has seen a missile come toward the unit for this time, until the missile must have passed. Ballistic missiles do not count.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "60s"))]
    pub ducks_after: Option<Duration>,
    #[serde(default = "yes")]
    pub on: bool,
    /// Time in which the antenna comes out after it has been switched on, and goes back after it has been switched off. It works only while it is all the way out.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub setup: Option<Duration>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum RadarRole {
    #[default]
    Search,
    Fire,
    /// Guides only the unit that carries it; its detections are not reported to the side.
    Seeker,
}

fn whole() -> f64 {
    1.0
}

fn turn_rate() -> AngularRate {
    AngularRate(60f64.to_radians())
}

fn beam() -> Angle {
    Angle(3f64.to_radians())
}
