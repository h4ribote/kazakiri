//! Motion of ships.

use crate::world::World;

#[derive(Clone, Debug, Default)]
pub struct ShipState {
    /// Speed as a share of the highest speed.
    pub throttle: f64,
    /// Rudder from -1 to 1, positive to the right.
    pub helm: f64,
}

impl World {
    /// Moves ships by one step, including those that sink.
    pub(crate) fn move_ships(&mut self) {}
}
