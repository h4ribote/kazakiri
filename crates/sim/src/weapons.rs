//! Launchers, guns and automatic fire control.

use crate::event::Refusal;
use crate::unit::UnitId;
use crate::world::World;

impl World {
    /// Whether a launcher could release now, given the current target of the unit.
    pub fn can_launch(&self, _unit: UnitId, _component: usize) -> Result<(), Refusal> {
        Err(Refusal::Empty)
    }

    /// Releases one unit from a launcher.
    pub(crate) fn launch(&mut self, unit: UnitId, component: usize) -> Result<UnitId, Refusal> {
        self.can_launch(unit, component)?;
        Err(Refusal::Empty)
    }

    /// Engages contacts with automatic fire control and fires guns.
    pub(crate) fn defend(&mut self) {}
}
