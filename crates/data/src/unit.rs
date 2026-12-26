//! Units: everything that exists in the world, from ships to chaff clouds. A unit is a way of moving plus named components, and logic that connects their signals.

pub mod component;
pub mod logic;
pub mod motion;

use crate::quantity::{Area, Length};
use crate::{Id, IndexMap, Text};
pub use component::Component;
pub use logic::Block;
pub use motion::Motion;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub name: Text,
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
    #[schemars(extend("above" = "0m"))]
    pub size: Option<Length>,
    /// Protection against shots and warheads.
    #[serde(default)]
    pub armor: Armor,
    /// Radar cross section.
    pub signature: Signature,
    pub motion: Motion,
    #[serde(default)]
    pub components: IndexMap<String, Component>,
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
    Vehicle,
    Structure,
    Missile,
    Decoy,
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
