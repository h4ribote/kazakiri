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
    /// Lets a cannon fire in a high arc over land and buildings.
    #[serde(default)]
    pub lob: Option<Lob>,
    /// The launcher also releases at a place without a contact. Cannons with `lob` always do.
    #[serde(default)]
    pub at_places: bool,
    /// Releases from one position after which an automatic crew with orders to take several goes on to the next one.
    #[serde(default)]
    #[schemars(range(min = 1, max = 5000))]
    pub moves_after: Option<u32>,
}

/// High arc of the shells of a cannon. The barrel is raised, and the charge is chosen so that the shell comes down on the target.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lob {
    /// Angle of the barrel above the horizon. It is raised further for targets that are too near for the smallest charge.
    #[schemars(extend("least" = "45deg", "most" = "85deg"))]
    pub elevation: Angle,
    /// Smallest charge, as a share of the `speed` of the launcher.
    #[schemars(range(min = 0.05, max = 1))]
    pub least: f64,
    /// Standard deviation of the place of impact, along the line of fire and across it, as a share of the distance.
    #[serde(default)]
    #[schemars(range(min = 0, max = 0.1))]
    pub scatter: f64,
    /// Standard deviation of the common error of all shots at a new place, as a share of the distance. Every impact that somebody of the side observes halves it.
    #[serde(default)]
    #[schemars(range(min = 0, max = 0.1))]
    pub error: f64,
}

impl Launcher {
    /// Whether the launcher releases at a place without a contact.
    pub fn releases_at_places(&self) -> bool {
        self.lob.is_some() || self.at_places
    }
}

/// End in metres of the range of launchers that do not limit it.
pub const UNLIMITED: f64 = 1e7;

fn any_distance() -> [Length; 2] {
    [Length(0.0), Length(UNLIMITED)]
}
