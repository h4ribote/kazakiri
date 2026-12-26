//! Motion of missiles and clouds.

use crate::world::World;

#[derive(Clone, Debug, Default)]
pub struct MissileState {
    pub burning: bool,
}

impl World {
    /// Runs the logic of every unit.
    pub(crate) fn think(&mut self) {}

    /// Moves missiles and clouds by one step.
    pub(crate) fn move_missiles(&mut self) {}
}
