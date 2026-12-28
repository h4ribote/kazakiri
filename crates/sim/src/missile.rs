//! Motion of missiles and clouds, and the logic that steers missiles and torpedoes.

use crate::air::{self, GRAVITY, SEA_DENSITY};
use crate::ballistics::{burning, stage_at};
use crate::flight::STEP;
use crate::logic::{Effect, Here, Signal};
use crate::mines;
use crate::torpedo;
use crate::unit::{MotionState, Unit};
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::Missile;

/// Angle between nose and flight path at the highest load that the air allows.
const STEEPEST_ATTACK: f64 = 0.3;
/// Time in seconds in which the nose of what sinks points down.
const TIPS: f64 = 0.4;
/// Least depth in metres of a cloud in the water.
const FLOATING: f64 = 0.1;
/// Time in seconds that a brake needs to open visibly.
const OPENING: f64 = 0.2;

#[derive(Clone, Debug, Default)]
pub struct MissileState {
    pub burning: bool,
    /// Sideways acceleration of the airframe.
    pub lift: DVec3,
    /// How far the brake of a bomb has opened, from 0 to 1.
    pub deployed: f64,
}

impl World {
    /// Runs the logic of every unit and sets its switches.
    pub(crate) fn think(&mut self) {
        let time = self.time();
        let mut pings = vec![];
        for unit in self.units.iter_mut().filter(|u| u.alive() && u.kind.program.slots > 0) {
            let kind = unit.kind.clone();
            let program = &kind.program;
            for (slot, source) in program.inputs.iter().enumerate() {
                unit.signals[slot] = unit.sense(*source, time, &self.terrain);
            }
            let load = match &kind.def.motion {
                Motion::Missile(spec) => agility(spec, air::at(unit.position.y).density, unit.velocity.length()).min(spec.max_load * GRAVITY),
                Motion::Torpedo(spec) => torpedo::agility(spec, unit.velocity.length()),
                _ => 0.0,
            };
            program.run(&mut unit.signals, &mut unit.memory, &Here { time, position: unit.position, velocity: unit.velocity, load, terrain: &self.terrain });
            for (effect, slot) in &program.effects {
                match (effect, unit.signals[*slot]) {
                    (Effect::On(component), Signal::Flag(on)) => unit.equipment[*component].on = on,
                    (Effect::Ping, Signal::Flag(true)) => pings.push(unit.id),
                    _ => {}
                }
            }
        }
        // Those that cannot ping yet try again.
        pings.into_iter().for_each(|id| _ = self.ping(id));
    }

    /// Moves missiles, torpedoes, mines and clouds by one step. Missiles and torpedoes pass through every obstacle here, and `settle` finds what they have touched on their way.
    pub(crate) fn move_missiles(&mut self) {
        let time = self.time();
        for unit in self.units.iter_mut().filter(|u| u.alive()) {
            let kind = unit.kind.clone();
            match &kind.def.motion {
                Motion::Missile(spec) => fly(unit, spec, time),
                Motion::Torpedo(spec) => torpedo::run(unit, spec, &self.terrain),
                Motion::Buoy(spec) => mines::settle(unit, spec, &self.terrain),
                Motion::Cloud(spec) => {
                    // What makes noise in the water falls into it first.
                    let falls = kind.def.noise.is_some() && unit.position.y >= 0.0;
                    if falls {
                        unit.velocity.y -= GRAVITY * STEP;
                    } else {
                        unit.velocity += (DVec3::NEG_Y * *spec.sink - unit.velocity) * (STEP / spec.slowing.max(STEP));
                    }
                    // One in the water stays there.
                    let highest = if unit.position.y < 0.0 { -FLOATING } else { f64::INFINITY };
                    unit.position += unit.velocity * STEP;
                    let (x, z) = (unit.position.x, unit.position.z);
                    let lowest = if falls || highest < 0.0 { self.terrain.ground(x, z) } else { self.terrain.surface(x, z) };
                    unit.position.y = unit.position.y.min(highest).max(lowest);
                }
                _ => {}
            }
        }
    }
}

