//! Components that come out before they work, such as masts and raised antennas.

use crate::unit::Unit;
use crate::world::{TICK, World};
use kazakiri_data::unit::Component;

/// How far out a component is at last while it is switched on or off.
pub(crate) fn settled(spec: &Component, on: bool) -> f64 {
    if on || spec.setup().is_none() { 1.0 } else { 0.0 }
}

impl World {
    /// Moves every component with a `setup` out while it is switched on, and back while it is not. Broken ones stay where they are.
    pub(crate) fn set_up(&mut self) {
        for unit in self.units.iter_mut().filter(|u| u.alive()) {
            for (state, e) in unit.equipment.iter_mut().zip(&unit.kind.equipment).filter(|(state, _)| state.working) {
                if let Some(time) = e.spec.setup() {
                    let step = TICK / *time;
                    state.out = (state.out + if state.on { step } else { -step }).clamp(0.0, 1.0);
                }
            }
        }
    }
}

impl Unit {
    /// Brings every component to where its switch leads it at last.
    pub(crate) fn settle_components(&mut self) {
        for (state, e) in self.equipment.iter_mut().zip(&self.kind.equipment) {
            state.out = settled(&e.spec, state.on);
        }
    }
}
