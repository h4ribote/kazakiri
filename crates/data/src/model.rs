//! Models: a GLB file with the meaning of its parts.

use crate::quantity::{Angle, Length, ModelPoint};
use crate::{IndexMap, Instrument, Vec3};
use schemars::JsonSchema;
use serde::Deserialize;

/// Inputs that units provide.
pub const INPUTS: [&str; 27] = [
    "stick_x", "stick_y", "throttle", "elevator", "aileron", "rudder", "flaps", "gear", "airbrake", "power", "reheat", "speed", "helm", "steer", "travel_l", "travel_r", "airspeed", "mach", "altitude", "climb", "heading", "pitch", "bank", "load", "alpha", "fuel", "health",
];
/// Inputs that every component provides, written behind its name and a dot.
pub const COMPONENT_INPUTS: [&str; 6] = ["azimuth", "elevation", "scan", "count", "recoil", "spin"];
/// Form of the input for a single barrel among several, whose mounts count from 1.
pub const BARREL_INPUT: &str = "recoil_1";

/// Index of the mount to whose barrel an input of the form `BARREL_INPUT` belongs.
pub fn barrel(input: &str) -> Option<usize> {
    input.strip_prefix("recoil_")?.parse::<usize>().ok()?.checked_sub(1)
}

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
    pub slides: IndexMap<String, Slide>,
    #[serde(default)]
    pub cycles: IndexMap<String, Cycle>,
    #[serde(default)]
    pub flames: IndexMap<String, Flame>,
    /// Working instruments of the cockpit of an aircraft. Without any, the player sees the displays of the view from outside there too.
    #[serde(default)]
    pub instruments: IndexMap<String, Instrument>,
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
    #[schemars(with = "ModelPoint")]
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
/// Inputs are `elevator`, `aileron`, `rudder`, `flaps`, `gear`, `airbrake`, `power`, `reheat`, `speed` (0 to 1), `helm`, `steer`, `travel_l` and `travel_r` (metres that each side of a vehicle has rolled), and for components `<name>.azimuth`, `<name>.elevation` (radians), `<name>.scan` (turns), `<name>.count` (what is left), `<name>.recoil` (1 at a shot of a gun or cannon, and back to 0 until the next one), `<name>.recoil_1` and so on (the same for the barrel at a single mount) and `<name>.spin` (rounds that a bundle of revolving barrels has moved on by, which starts and stops with the fire). The levers of the pilot give `stick_x`, `stick_y` (-1 to 1, to the right and back) and `throttle` (0 to 1, and 1.1 with full reheat). The state of flight gives `airspeed`, `climb` (metres per second), `altitude` (metres), `heading`, `pitch`, `bank`, `alpha` (radians), `mach`, `load`, `fuel` (kilograms) and `health` (0 to 1).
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

/// Moves parts along a line in proportion to an input, such as a barrel that recoils. Several slides of one part add up.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Slide {
    pub parts: Vec<String>,
    /// The same inputs as those of animations.
    pub input: String,
    /// Values of the input that belong to the two distances.
    #[serde(default = "unit_range")]
    pub from: [f64; 2],
    pub to: [Length; 2],
    /// Direction of the movement in the axes of the part that carries these parts; backward by default.
    #[serde(default = "backward")]
    #[schemars(with = "[f64; 3]")]
    pub direction: Vec3,
}

fn backward() -> Vec3 {
    Vec3::Z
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
