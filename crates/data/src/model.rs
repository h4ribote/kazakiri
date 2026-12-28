//! Models: a GLB file with the meaning of its parts.

use crate::quantity::{Angle, Length, ModelPoint};
use crate::{IndexMap, Instrument, Vec3};
use schemars::JsonSchema;
use serde::Deserialize;

/// Inputs that units provide.
pub const INPUTS: [&str; UNIT.len()] = *UNIT.first_chunk().unwrap();
/// Inputs that every component provides, written behind its name and a dot.
pub const COMPONENT_INPUTS: [&str; COMPONENT.len()] = *COMPONENT.first_chunk().unwrap();

const UNIT: &[&str] = &[
    // Levers of the pilot.
    "stick_x",
    "stick_y",
    "throttle",
    // Parts of aircraft.
    "elevator",
    "aileron",
    "rudder",
    "flaps",
    "gear",
    "airbrake",
    "hook",
    "power",
    "reheat",
    // Missiles and bombs.
    "deployed",
    // Helicopters.
    "rotor",
    "rotor_speed",
    // Ships.
    "speed",
    "helm",
    "depth",
    "planes",
    "lift",
    // Vehicles.
    "steer",
    "travel_l",
    "travel_r",
    "swim",
    "screw",
    // State of flight.
    "airspeed",
    "mach",
    "altitude",
    "climb",
    "heading",
    "pitch",
    "bank",
    "load",
    "alpha",
    "fuel",
    "health",
];

const COMPONENT: &[&str] = &[
    "azimuth",
    "elevation",
    "scan",
    "count",
    "recoil",
    "spin",
    "out",
];

/// Inputs for the first of several like things of a component, which count from 1: barrels by their mounts, and the shuttles and shields of the starts of a deck.
pub const NUMBERED_INPUTS: [&str; 3] = ["recoil_1", "shuttle_1", "shield_1"];

/// Beginning of the inputs that tell how far a stage of the `setup` of a vehicle has come, before the name of the stage.
pub const SETUP_INPUT: &str = "setup.";

/// Name before the number and index of an input of the form of `NUMBERED_INPUTS`.
pub fn numbered(input: &str) -> Option<(&str, usize)> {
    let (name, number) = input.rsplit_once('_')?;
    let index = number.parse::<usize>().ok()?.checked_sub(1)?;
    NUMBERED_INPUTS.iter().any(|i| i.strip_suffix("_1") == Some(name)).then_some((name, index))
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
    /// Some names have a meaning of their own: the camera in the cockpit, on the bridge or at the hatch is at `eye`, that of the magnifying sight of a ship or a vehicle at `sight`, or at `sight_up` while the vehicle is set up, the smoke of an engine leaves at `nozzle`, and thin exhaust leaves every mount of a ship whose name begins with `funnel` and every one of a vehicle whose name begins with `exhaust`.
    #[serde(default)]
    pub mounts: IndexMap<String, Mount>,
    #[serde(default)]
    pub animations: IndexMap<String, Animation>,
    #[serde(default)]
    pub slides: IndexMap<String, Slide>,
    #[serde(default)]
    pub cycles: IndexMap<String, Cycle>,
    #[serde(default)]
    pub shows: IndexMap<String, Show>,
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
/// Inputs are `elevator`, `aileron`, `rudder`, `flaps`, `gear`, `airbrake`, `hook`, `power`, `reheat`, `deployed` (0 while the `brake` of a bomb or the parachute of a torpedo or a buoy is folded, and 1 while it is open), `speed` (0 to 1), `helm`, `depth` (metres by which a submarine lies deeper than afloat) and `planes` (its horizontal rudders, -1 to 1 for the bow up), `steer`, `travel_l` and `travel_r` (metres that each side of a vehicle has rolled), `swim` (0 on land to 1 while a vehicle is ready to swim), `screw` (metres that it has swum), and for components `<name>.azimuth`, `<name>.elevation` (radians), `<name>.scan` (turns), `<name>.count` (what is left), `<name>.recoil` (1 at a shot of a gun or cannon, and back to 0 until the next one), `<name>.recoil_1` and so on (the same for the barrel at a single mount), `<name>.spin` (rounds that a bundle of revolving barrels has moved on by, which starts and stops with the fire) and `<name>.out` (0 while a component with a `setup` is stowed, and 1 while it is ready). The starts of a deck, in their order, give `<name>.shuttle_1` (0 to 1 along a catapult) and `<name>.shield_1` (1 while the shield against the exhaust stands). Vehicles with a `setup` give `setup.<stage>` (0 to 1 while the stage moves). Helicopters have `rotor` (turns, from 0 to 1 and then from 0 again) and `rotor_speed` (0 to 1). The levers of the pilot give `stick_x`, `stick_y` (-1 to 1, to the right and back) and `throttle` (0 to 1, and 1.1 with full reheat). The state of flight gives `airspeed`, `climb` (metres per second), `altitude` (metres), `heading`, `pitch`, `bank`, `alpha` (radians), `mach`, `load`, `fuel` (kilograms) and `health` (0 to 1).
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

/// Shows parts only while an input lies in a range, such as a cover that is thrown off by a launch. A part of several of them is shown while all agree.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Show {
    pub parts: Vec<String>,
    /// The same inputs as those of animations. Units without the input always show the parts, and what hangs on a mount has the value 0 for every input.
    pub input: String,
    /// Lowest and highest value at which the parts are shown.
    pub from: [f64; 2],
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
