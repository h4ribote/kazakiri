//! Ways in which units move.

mod aircraft;
mod buoy;
mod cloud;
mod fixed;
mod helicopter;
mod missile;
mod ship;
mod torpedo;
mod vehicle;

pub use aircraft::{Aircraft, Engine, Leg, MassLimits, Overrides, Performance, Wing};
pub use buoy::Buoy;
pub use cloud::Cloud;
pub use fixed::Fixed;
pub use helicopter::{Helicopter, Rotor};
pub use missile::{Brake, Missile, Stage};
pub use ship::{Beaching, Cushion, Dive, Flooding, Ship};
pub use torpedo::Torpedo;
pub use vehicle::{Steering, Swims, Vehicle};

use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Motion {
    /// Winged aircraft with full flight dynamics, solved from its stated performance.
    Aircraft(Box<Aircraft>),
    /// Hangs below a rotor, hovers and lands anywhere on level ground.
    Helicopter(Box<Helicopter>),
    /// Floats on the sea. It dives with a table `dive`, runs onto beaches with a table `beaching`, and goes over flat land with a table `cushion`.
    Ship(Ship),
    /// Drives over land on tracks or wheels.
    Vehicle(Vehicle),
    Missile(Missile),
    /// Runs through the water, into which it falls after a release above it.
    Torpedo(Torpedo),
    /// Stays at a place in the water, such as a mine.
    Buoy(Buoy),
    /// Floats in the air or, after a release under water, in the water, spreads and fades, such as chaff.
    Cloud(Cloud),
    /// Stands on the ground.
    Fixed(Fixed),
}
