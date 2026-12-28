//! Torpedoes: how they run through the water, and the wires over which the units that have released them tell where the target is.

use crate::flight::STEP;
use crate::missile::turned;
use crate::picture::ContactId;
use crate::sensors::Homing;
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::{TICK, World};
use glam::{DQuat, DVec3};
use kazakiri_data::unit::motion::Torpedo;
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_terrain::Terrain;

/// Time constant in seconds with which the engine reaches its speed.
const GAIN: f64 = 1.0;
/// Steepest course up or down.
const STEEPEST: f64 = 0.52;
/// Depth in metres above which a torpedo does not rise.
const HIGHEST: f64 = 1.0;
/// Speed in metres per second below which the course is that of the nose.
const STILL: f64 = 0.5;

#[derive(Clone, Debug, Default)]
pub struct TorpedoState {
    /// It has met the water, in which it stays.
    pub wet: bool,
    /// Way through the water so far.
    pub way: f64,
    /// Wire that has run out so far, from both ends.
    paid: f64,
    /// Place and velocity of the target as last told over the wire, which still holds.
    pub(crate) told: Option<(DVec3, DVec3)>,
    /// What the sonar follows.
    pub(crate) homing: Option<Homing>,
}

impl TorpedoState {
    pub(crate) fn new(wet: bool) -> TorpedoState {
        TorpedoState { wet, ..TorpedoState::default() }
    }
}

/// Turns a course toward another direction by an angle at most.
fn toward(course: DVec3, wanted: DVec3, most: f64) -> DVec3 {
    let angle = course.angle_between(wanted);
    if angle <= most {
        return wanted;
    }
    let axis = course.cross(wanted).try_normalize().unwrap_or(DVec3::Y);
    DQuat::from_axis_angle(axis, most) * course
}

/// The same course within the steepest one.
fn eased(course: DVec3) -> DVec3 {
    let flat = course.with_y(0.0).normalize_or(DVec3::NEG_Z);
    let climb = course.y.clamp(-1.0, 1.0).asin().clamp(-STEEPEST, STEEPEST);
    flat * climb.cos() + DVec3::Y * climb.sin()
}

/// Sideways acceleration of a torpedo in its sharpest turn.
pub(crate) fn agility(spec: &Torpedo, speed: f64) -> f64 {
    speed * speed / *spec.turning_radius
}

/// Moves a torpedo by one step.
pub(crate) fn run(unit: &mut Unit, spec: &Torpedo, terrain: &Terrain) {
    let (steering, nose) = (unit.steering(), unit.forward());
    let MotionState::Torpedo(state) = &mut unit.motion else { return };
    if !state.wet {
        let hangs = unit.is_under_parachute();
        unit.fall();
        unit.attitude = turned(unit.attitude, unit.velocity.try_normalize().unwrap_or(nose));
        if unit.position.y < 0.0 && terrain.ground(unit.position.x, unit.position.z) < 0.0 {
            // The parachute has taken its speed, so that it levels off below the surface before its engine drives it.
            if hangs {
                unit.velocity = eased(unit.velocity.normalize_or(nose)) * STILL;
                unit.attitude = turned(unit.attitude, unit.velocity.normalize());
            }
            if let MotionState::Torpedo(state) = &mut unit.motion {
                state.wet = true;
            }
        }
        return;
    }
    let speed = unit.velocity.length();
    let course = if speed > STILL { unit.velocity / speed } else { nose };
    let speed = speed + (*spec.speed - speed) * (STEP / GAIN);
    let most = speed / *spec.turning_radius * STEP;
    let turn = steering.map_or(DVec3::ZERO, |a| (a - course * a.dot(course)) * (STEP / speed.max(STILL)));
    let mut next = toward(course, eased((course + turn).normalize_or(course)), most);
    if unit.position.y > -HIGHEST && next.y > 0.0 {
        next = next.with_y(0.0).normalize_or(next);
    }
    unit.velocity = next * speed;
    unit.position += unit.velocity * STEP;
    unit.position.y = unit.position.y.min(-HIGHEST / 2.0);
    unit.attitude = turned(unit.attitude, next);
    state.way += speed * STEP;
}

impl Unit {
    /// State of a torpedo.
    pub fn torpedo(&self) -> Option<&TorpedoState> {
        if let MotionState::Torpedo(state) = &self.motion { Some(state) } else { None }
    }

