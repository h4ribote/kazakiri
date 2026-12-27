//! Equipment of units. A component that sits on a mount of the model can be destroyed by a hit nearby.

use super::Class;
use crate::quantity::*;
use crate::{Color, Id, Text, Vec3};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Component {
    Radar(Radar),
    Optic(Optic),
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
            Component::Optic(c) => c.mount.as_deref(),
            Component::Jammer(c) => c.mount.as_deref(),
            Component::Warning(c) => c.mount.as_deref(),
            Component::Datalink(c) => c.mount.as_deref(),
            Component::Launcher(c) => c.mounts.first().map(|m| m.as_str()),
            Component::Gun(c) => c.mounts.first().map(|m| m.as_str()),
            Component::FireControl(c) => c.mount.as_deref(),
            Component::Warhead(_) => None,
        }
    }
}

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
    /// Classes of targets that the radar looks for; empty means all except shells. Decoys are always seen, because their echo looks like a target.
    #[serde(default)]
    pub detects: Vec<Class>,
    /// Echoes with a smaller radial speed over the ground are suppressed like clutter, the more the slower they are. This removes most of the echo of a cloud, but also hides a target that flies across the line of sight.
    ///
    /// 0 suppresses nothing, like leaving the entry out.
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
    /// Guides only the unit that carries it; its detections are not reported to the side.
    Seeker,
}

/// Finds targets by looking at them, unnoticed by warning receivers and unhindered by jammers. Land hides what lies behind it, and haze limits the view. Switch: `on`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Optic {
    #[serde(default)]
    pub mount: Option<String>,
    /// Distance at which a target is recognized that looks 3 m wide and 3 m high. Larger ones are recognized farther away in proportion to their apparent width.
    #[schemars(extend("above" = "0m"))]
    pub range: Length,
    /// Half of the width of the watched sector around the direction of the mount.
    #[serde(default = "all_around")]
    #[schemars(extend("above" = "0deg", "most" = "180deg"))]
    pub azimuth: Angle,
    /// Lowest and highest watched elevation relative to the direction of the mount.
    #[serde(default = "sphere")]
    #[schemars(extend("least" = "-90deg", "most" = "90deg", "rising" = "strictly"))]
    pub elevation: [Angle; 2],
    /// Time between two looks at the same target.
    #[serde(default = "quick")]
    pub period: Duration,
    /// Classes of targets that are reported; empty means all except shells and decoys.
    #[serde(default)]
    pub detects: Vec<Class>,
    #[serde(default = "yes")]
    pub on: bool,
}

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
}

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

/// Releases other units: missiles, decoys or anything else.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Launcher {
    pub unit: Id,
    #[schemars(range(max = 5000))]
    pub count: u32,
    /// Mounts that are used in turn. With `shown`, each carries one of the first units visibly.
    #[serde(default)]
    pub mounts: Vec<String>,
    /// Classes of targets that automatic pilots and fire control use the launcher against; empty means all.
    #[serde(default)]
    pub against: Vec<Class>,
    /// Turns the launcher toward the target before a release. Without it, units leave along their mounts.
    #[serde(default)]
    pub turret: Option<Turret>,
    /// Loaded units are visible on their mounts.
    #[serde(default)]
    pub shown: bool,
    /// Shortest time between two releases.
    #[serde(default = "quick")]
    pub interval: Duration,
    /// The release needs a target.
    #[serde(default = "yes")]
    pub needs_target: bool,
    /// The missile flies straight at its target, so that automatic pilots and fire control only release it while no land lies between the mount and the target. Shells of cannons are always tested along their path.
    #[serde(default)]
    pub direct: bool,
    /// Shortest and longest distance to the target.
    #[serde(default = "any_distance")]
    #[schemars(extend("least" = "0m", "rising" = "strictly"))]
    pub range: [Length; 2],
    /// Speed added along the direction of the mount.
    ///
    /// A launcher with a turret that releases a missile without stages is a cannon: it is raised and led so that the falling shell meets the target.
    #[serde(default)]
    #[schemars(extend("most" = "3000m/s"))]
    pub speed: Speed,
    /// Standard deviation of the direction of a release.
    #[serde(default)]
    #[schemars(extend("least" = "0deg"))]
    pub spread: Angle,
}

