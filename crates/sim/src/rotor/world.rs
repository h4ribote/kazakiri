//! Helicopters in the world: their movement, trees in the way of the rotor, damage to the engines and the fall of wrecks.

use super::{Helicopter, State};
use crate::air::GRAVITY;
use crate::deck::Floor;
use crate::flight::{Crash, STEP};
use crate::unit::{MotionState, Unit};
use crate::world::{STEPS_PER_TICK, World};
use glam::{DQuat, DVec3};
use kazakiri_terrain::Terrain;

/// Share of the health below which the engines fail.
const ENGINES: f64 = 0.35;
/// Speed of a wreck at which the air carries its weight.
const WRECK_SPEED: f64 = 90.0;
/// Height in metres that no tree exceeds, and share of the radius of the rotor within which branches break it.
const TALLEST: f64 = 45.0;
const BLADES: f64 = 0.9;

impl State {
    /// Lets a wreck fall. Returns true when it hits the surface.
    pub(crate) fn fall(&mut self, terrain: &Terrain) -> bool {
        if self.crash.is_some() {
            return false;
        }
        (self.power, self.on_ground) = (0.0, false);
        // The rotor breaks away from the air little by little.
        self.rotor = (self.rotor - STEP / 3.0).max(0.0);
        let drag = self.velocity * self.velocity.length() * GRAVITY / WRECK_SPEED.powi(2);
        self.velocity += (DVec3::NEG_Y * GRAVITY - drag) * STEP;
        self.position += self.velocity * STEP;
        self.attitude = (self.attitude * DQuat::from_scaled_axis(self.spin * STEP)).normalize();
        let ground = terrain.ground(self.position.x, self.position.z);
        if self.position.y > ground.max(0.0) + 1.0 {
            return false;
        }
        self.crash = Some(if ground < 0.0 { Crash::Water } else { Crash::Ground });
        true
    }

    /// Lines through the rotor and the airframe, along which the helicopter meets things.
    pub(crate) fn frame(&self, craft: &Helicopter) -> [(DVec3, DVec3); 3] {
        let hull = || craft.spec.hull.iter().copied();
        let end = |sign: f64| hull().max_by(|a, b| (sign * a.z).total_cmp(&(sign * b.z))).unwrap_or(craft.spec.center);
        [(craft.rim(0), craft.rim(4)), (craft.rim(2), craft.rim(6)), (end(-1.0), end(1.0))].map(|(a, b)| (self.place(craft, a), self.place(craft, b)))
    }
}

/// Lets the engines of a badly damaged helicopter fail.
pub(crate) fn weaken(unit: &mut Unit) {
    if let MotionState::Helicopter(state) = &mut unit.motion {
        state.broken |= unit.health < ENGINES * unit.kind.def.health;
    }
}

/// Lets the engines of a helicopter work again as soon as enough of it is repaired.
pub(crate) fn recover(unit: &mut Unit) {
    if let MotionState::Helicopter(state) = &mut unit.motion {
        state.broken &= unit.health < ENGINES * unit.kind.def.health;
    }
}

impl World {
    pub(crate) fn move_helicopters(&mut self) {
        if !self.units.iter().any(|u| u.hover().is_some()) {
            return;
        }
        let decks = self.decks();
        let mut moved = vec![];
        for unit in self.units.iter().filter(|u| u.alive()) {
            let MotionState::Helicopter(state) = &unit.motion else { continue };
            let craft = unit.kind.helicopter.as_ref().unwrap();
            let mut state = (**state).clone();
            let floor = Floor::below(&self.terrain, &decks, state.position - DVec3::Y * craft.stature(state.gear), state.lashed.map(|l| l.ship));
            state.step(craft, floor, &unit.controls.wish);
            // The place changes slowly enough for a look at the trees in every tick, which is shifted by the unit.
            let turn = self.steps + (unit.id.phase() * STEPS_PER_TICK as f64) as u64;
            if turn.is_multiple_of(STEPS_PER_TICK) && !state.on_ground && state.crash.is_none() {
                let disc = state.place(craft, craft.spec.rotor.at);
                let reach = BLADES * *craft.spec.rotor.radius;
                let low = disc.y < self.terrain.surface(disc.x, disc.z) + TALLEST;
                if low && self.terrain.trees_near(disc.x, disc.z, reach).any(|t| t.foot.y + t.height > disc.y && self.felled.get(t.id).is_none()) {
                    state.crash = Some(Crash::Ground);
                }
            }
            moved.push((unit.id, state));
        }
        for (id, moved) in moved {
            let unit = self.get_mut(id).unwrap();
            (unit.position, unit.velocity, unit.attitude) = (moved.position, moved.velocity, moved.attitude);
            if let MotionState::Helicopter(state) = &mut unit.motion {
                **state = moved;
            }
        }
    }
}