    /// Way that is left to a torpedo.
    pub fn run_left(&self) -> Option<f64> {
        let Motion::Torpedo(spec) = &self.kind.def.motion else { return None };
        Some((*spec.run - self.torpedo()?.way).max(0.0))
    }

    /// Whether a torpedo has a wire that still holds.
    pub fn is_wired(&self) -> bool {
        self.alive() && self.torpedo().is_some() && self.wire().is_some()
    }

    /// Whether the sonar of a torpedo follows something by itself.
    pub fn is_homing(&self) -> bool {
        self.torpedo().is_some_and(|s| s.homing.is_some())
    }

    /// Wire that still holds, by its place among the components.
    fn wire(&self) -> Option<usize> {
        (0..self.equipment.len()).find(|i| matches!(self.kind.equipment[*i].spec, Component::Wire(_)) && self.equipment[*i].working)
    }
}

impl World {
    /// Whether the launchers of a unit for a kind of torpedo are made for something that it knows. What it has not recognized yet may be anything.
    fn is_run_at(&self, shooter: &Unit, torpedo: &Unit, target: ContactId) -> bool {
        let heard = || self.sounds(shooter.id).iter().find(|s| s.id == target)?.class;
        let class = self.contact(shooter, target).map(|c| c.class).or_else(heard);
        let made = |class: Class| shooter.kind.equipment.iter().any(|e| matches!(&e.spec, Component::Launcher(l) if l.unit == torpedo.kind.id && class.attacked(&l.against)));
        class.is_none_or(made)
    }

    /// Tells torpedoes over their wires where the target of the unit at the other end is, and breaks wires that are too long, or whose unit is gone or too fast. Without a chosen target that torpedoes are made for, the one of the release counts.
    pub(crate) fn guide_by_wire(&mut self) {
        let wired: Vec<(UnitId, usize)> = self.units.iter().filter(|u| u.is_wired()).filter_map(|u| Some((u.id, u.wire()?))).collect();
        for (id, component) in wired {
            let unit = self.get(id).unwrap();
            let Component::Wire(wire) = &unit.kind.equipment[component].spec else { continue };
            let shooter = unit.launch.and_then(|l| self.get(l.by)).filter(|s| s.alive());
            let Some(shooter) = shooter.filter(|s| s.velocity.length() <= *wire.breaks_above) else {
                self.cut(id, component);
                continue;
            };
            let paid = (unit.velocity.length() + shooter.velocity.length()) * TICK;
            let first = unit.launch.and_then(|l| l.target?.contact);
            let chosen = shooter.target.filter(|t| self.is_run_at(shooter, unit, *t));
            let told = chosen.or(first).and_then(|t| self.expected(shooter, t)).map(|e| (e.at, e.velocity));
            let length = *wire.length;
            let MotionState::Torpedo(state) = &mut self.get_mut(id).unwrap().motion else { continue };
            state.paid += paid;
            state.told = told.or(state.told.map(|(at, velocity)| (at + velocity * TICK, velocity)));
            if state.paid > length {
                self.cut(id, component);
            }
        }
    }

    fn cut(&mut self, id: UnitId, component: usize) {
        let unit = self.get_mut(id).unwrap();
        unit.equipment[component].working = false;
        if let MotionState::Torpedo(state) = &mut unit.motion {
            state.told = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_course_turns_by_the_shortest_way_and_no_farther_than_allowed() {
        let turned = toward(DVec3::NEG_Z, DVec3::X, 0.1);
        assert!((turned.angle_between(DVec3::NEG_Z) - 0.1).abs() < 1e-9 && turned.x > 0.0 && turned.y.abs() < 1e-12);
        assert_eq!(toward(DVec3::NEG_Z, DVec3::X, 2.0), DVec3::X);
        assert!((toward(DVec3::NEG_Z, DVec3::Z, 0.1).angle_between(DVec3::NEG_Z) - 0.1).abs() < 1e-9, "straight back as well");
    }

    #[test]
    fn a_course_never_becomes_steeper_than_a_torpedo_runs() {
        for y in [-1.0, -0.8, 0.0, 0.3, 1.0] {
            let course = eased(DVec3::new(0.0, y, -0.6).normalize());
            assert!((course.length() - 1.0).abs() < 1e-9 && course.y.asin().abs() <= STEEPEST + 1e-9, "{course}");
        }
    }
}