/// Rapid fire at short range. Every round flies on its own, falls, slows down, and hits whatever lies in its way.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Gun {
    /// Name on the displays, such as its type. Guns without one, and those with the same name, are numbered.
    #[serde(default)]
    pub name: Option<Text>,
    /// Muzzles of the barrels, which fire in turn.
    #[serde(default)]
    pub mounts: Vec<String>,
    /// Longest distance to the target at which automatic fire begins.
    #[schemars(extend("above" = "0m"))]
    pub range: Length,
    /// Rounds per second of all barrels together.
    #[schemars(range(max = 500.0), extend("exclusiveMinimum" = 0))]
    pub rate: f64,
    #[schemars(range(max = 100000))]
    pub rounds: u32,
    /// Diameter of a round, which decides about the size of its flash, its trace and its impact.
    #[serde(default = "caliber")]
    #[schemars(extend("above" = "0mm", "most" = "100mm"))]
    pub caliber: Length,
    /// Speed of a round at the muzzle.
    #[schemars(extend("above" = "0m/s", "most" = "3000m/s"))]
    pub speed: Speed,
    /// Drag area of a round divided by its mass, in square metres per kilogram.
    #[serde(default = "round_drag")]
    #[schemars(range(min = 0.0, max = 0.05))]
    pub drag: f64,
    /// Time after which a round destroys itself.
    #[serde(default = "round_life")]
    #[schemars(extend("above" = "0s", "most" = "30s"))]
    pub lifetime: Duration,
    /// One of this many rounds is a tracer; 0 means none.
    #[serde(default = "tracer")]
    pub tracer: u32,
    /// Color in which tracers glow.
    #[serde(default = "tracer_color")]
    pub tracer_color: Color,
    /// Damage of one round.
    #[schemars(range(min = 0.0))]
    pub damage: f64,
    /// Armor in millimetres that a round goes through.
    #[serde(default)]
    #[schemars(range(min = 0.0))]
    pub penetration: f64,
    /// Standard deviation of the direction of every round from that of the barrel.
    #[schemars(extend("above" = "0deg"))]
    pub spread: Angle,
    /// Standard deviation of the error with which a fire control lays the gun at the first shot. It wanders slowly and shrinks while the fire at the same target goes on. A human aims without it.
    #[serde(default)]
    #[schemars(extend("least" = "0deg"))]
    pub error: Angle,
    /// Length of a burst of automatic fire. A held trigger fires without pauses.
    #[serde(default = "quick")]
    #[schemars(extend("above" = "0s"))]
    pub burst: Duration,
    /// Time between two bursts of automatic fire.
    #[serde(default)]
    pub pause: Duration,
    /// Turns the gun toward the target. Without it the gun is fixed: it fires along its mounts, and a human aims it with the whole unit.
    #[serde(default)]
    pub turret: Option<Turret>,
}

/// How a launcher or gun turns, measured from the direction of its mount.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Turret {
    /// Speed of turning about each of the two axes.
    #[schemars(extend("above" = "0deg/s"))]
    pub rate: AngularRate,
    /// Limits to the left (negative) and to the right. With a `base` they are measured from the direction of the base.
    #[schemars(extend("least" = "-180deg", "most" = "180deg", "rising" = "or equal"))]
    pub azimuth: [Angle; 2],
    /// Limits downward (negative) and upward.
    #[schemars(extend("least" = "-90deg", "most" = "90deg", "rising" = "or equal"))]
    pub elevation: [Angle; 2],
    /// Point of the model about which the mounts turn. Without it they turn about their middle.
    #[schemars(with = "Option<ModelPoint>")]
    pub pivot: Option<Vec3>,
    /// Component of the same unit whose turret carries this one and turns it to the sides.
    pub base: Option<String>,
}

impl Default for Turret {
    fn default() -> Self {
        Turret { rate: AngularRate(1.0), azimuth: [Angle(-std::f64::consts::PI), Angle(std::f64::consts::PI)], elevation: sphere(), pivot: None, base: None }
    }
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

/// Explodes near the target or on impact. Switch: `detonate`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Warhead {
    /// Damage at the center of the explosion, which fades evenly toward `radius`.
    #[schemars(range(min = 0.0))]
    pub damage: f64,
    /// Armor in millimetres that the warhead goes through when it touches the target. An explosion beside the target counts as much less.
    #[serde(default)]
    #[schemars(range(min = 0.0))]
    pub penetration: f64,
    /// Distance at which the damage has faded away.
    #[schemars(extend("above" = "0m", "most" = "10km"))]
    pub radius: Length,
    /// Distance to a hostile unit at which the warhead goes off.
    #[schemars(extend("least" = "0m", "most" = "10km"))]
    pub fuse: Length,
    /// Classes of units that the fuse reacts to at that distance; empty means all except shells. Others set it off only by touching it.
    #[serde(default)]
    pub against: Vec<Class>,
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

fn turn_rate() -> AngularRate {
    AngularRate(60f64.to_radians())
}

fn beam() -> Angle {
    Angle(3f64.to_radians())
}

fn quick() -> Duration {
    Duration(0.5)
}

fn caliber() -> Length {
    Length(0.02)
}

fn round_drag() -> f64 {
    0.0005
}

fn round_life() -> Duration {
    Duration(5.0)
}

fn tracer() -> u32 {
    5
}

fn tracer_color() -> Color {
    Color::hex(0xff832c)
}

fn arming() -> Duration {
    Duration(1.0)
}

/// End in metres of the range of launchers that do not limit it.
pub const UNLIMITED: f64 = 1e7;

fn any_distance() -> [Length; 2] {
    [Length(0.0), Length(UNLIMITED)]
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
