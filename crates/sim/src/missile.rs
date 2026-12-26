//! Motion of missiles and clouds, and the logic that steers them.

use crate::air::{self, GRAVITY, SEA_DENSITY};
use crate::flight::STEP;
use crate::logic::{Effect, Here, Signal};
use crate::unit::{MotionState, Unit};
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::Missile;
use kazakiri_terrain::Terrain;

/// Angle between nose and flight path at the highest load that the air allows.
const STEEPEST_ATTACK: f64 = 0.3;

/// Why a missile or a cloud has come to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Lifetime,
    Water,
    Land,
}

#[derive(Clone, Debug, Default)]
pub struct MissileState {
    pub burning: bool,
    /// Set at the end of the lifetime or at the contact with the surface, where the missile then stays.
    pub spent: Option<End>,
    /// Sideways acceleration of the airframe.
    pub lift: DVec3,
}

/// Smallest distance during a step in which the offset between two units changes at a constant rate, with the time within the step at which it occurs.
pub fn closest_approach(offset: DVec3, velocity: DVec3, duration: f64) -> (f64, f64) {
    let speed = velocity.length_squared();
    let time = if speed > 0.0 { (-offset.dot(velocity) / speed).clamp(0.0, duration) } else { 0.0 };
    ((offset + velocity * time).length(), time)
}

impl Unit {
    /// Whether a missile or a cloud has come to its end by itself. Such units wait for their removal and no longer act.
    pub fn spent(&self, time: f64) -> Option<End> {
        match (&self.motion, &self.kind.def.motion) {
            (MotionState::Missile(s), _) => s.spent,
            (MotionState::Cloud, Motion::Cloud(c)) => (time - self.born > *c.lifetime).then_some(End::Lifetime),
            _ => None,
        }
    }
}

impl World {
    /// Runs the logic of every unit and sets its switches.
    pub(crate) fn think(&mut self) {
        let time = self.time();
        for unit in self.units.iter_mut().filter(|u| u.alive() && u.kind.program.slots > 0) {
            let kind = unit.kind.clone();
            let program = &kind.program;
            for (slot, source) in program.inputs.iter().enumerate() {
                unit.signals[slot] = unit.sense(*source, time, &self.terrain);
            }
            program.run(&mut unit.signals, &mut unit.memory, &Here { time, position: unit.position, velocity: unit.velocity, terrain: &self.terrain });
            for (effect, slot) in &program.effects {
                if let (Effect::On(component), Signal::Flag(on)) = (effect, unit.signals[*slot]) {
                    unit.equipment[*component].on = on;
                }
            }
        }
    }

    /// Moves missiles and clouds by one step.
    pub(crate) fn move_missiles(&mut self) {
        let time = self.time();
        for unit in &mut self.units {
            let kind = unit.kind.clone();
            match &kind.def.motion {
                Motion::Missile(spec) => fly(unit, spec, time, &self.terrain),
                Motion::Cloud(spec) => {
                    unit.velocity += (DVec3::NEG_Y * *spec.sink - unit.velocity) * (STEP / spec.slowing.max(STEP));
                    unit.position += unit.velocity * STEP;
                    unit.position.y = unit.position.y.max(self.terrain.surface(unit.position.x, unit.position.z));
                }
                _ => {}
            }
        }
    }
}

/// Thrust per mass of the stage that burns at an age, with the speed that it holds.
fn thrust(spec: &Missile, age: f64, sound: f64) -> (f64, Option<f64>) {
    let mut end = 0.0;
    for stage in &spec.stages {
        end += *stage.time;
        if age < end {
            return (*stage.acceleration, stage.speed.map(|s| s.at(sound)));
        }
    }
    (0.0, None)
}

/// Sideways acceleration within the limit. Carrying the weight comes first, and the turn gets what is left.
fn limited(holding: DVec3, turn: DVec3, limit: f64) -> DVec3 {
    if (holding + turn).length() <= limit {
        return holding + turn;
    }
    let holding = holding.clamp_length_max(limit);
    let (a, b, c) = (turn.length_squared(), holding.dot(turn), holding.length_squared() - limit * limit);
    let share = if a > 0.0 { (-b + (b * b - a * c).max(0.0).sqrt()) / a } else { 0.0 };
    holding + turn * share.clamp(0.0, 1.0)
}

