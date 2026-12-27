use crate::quantity::*;
use crate::unit::Class;
use schemars::JsonSchema;
use serde::Deserialize;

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
    /// Classes of units that the fuse reacts to at that distance; empty means all except shells, torpedoes and mines. Others set it off only by touching it.
    #[serde(default)]
    pub against: Vec<Class>,
    /// Time after the launch before which nothing goes off.
    #[serde(default = "arming")]
    pub arming: Duration,
}

fn arming() -> Duration {
    Duration(1.0)
}
