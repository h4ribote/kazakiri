use super::{Turret, quick, yes};
use crate::Id;
use crate::quantity::*;
use crate::unit::motion::Missile;
use crate::unit::{Class, Motion, Unit};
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
    /// Turns the launcher toward the target before a release. Without it, units leave along their mounts. A tube for torpedoes swings out as far as it can to the side of the target instead.
    #[serde(default)]
    pub turret: Option<Turret>,
    /// Loaded units are visible on their mounts.
    #[serde(default)]
    pub shown: bool,
    /// Model that always hangs on every mount, such as a pod of rockets.
    #[serde(default)]
    pub rack: Option<Id>,
    /// Shortest time between two releases.
    #[serde(default = "quick")]
    pub interval: Duration,
    /// The release needs a target.
    #[serde(default = "yes")]
    pub needs_target: bool,
    /// The target must be measured right now by a radar with the role "fire", which belongs to the unit itself or to another one on a net of its datalinks.
    #[serde(default)]
    pub guided: bool,
    /// The missile homes on radars, so that a warning receiver of the unit has to hear a radar of the target now.
    #[serde(default)]
    pub at_radars: bool,
    /// The missile flies straight at its target, so that automatic pilots and fire control only release it while no land lies between the mount and the target. Shells of cannons are always tested along their path.
    #[serde(default)]
    pub direct: bool,
    /// Greatest depth of a submarine, measured from its hull afloat, at which the launcher releases. Without it the launcher only works while its mount is above the water.
    #[serde(default)]
    #[schemars(extend("above" = "0m", "most" = "1km"))]
    pub depth: Option<Length>,
    /// Greatest height above the ground or the water at which an aircraft releases.
    #[serde(default)]
    #[schemars(extend("above" = "0m", "most" = "30km"))]
    pub below: Option<Length>,
    /// Highest speed at which an aircraft releases.
    #[serde(default)]
    #[schemars(extend("above" = "0m/s", "most" = "1000m/s"))]
    pub slower: Option<Speed>,
    /// Shortest and longest distance to the target.
    #[serde(default = "any_distance")]
    #[schemars(extend("least" = "0m", "rising" = "strictly"))]
    pub range: [Length; 2],
    /// Speed added along the direction of the mount.
    ///
    /// A launcher with a turret that releases a missile without stages is a cannon: it is raised and led so that the falling shell meets the target. With `lob` the missile may have stages, and is then a rocket.
    #[serde(default)]
    #[schemars(extend("most" = "3000m/s"))]
    pub speed: Speed,
    /// Standard deviation of the direction of a release.
    #[serde(default)]
    #[schemars(extend("least" = "0deg"))]
    pub spread: Angle,
    /// Standard deviation of the place that a missile is given as its target, to the east and to the south, as a share of the distance.
    #[serde(default)]
    #[schemars(range(min = 0, max = 0.1))]
    pub error: f64,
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
    /// Time in which a supplier fills the launcher from empty. Without it nobody can fill it.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "120min"))]
    pub refill: Option<Duration>,
    /// Time in which the doors of a bay open. They open when a release is wanted, and close a while after the last one.
    #[serde(default)]
    #[schemars(extend("above" = "0s", "most" = "60min"))]
    pub setup: Option<Duration>,
}

/// High arc of the shells of a cannon or of rockets. The barrel is raised, and the charge or the time for which the engine burns is chosen so that the shot comes down on the target.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lob {
    /// Angle of the barrel above the horizon. It is raised further for targets that are too near for the smallest charge.
    #[schemars(extend("least" = "45deg", "most" = "85deg"))]
    pub elevation: Angle,
    /// Smallest charge, as a share of the `speed` of the launcher, or for a rocket of the time for which its stages burn.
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
    /// What the launcher fires if it is a cannon and releases a unit: a shell without an engine, or with `lob` also a rocket that nothing steers and no throttle holds back.
    pub fn fires<'a>(&self, unit: &'a Unit) -> Option<&'a Missile> {
        let Motion::Missile(missile) = &unit.motion else { return None };
        let rocket = || self.lob.is_some() && !unit.logic.contains_key("steer") && missile.stages.iter().all(|s| s.speed.is_none());
        (self.turret.is_some() && *self.speed > 0.0 && (missile.stages.is_empty() || rocket())).then_some(missile)
    }

    /// What the launcher drops if it releases a bomb, or a rocket of an aircraft: it has no turret, and nothing steers or throttles what falls from it.
    pub fn drops<'a>(&self, unit: &'a Unit) -> Option<&'a Missile> {
        let Motion::Missile(missile) = &unit.motion else { return None };
        let plain = !unit.logic.contains_key("steer") && missile.stages.iter().all(|s| s.speed.is_none());
        (self.turret.is_none() && plain).then_some(missile)
    }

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
