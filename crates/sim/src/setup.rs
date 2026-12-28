//! Whatever comes out before it works: single components such as masts, and whole vehicles that stand still and unfold.

use crate::event::{Event, Refusal};
use crate::unit::{MotionState, Unit};
use crate::vehicle::{CRAWL, steepness, water_under};
use crate::world::{TICK, World};
use kazakiri_data::unit::{Component, Motion, Setup};
use kazakiri_terrain::Terrain;

/// Name of the setup of the whole vehicle in events. No component has it.
pub const SETUP: &str = "setup";
/// Angle to the rest position up to which a turret counts as stowed.
const STOWED: f64 = 1e-3;

/// How far a vehicle with a `setup` has unfolded.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SetupState {
    /// The crew wants the vehicle set up. Until it is packed again, it stands still.
    pub wanted: bool,
    /// Seconds of the time for setting up that are done.
    pub done: f64,
}

/// How far out a component is at last while it is switched on or off.
pub(crate) fn settled(spec: &Component, on: bool) -> f64 {
    if spec.setup().is_none() || (on && !has_doors(spec) && !hangs(spec)) { 1.0 } else { 0.0 }
}

/// Whether a component hangs on a cable below a helicopter, where it goes down only over water.
fn hangs(spec: &Component) -> bool {
    matches!(spec, Component::Sonar(s) if s.dipped.is_some())
}

/// Whether a component lies behind doors, which open only for a release.
pub(crate) fn has_doors(spec: &Component) -> bool {
    matches!(spec, Component::Launcher(l) if l.setup.is_some())
}

/// Whether a component of a submarine works at any depth, and not only while it stands out of the water.
pub(crate) fn dives(spec: &Component) -> bool {
    matches!(spec, Component::Sonar(_))
}

/// Why a vehicle cannot set up at the place at which it stands.
pub(crate) fn site(terrain: &Terrain, unit: &Unit) -> Result<(), Refusal> {
    let (Some(setup), Motion::Vehicle(spec)) = (&unit.kind.def.setup, &unit.kind.def.motion) else { return Err(Refusal::Unknown) };
    if water_under(terrain, unit) > 0.0 {
        return Err(Refusal::Wet);
    }
    if steepness(terrain, spec, unit.position.x, unit.position.z) > *setup.steepest { Err(Refusal::Steep) } else { Ok(()) }
}

impl World {
    /// Moves every component with a `setup` out while it is switched on, and back while it is not or while a submarine is too deep for it, and goes on with setting up and packing vehicles. Doors open while a release is wanted, and the sonar of a helicopter goes down while it hovers low over water. Broken components stay where they are.
    pub(crate) fn set_up(&mut self) {
        let now = self.time();
        let dipping = self.dipping();
        let World { units, terrain, events, .. } = self;
        for unit in units.iter_mut().filter(|u| u.alive()) {
            let high = unit.raises_masts();
            for (state, e) in unit.equipment.iter_mut().zip(&unit.kind.equipment).filter(|(state, _)| state.working) {
                if let Some(time) = e.spec.setup() {
                    let step = TICK / *time;
                    let free = if hangs(&e.spec) { dipping.contains(&unit.id) } else { high || dives(&e.spec) };
                    let wanted = if has_doors(&e.spec) { now < state.opened } else { state.on && free };
                    state.out = (state.out + if wanted { step } else { -step }).clamp(0.0, 1.0);
                }
            }
            if let Some(Err(reason)) = unit.unfold(terrain)
                && unit.manned
            {
                events.push(Event::Refused { unit: unit.id, component: SETUP.into(), reason });
            }
        }
    }

    /// Whether an automatic crew could set its vehicle up where it is.
    pub(crate) fn can_set_up(&self, unit: &Unit) -> bool {
        site(&self.terrain, unit).is_ok()
    }

    /// Share of the setup of a vehicle that is done, from 0 while it is packed to 1, and whether the crew wants it set up; `None` for units without a `setup`.
    pub fn setup(&self, unit: &Unit) -> Option<(f64, bool)> {
        unit.setup.map(|s| (s.done / unit.kind.def.setup.as_ref().map_or(1.0, Setup::time), s.wanted))
    }
}

impl Unit {
    /// Brings every component to where its switch leads it at last, and those that the vehicle unfolds to where they are now.
    pub(crate) fn settle_components(&mut self) {
        let high = self.raises_masts();
        for (state, e) in self.equipment.iter_mut().zip(&self.kind.equipment) {
            state.out = settled(&e.spec, state.on && (high || dives(&e.spec)));
        }
        self.join_setup();
    }

    /// Lets the vehicle stand set up and ready, as one that has arrived long ago.
    pub(crate) fn stand_ready(&mut self) {
        self.setup = self.kind.def.setup.as_ref().map(|s| SetupState { wanted: true, done: s.time() });
        self.join_setup();
    }

    /// Whether everything is unfolded and works. Units without a `setup` never are.
    pub fn is_set_up(&self) -> bool {
        self.setup.is_some_and(|s| s.wanted) && self.is_raised()
    }

    /// Whether the last stage is done. A vehicle that packs stays raised until its turrets are stowed.
    pub(crate) fn is_raised(&self) -> bool {
        self.setup.zip(self.kind.def.setup.as_ref()).is_some_and(|(state, setup)| state.done >= setup.time())
    }

    /// Whether nothing of a setup keeps the vehicle from driving.
    pub fn is_packed(&self) -> bool {
        self.setup.is_none_or(|s| !s.wanted && s.done == 0.0)
    }

    /// Whether a component works only while the vehicle is set up.
    pub fn unfolds(&self, component: usize) -> bool {
        self.kind.def.setup.as_ref().is_some_and(|s| s.needs.contains(&self.kind.equipment[component].name))
    }

    /// Lets the components of the setup work while it is complete, and only then.
    fn join_setup(&mut self) {
        let out = if self.is_set_up() { 1.0 } else { 0.0 };
        for i in (0..self.equipment.len()).filter(|i| self.unfolds(*i)).collect::<Vec<_>>() {
            self.equipment[i].out = out;
        }
    }

    /// Whether everything that the vehicle unfolds points as it does at rest. Broken components stay as they are and count as stowed.
    fn is_stowed(&self) -> bool {
        let rests = |i: usize| {
            let state = &self.equipment[i];
            let base = self.kind.equipment[i].base.map_or(0.0, |b| self.equipment[b].azimuth);
            !state.working || ((state.azimuth - base).abs() < STOWED && state.elevation.abs() < STOWED)
        };
        (0..self.equipment.len()).all(|i| !self.unfolds(i) || rests(i))
    }

    /// Goes on with setting up or packing for a tick. The first moment at rest shows whether the place is suitable; if it is not, the crew gives up and the reason is returned. `None` without a `setup`.
    fn unfold(&mut self, terrain: &Terrain) -> Option<Result<(), Refusal>> {
        let kind = self.kind.clone();
        let (setup, mut state) = (kind.def.setup.as_ref()?, self.setup?);
        let MotionState::Vehicle(vehicle) = &self.motion else { return None };
        let begins = state.wanted && state.done == 0.0;
        let mut result = Ok(());
        if begins && vehicle.speed.abs() >= CRAWL {
            return Some(result);
        }
        if begins {
            result = site(terrain, self);
            state.wanted = result.is_ok();
        }
        if state.wanted {
            state.done = (state.done + TICK).min(setup.time());
        } else if self.is_stowed() {
            state.done = (state.done - TICK / setup.packing).max(0.0);
        }
        self.setup = Some(state);
        self.join_setup();
        Some(result)
    }
}
