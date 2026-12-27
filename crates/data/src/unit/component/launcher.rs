use super::{Turret, quick, yes};
use crate::Id;
use crate::quantity::*;
use crate::unit::Class;
use schemars::JsonSchema;
use serde::Deserialize;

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
    /// Classes of targets that automatic pilots and fire control use the launcher against; empty means all except torpedoes and mines.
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

/// End in metres of the range of launchers that do not limit it.
pub const UNLIMITED: f64 = 1e7;

fn any_distance() -> [Length; 2] {
    [Length(0.0), Length(UNLIMITED)]
}