/// Thrust per mass of the stage that burns at an age, with the speed that it holds. A rocket in a high arc has to fly as calculated: its engine may burn for a part of a step only, and the stage at the middle of the step counts, which no rounding changes.
fn thrust(spec: &Missile, age: f64, charge: Option<f64>, sound: f64) -> (f64, Option<f64>) {
    let (share, moment) = charge.map_or((1.0, age), |c| (((c * burning(&spec.stages) - age) / STEP).clamp(0.0, 1.0), age + STEP / 2.0));
    stage_at(&spec.stages, moment).map_or((0.0, None), |(stage, _)| (*stage.acceleration * share, stage.speed.map(|s| s.at(sound))))
}

/// Sideways acceleration that the air allows. The airframe may bear less.
fn agility(spec: &Missile, density: f64, speed: f64) -> f64 {
    if speed > *spec.stall_speed { spec.max_load * GRAVITY * density * speed * speed / (SEA_DENSITY * spec.corner_speed.powi(2)) } else { 0.0 }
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

/// Way of a missile through the air.
pub(crate) struct Course {
    pub position: DVec3,
    pub velocity: DVec3,
    /// Direction of the nose, which counts only without a speed.
    pub nose: DVec3,
    pub lift: DVec3,
    /// Share of the burning time of a rocket in a high arc.
    pub charge: Option<f64>,
}

impl Course {
    /// Moves on by a time with a wanted acceleration to the side. Returns whether an engine burns, and the direction of the nose.
    pub fn advance(&mut self, spec: &Missile, steering: Option<DVec3>, age: f64, time: f64) -> (bool, DVec3) {
        let air = air::at(self.position.y);
        let speed = self.velocity.length();
        let along = if speed > 1.0 { self.velocity / speed } else { self.nose };

        let possible = agility(spec, air.density, speed);
        let wanted = steering.map_or(DVec3::ZERO, |turn| limited((DVec3::Y - along * along.y) * GRAVITY, turn - along * turn.dot(along), possible.min(spec.max_load * GRAVITY)));
        self.lift += (wanted - self.lift) * (time / spec.response.max(time));
        self.lift -= along * self.lift.dot(along);
        let lift = self.lift.length();
        let attack = if possible > 0.0 { STEEPEST_ATTACK * (lift / possible).min(1.0) } else { 0.0 };

        // Drag takes at most the whole speed within a step.
        let drag = (0.5 * air.density * speed * speed * spec.drag_at(age) + lift * attack.sin()).min(speed / time);
        let (strongest, held) = thrust(spec, age, self.charge, air.sound);
        let push = held.map_or(strongest, |v| (drag + GRAVITY * along.y + 2.0 * (v - speed)).clamp(0.0, strongest));

        self.velocity += (along * push - self.velocity.normalize_or_zero() * drag + self.lift - DVec3::Y * GRAVITY) * time;
        self.position += self.velocity * time;
        (strongest > 0.0, along + self.lift.normalize_or_zero() * attack.tan())
    }
}

fn fly(unit: &mut Unit, spec: &Missile, time: f64) {
    let (steering, nose, age) = (unit.steering(), unit.forward(), time - unit.born);
    let charge = unit.launch.and_then(|l| l.lobbed).map(|l| l.charge);
    let MotionState::Missile(state) = &mut unit.motion else { return };
    if let Some(speed) = spec.sinks.filter(|_| unit.position.y < 0.0) {
        *state = MissileState::default();
        unit.velocity = DVec3::NEG_Y * *speed;
        unit.position += unit.velocity * STEP;
        unit.attitude = turned(unit.attitude, nose.lerp(DVec3::NEG_Y, STEP / TIPS));
        return;
    }
    let mut course = Course { position: unit.position, velocity: unit.velocity, nose, lift: state.lift, charge };
    let (burning, nose) = course.advance(spec, steering, age, STEP);
    (state.burning, state.lift) = (burning, course.lift);
    state.deployed = spec.brake.map_or(0.0, |b| ((age - *b.after) / OPENING).clamp(0.0, 1.0));
    (unit.position, unit.velocity) = (course.position, course.velocity);
    unit.attitude = turned(unit.attitude, nose);
}

/// Attitude with the nose along a direction, reached the shortest way while the wings slowly become level.
pub(crate) fn turned(attitude: DQuat, nose: DVec3) -> DQuat {
    let nose = nose.normalize();
    let attitude = DQuat::from_rotation_arc(attitude * DVec3::NEG_Z, nose) * attitude;
    let tilt = (attitude * DVec3::X).y;
    (DQuat::from_axis_angle(nose, 2.0 * tilt * STEP) * attitude).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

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
