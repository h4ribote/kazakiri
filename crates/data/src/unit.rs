//! Units: everything that exists in the world, from ships to chaff clouds. A unit is a way of moving plus named components, and logic that connects their signals.

pub mod component;
pub mod logic;
pub mod motion;
mod setup;

use crate::quantity::{Area, Length};
use crate::{Id, IndexMap, Text, Vec3};
pub use component::Component;
use component::{Deck, Hold};
pub use logic::Block;
pub use motion::Motion;
pub use setup::Setup;
use motion::Fixed;
use schemars::JsonSchema;
use serde::Deserialize;
use std::fmt;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub name: Text,
    /// Name on the instruments of aircraft that carry the unit, such as "GANNET". Without it they shorten the English name.
    #[serde(default)]
    #[schemars(extend("pattern" = "^[A-Z0-9][A-Z0-9 .,:+/%()<>*#=-]{0,9}$", "description" = "Up to 10 capitals, digits, spaces and .,:+-/%()<>*#="))]
    pub short: Option<String>,
    #[serde(default)]
    pub description: Text,
    pub class: Class,
    /// Shown model; units without one are invisible.
    #[serde(default)]
    pub model: Option<Id>,
    /// Damage that destroys the unit.
    #[serde(default = "one")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub health: f64,
    /// Width of the body that shots and explosions meet. Aircraft, ships and vehicles take it from the dimensions of their motion.
    #[serde(default)]
    #[schemars(extend("above" = "0m", "most" = "1km"))]
    pub size: Option<Length>,
    /// Protection against shots and warheads.
    #[serde(default)]
    pub armor: Armor,
    /// Radar cross section.
    pub signature: Signature,
    /// Noise that a ship, a torpedo or a cloud makes in the water. Without it nobody hears the unit.
    #[serde(default)]
    pub noise: Option<Noise>,
    /// How warm the unit looks to optics that sense heat. Without it they never find the unit.
    #[serde(default)]
    pub heat: Option<Heat>,
    pub motion: Motion,
    #[serde(default)]
    pub components: IndexMap<String, Component>,
    /// Unfolding of a vehicle that some of its components need before they work.
    #[serde(default)]
    pub setup: Option<Setup>,
    /// Width, height and length while a hold carries the unit. Vehicles have those of their motion without it, and units that stand on the ground can only be carried with it.
    #[serde(default)]
    #[schemars(extend("above" = "0m", "most" = "100m"))]
    pub carried: Option<[Length; 3]>,
    /// Blocks by the name of the signal that each one produces. The order does not matter.
    #[serde(default)]
    #[schemars(extend("propertyNames" = { "pattern": "^[a-z0-9_.-]+$", "description": "lowercase letters, digits, \"_\", \"-\" and \".\"" }))]
    pub logic: IndexMap<String, Block>,
}

fn one() -> f64 {
    1.0
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Aircraft,
    Ship,
    Submarine,
    Vehicle,
    Structure,
    Missile,
    /// Runs through the water. Lists of classes that are empty leave it out.
    Torpedo,
    /// Lies in the water and waits. Lists of classes that are empty leave it out.
    Mine,
    /// Round of a cannon. Sensors and fuses that name no classes leave it out.
    Shell,
    Decoy,
}

impl Class {
    pub const ALL: [Class; 10] = [Class::Aircraft, Class::Ship, Class::Submarine, Class::Vehicle, Class::Structure, Class::Missile, Class::Torpedo, Class::Mine, Class::Shell, Class::Decoy];

    /// Whether a sensor or a fuse with a list of classes looks for this one. An empty list stands for everything except shells, torpedoes and mines.
    pub fn sought(self, list: &[Class]) -> bool {
        if list.is_empty() { !matches!(self, Class::Shell | Class::Torpedo | Class::Mine) } else { list.contains(&self) }
    }

    /// Whether a weapon with a list of classes is meant for this one. An empty list stands for everything except torpedoes and mines.
    pub fn attacked(self, list: &[Class]) -> bool {
        if list.is_empty() { !matches!(self, Class::Torpedo | Class::Mine) } else { list.contains(&self) }
    }

    /// Whether the class belongs to units that fight and that missions count, in contrast to weapons in flight and decoys.
    pub fn fights(self) -> bool {
        matches!(self, Class::Aircraft | Class::Ship | Class::Submarine | Class::Vehicle | Class::Structure)
    }

    /// Whether the class belongs to weapons on their way to a target.
    pub fn is_shot(self) -> bool {
        matches!(self, Class::Missile | Class::Torpedo | Class::Shell)
    }
}

/// Thickness of steel in millimetres that protects as well as each face of the body. Weapons whose `penetration` is lower do little damage.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Armor {
    #[schemars(range(min = 0.0))]
    pub front: f64,
    #[schemars(range(min = 0.0))]
    pub side: f64,
    #[schemars(range(min = 0.0))]
    pub rear: f64,
    #[schemars(range(min = 0.0))]
    pub top: f64,
}

/// Radar cross section seen from the front, the side and the rear.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Signature {
    pub front: Area,
    pub side: Area,
    pub rear: Area,
}

