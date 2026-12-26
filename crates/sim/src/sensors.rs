//! Radars, jammers, warning receivers and datalinks.

use crate::picture::Threat;
use crate::unit::UnitId;
use crate::world::World;

impl World {
    /// Looks with every radar whose turn it is, updates the pictures of the sides and fills the signals of the components.
    pub(crate) fn sense(&mut self) {}

    /// Radars that the warning receivers of a unit hear now.
    pub fn threats(&self, _unit: UnitId) -> Vec<Threat> {
        vec![]
    }
}
