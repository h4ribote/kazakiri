use super::{Turret, quick};
use crate::quantity::*;
use crate::{Color, Text};
use schemars::JsonSchema;
use serde::Deserialize;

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
    /// Time in which a supplier fills the gun from empty. Without it nobody can fill it.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "120min"))]
    pub refill: Option<Duration>,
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