fn fly(unit: &mut Unit, spec: &Missile, time: f64, terrain: &Terrain) {
    // A destroyed missile falls without thrust and control.
    let alive = unit.alive();
    let steering = if alive { unit.steering() } else { None };
    let age = time - unit.launch.map_or(unit.born, |l| l.time);
    let MotionState::Missile(state) = &mut unit.motion else { return };
    if state.spent.is_some() {
        return;
    }
    if age > *spec.lifetime {
        (state.spent, state.burning) = (Some(End::Lifetime), false);
        return;
    }
    let air = air::at(unit.position.y);
    let speed = unit.velocity.length();
    let along = if speed > 1.0 { unit.velocity / speed } else { unit.attitude * DVec3::NEG_Z };

    let highest = spec.max_load * GRAVITY;
    let possible = if speed > *spec.stall_speed { highest * air.density * speed * speed / (SEA_DENSITY * spec.corner_speed.powi(2)) } else { 0.0 };
    let wanted = steering.map_or(DVec3::ZERO, |turn| limited((DVec3::Y - along * along.y) * GRAVITY, turn - along * turn.dot(along), highest.min(possible)));
    state.lift += (wanted - state.lift) * (STEP / spec.response.max(STEP));
    state.lift -= along * state.lift.dot(along);
    let lift = state.lift.length();
    let attack = if possible > 0.0 { STEEPEST_ATTACK * (lift / possible).min(1.0) } else { 0.0 };

    let drag = 0.5 * air.density * speed * speed * spec.drag + lift * attack.sin();
    let (strongest, held) = if alive { thrust(spec, age, air.sound) } else { (0.0, None) };
    let push = held.map_or(strongest, |v| (drag + GRAVITY * along.y + 2.0 * (v - speed)).clamp(0.0, strongest));
    state.burning = strongest > 0.0;

    let start = unit.position;
    unit.velocity += (along * (push - drag) + state.lift - DVec3::Y * GRAVITY) * STEP;
    unit.position += unit.velocity * STEP;
    unit.attitude = turned(unit.attitude, along + state.lift.normalize_or_zero() * attack.tan());

    let ground = terrain.ground(unit.position.x, unit.position.z);
    let surface = ground.max(0.0);
    if unit.position.y <= surface {
        let share = ((start.y - surface) / (start.y - unit.position.y).max(1e-9)).clamp(0.0, 1.0);
        unit.position = start.lerp(unit.position, share).with_y(surface);
        (state.spent, state.burning) = (Some(if ground < 0.0 { End::Water } else { End::Land }), false);
    }
}

/// Attitude with the nose along a direction, reached the shortest way while the wings slowly become level.
fn turned(attitude: DQuat, nose: DVec3) -> DQuat {
    let nose = nose.normalize();
    let attitude = DQuat::from_rotation_arc(attitude * DVec3::NEG_Z, nose) * attitude;
    let tilt = (attitude * DVec3::X).y;
    (DQuat::from_axis_angle(nose, 2.0 * tilt * STEP) * attitude).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_approach_lies_within_the_step() {
        let (distance, time) = closest_approach(DVec3::new(-5.0, 3.0, 0.0), DVec3::X * 1000.0, STEP);
        assert!((distance - 3.0).abs() < 1e-9 && (time - 0.005).abs() < 1e-9);
        assert_eq!(closest_approach(DVec3::X * 20.0, DVec3::X, STEP), (20.0, 0.0));
        let (distance, time) = closest_approach(DVec3::X * 20.0, DVec3::NEG_X * 600.0, STEP);
        assert!((distance - 15.0).abs() < 1e-9 && time == STEP);
        assert_eq!(closest_approach(DVec3::Y * 2.0, DVec3::ZERO, STEP), (2.0, 0.0));
    }

    #[test]
    fn weight_is_carried_before_turning() {
        let holding = DVec3::Y * GRAVITY;
        assert_eq!(limited(holding, DVec3::X * 5.0, 100.0), holding + DVec3::X * 5.0);
        let hard = limited(holding, DVec3::X * 500.0, 50.0);
        assert!((hard.length() - 50.0).abs() < 1e-9 && (hard.y - GRAVITY).abs() < 1e-9);
        assert!((limited(holding, DVec3::X * 500.0, 4.0).length() - 4.0).abs() < 1e-9);
    }

    #[test]
    fn wings_become_level() {
        let mut q = DQuat::from_rotation_z(1.0);
        for _ in 0..1200 {
            q = turned(q, DVec3::new(0.3, 0.1, -1.0));
        }
        assert!((q * DVec3::X).y.abs() < 1e-3 && (q * DVec3::Y).y > 0.9);
    }
}
