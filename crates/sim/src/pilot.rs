//! Automatic pilots and captains: they follow routes and carry out attacks with the same commands that a human has.

use crate::world::World;

/// Orders of a unit that no human controls.
#[derive(Clone, Debug, Default)]
pub struct Orders {
    pub given: kazakiri_data::mission::Orders,
    /// Index of the next point of the route.
    pub next: usize,
}

impl World {
    /// Decides about course, speed and attacks of every unit without a human.
    pub(crate) fn steer(&mut self) {}
}