/// Noise at rest and at the highest speed. A sonar hears four times as much noise twice as far away. A cloud makes the noise at rest until it fades.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Noise {
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub quiet: f64,
    #[schemars(range(min = 0.0, max = 10000.0))]
    pub full: f64,
}

/// Warmth seen from the front, the side and the rear, as a multiple of what an optic just finds at its `range`.
///
/// The engine of an aircraft changes it: idle leaves 0.3 of it, full power without reheat all of it, and full reheat makes it 4 times as large. Missiles are only warm while a stage burns, and clouds during their time `burns`.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Heat {
    #[schemars(range(min = 0.0, max = 100.0))]
    pub front: f64,
    #[schemars(range(min = 0.0, max = 100.0))]
    pub side: f64,
    #[schemars(range(min = 0.0, max = 100.0))]
    pub rear: f64,
}

impl Unit {
    /// Whether the unit fights and missions count it. A buoy only listens for others, whatever its class.
    pub fn fights(&self) -> bool {
        self.class.fights() && !matches!(self.motion, Motion::Buoy(_))
    }

    /// Whether the unit lies in the water and waits for ships.
    pub fn is_mine(&self) -> bool {
        self.class == Class::Mine && matches!(self.motion, Motion::Buoy(_))
    }

    /// Whether the unit is a buoy with a sonar.
    pub fn is_listener(&self) -> bool {
        matches!(self.motion, Motion::Buoy(_)) && self.components.values().any(|c| matches!(c, Component::Sonar(_)))
    }

    /// Width, height and length in a hold, or `None` for units that cannot be carried.
    pub fn parcel(&self) -> Option<[f64; 3]> {
        let driven = || if let Motion::Vehicle(m) = &self.motion { Some([*m.width, *m.height, *m.length]) } else { None };
        self.carried.map(|size| size.map(|s| *s)).or_else(driven)
    }

    /// Surface on which helicopters land.
    pub fn deck(&self) -> Option<&Deck> {
        self.components.values().find_map(|c| if let Component::Deck(d) = c { Some(d) } else { None })
    }

    /// Holds with their names and their places among the components.
    pub fn holds(&self) -> impl Iterator<Item = (usize, &str, &Hold)> {
        self.components.iter().enumerate().filter_map(|(i, (name, c))| if let Component::Hold(h) = c { Some((i, name.as_str(), h)) } else { None })
    }

    /// Whether a human can take the place of the crew. What stands still needs something to look or to fire with.
    pub fn has_seat(&self) -> bool {
        match &self.motion {
            Motion::Aircraft(_) | Motion::Helicopter(_) | Motion::Ship(_) | Motion::Vehicle(_) => true,
            Motion::Fixed(_) => self.components.values().any(|c| matches!(c, Component::Launcher(_) | Component::Gun(_) | Component::Optic(_))),
            Motion::Missile(_) | Motion::Torpedo(_) | Motion::Buoy(_) | Motion::Cloud(_) => false,
        }
    }

    /// Point of the model that the position of the unit refers to.
    pub fn center(&self) -> Vec3 {
        match &self.motion {
            Motion::Aircraft(m) => m.center,
            Motion::Helicopter(m) => m.center,
            Motion::Ship(m) => m.center,
            Motion::Vehicle(m) => m.center,
            Motion::Missile(m) => m.center,
            Motion::Torpedo(m) => m.center,
            Motion::Buoy(_) | Motion::Cloud(_) | Motion::Fixed(_) => Vec3::ZERO,
        }
    }

    /// Lowest and highest corner of the box around the body, relative to the center in the axes of the model.
    pub fn body(&self) -> [Vec3; 2] {
        let cube = |default: f64| {
            let half = Vec3::splat(self.size.map_or(default, |s| *s) / 2.0);
            [-half, half]
        };
        let center = self.center();
        // A box around the center to both sides and to both ends, between two heights in the model.
        let upright = |width: f64, length: f64, low: f64, high: f64| [Vec3::new(-width / 2.0, low - center.y, -length / 2.0), Vec3::new(width / 2.0, high - center.y, length / 2.0)];
        let around = |points: &[Vec3]| {
            let points = || points.iter().map(|p| *p - center);
            [points().fold(Vec3::ZERO, Vec3::min), points().fold(Vec3::ZERO, Vec3::max)]
        };
        match &self.motion {
            Motion::Aircraft(m) => around(&m.hull),
            Motion::Helicopter(m) => around(&m.hull),
            // The superstructure of a ship is about as high as the ship is wide.
            Motion::Ship(m) => upright(*m.beam, *m.length, -*m.draft, m.dive.as_ref().map_or(*m.beam, |d| *d.top)),
            Motion::Vehicle(m) => upright(*m.width, *m.length, 0.0, *m.height),
            Motion::Missile(_) | Motion::Torpedo(_) => cube(0.5),
            Motion::Buoy(_) | Motion::Cloud(_) => cube(1.0),
            Motion::Fixed(Fixed { body: Some([width, height, length]), .. }) => upright(**width, **length, 0.0, **height),
            Motion::Fixed(_) => cube(10.0),
        }
    }
}

/// The name as it is written in a definition.
impl fmt::Display for Class {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", format!("{self:?}").to_lowercase())
    }
}
