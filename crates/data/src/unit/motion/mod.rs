//! Ways in which units move.

mod aircraft;
mod cloud;
mod fixed;
mod helicopter;
mod missile;
mod ship;
mod vehicle;

pub use aircraft::{Aircraft, Engine, Leg, MassLimits, Overrides, Performance, Wing};
pub use cloud::Cloud;
pub use fixed::Fixed;
pub use helicopter::{Helicopter, Rotor};
pub use missile::{Missile, Stage};
pub use ship::{Beaching, Cushion, Dive, Flooding, Ship};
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
    /// Floats in the air, spreads and fades, such as chaff.
    Cloud(Cloud),
    /// Stands on the ground.
    Fixed(Fixed),
}
