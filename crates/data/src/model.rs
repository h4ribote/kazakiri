//! Models: a GLB file with the meaning of its parts.

use crate::quantity::{Angle, Length};
use crate::{IndexMap, Vec3};
use schemars::JsonSchema;
use serde::Deserialize;

/// Inputs that the motions of units provide.
pub const INPUTS: [&str; 13] = ["elevator", "aileron", "rudder", "flaps", "gear", "airbrake", "power", "reheat", "speed", "helm", "steer", "travel_l", "travel_r"];
/// Inputs that every component provides, written behind its name and a dot.
pub const COMPONENT_INPUTS: [&str; 3] = ["azimuth", "elevation", "scan"];

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// GLB file next to this definition.
    pub file: String,
    /// GLB files with coarser versions of the same model, from near to far. Only props use them.
    #[serde(default)]
    pub levels: Vec<String>,
    /// Named points for the pilot, equipment, stores and effects.
    ///
    /// Some names have a meaning of their own: the camera in the cockpit, on the bridge or at the hatch is at `eye`, that of the magnifying sight of a ship or a vehicle at `sight`, the smoke of an engine leaves at `nozzle`, and thin exhaust leaves every mount of a ship whose name begins with `funnel` and every one of a vehicle whose name begins with `exhaust`.
    #[serde(default)]
    pub mounts: IndexMap<String, Mount>,
    #[serde(default)]
    pub animations: IndexMap<String, Animation>,
    #[serde(default)]
    pub cycles: IndexMap<String, Cycle>,
    #[serde(default)]
    pub flames: IndexMap<String, Flame>,
    /// Parts that are never shown.
    #[serde(default)]
    pub hidden: Vec<String>,
    /// Parts that would block the view from the cockpit.
    #[serde(default)]
    pub hidden_from_cockpit: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Mount {
    /// Position of the mount. A loaded unit hangs here with the origin of its model.
    #[schemars(with = "[f64; 3]")]
    pub at: Vec3,
    /// Direction in which a launcher releases or a gun fires at rest; forward by default.
    #[serde(default = "forward")]
    #[schemars(with = "[f64; 3]")]
    pub direction: Vec3,
    /// Moving part that carries the mount.
    #[serde(default)]
    pub part: Option<String>,
}

fn forward() -> Vec3 {
    Vec3::NEG_Z
}

/// Turns parts about their hinges in proportion to an input. Several animations of one part add up.
///
/// Inputs are `elevator`, `aileron`, `rudder`, `flaps`, `gear`, `airbrake`, `power`, `reheat`, `speed` (0 to 1), `helm`, `steer`, `travel_l` and `travel_r` (metres that each side of a vehicle has rolled), and for components `<name>.azimuth`, `<name>.elevation` (radians) and `<name>.scan` (turns).
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    pub parts: Vec<String>,
    pub input: String,
    /// Values of the input that belong to the two angles.
    #[serde(default = "unit_range")]
    pub from: [f64; 2],
    pub to: [Angle; 2],
}

fn unit_range() -> [f64; 2] {
    [0.0, 1.0]
}

/// Shows one of several parts at a time, such as a track whose links are shifted a little further in each part. All others are hidden.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cycle {
    /// Parts in the order in which a rising input shows them.
    #[schemars(length(min = 1))]
    pub parts: Vec<String>,
    pub input: String,
    /// Change of the input after which the first part is shown again.
    #[schemars(extend("above" = "0m"))]
    pub length: Length,
}

/// Exhaust flame that grows with an input.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Flame {
    pub mount: String,
    pub input: String,
    pub length: Length,
    pub radius: Length,
}
