//! Distances from which a missile reaches a target, found by running its own motion ahead.

use crate::ballistics::burning;
use crate::missile::Course;
use crate::picture::Contact;
use crate::unit::UnitId;
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::component::{Component, Launcher};
use kazakiri_data::unit::{Motion, motion::Missile};

/// Step in seconds with which the flight is calculated.
const STRIDE: f64 = 0.1;
/// Turning rate of the missile in radians per second for every radian between its course and the expected place.
const TURN: f64 = 2.0;
/// Speed below which a missile no longer hits, as a multiple of the one at which its fins stop working.
const SLOWEST: f64 = 1.3;
/// Share of the calculated distances that is left when the missile has to correct its course on the way.
const CORRECTIONS: f64 = 0.94;

/// Distances in metres from the unit that launches to a target in the direction of a contact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Envelope {
    /// Below it the warhead is not armed in time.
    pub nearest: f64,
    /// Up to here the missile still arrives when the target turns away at the launch.
    pub sure: f64,
    /// Up to here it arrives when the target keeps its course.
    pub farthest: f64,
}

/// A missile that is about to leave its launcher.
struct Shot<'a> {
    spec: &'a Missile,
    from: DVec3,
    velocity: DVec3,
    /// Time after the launch at which the warhead is ready.
    armed: f64,
}

/// What a target does after the launch.
struct Prey {
    /// Direction toward it at the launch, and its distance.
    direction: DVec3,
    distance: f64,
    velocity: DVec3,
}

impl Prey {
    /// Farthest place along its direction from which it is reached at a time by a missile that is then at a distance from its start.
    fn reached(&self, time: f64, way: f64) -> Option<f64> {
        let along = self.direction.dot(self.velocity);
        let square = way * way - time * time * (self.velocity.length_squared() - along * along);
        (square >= 0.0).then(|| square.sqrt() - time * along)
    }
}

impl Shot<'_> {
    /// Runs a flight toward a direction, which levels off at the height of the target. The callback gets the time and the distance from the start for as long as the missile can hit.
    fn run(&self, toward: DVec3, level: f64, mut each: impl FnMut(f64, f64)) {
        let mut course = Course { position: self.from, velocity: self.velocity, nose: toward, lift: DVec3::ZERO, charge: None };
        let flat = toward.with_y(0.0).normalize_or(toward);
        let burnt = burning(&self.spec.stages);
        for i in 0..(*self.spec.lifetime / STRIDE) as usize {
            let there = (level - course.position.y) * (level - self.from.y) <= 0.0;
            let (aim, along) = (if there { flat } else { toward }, course.velocity.normalize_or(toward));
            let across = aim - along * aim.dot(along);
            let turn = across.normalize_or_zero() * along.angle_between(aim) * TURN * course.velocity.length();
            course.advance(self.spec, Some(turn), i as f64 * STRIDE, STRIDE);
            let time = (i + 1) as f64 * STRIDE;
            if time > burnt && course.velocity.length() < SLOWEST * *self.spec.stall_speed {
                return;
            }
            each(time, course.position.distance(self.from));
        }
    }

    /// Longest distance from which a target is reached, and the shortest one from which it is reached with a ready warhead.
    fn reach(&self, prey: &Prey) -> (f64, f64) {
        let level = self.from.y + prey.direction.y * prey.distance;
        let mut toward = prey.direction;
        let mut found = (0.0f64, f64::INFINITY);
        // The first flight tells where the target will be, and the second one leads there.
        for _ in 0..2 {
            let (mut met, mut last) = (None, 0.0);
            found = (0.0, f64::INFINITY);
            self.run(toward, level, |time, way| {
                last = time;
                let Some(distance) = prey.reached(time, way) else { return };
                if time >= self.armed {
                    found = (found.0.max(distance), found.1.min(distance));
                }
                if met.is_none() && distance >= prey.distance {
                    met = Some(time);
                }
            });
            toward = (prey.direction * prey.distance + prey.velocity * met.unwrap_or(last)).normalize_or(prey.direction);
        }
        (found.0, if found.1.is_finite() { found.1.max(0.0) } else { 0.0 })
    }
}

impl World {
    /// Distances from which a launcher of a unit reaches a contact, whose course is all that the unit knows of it. `None` for anything but missiles with an engine. The range of the launcher limits them.
    pub fn envelope(&self, unit: UnitId, component: usize, contact: &Contact) -> Option<Envelope> {
        let unit = self.get(unit)?;
        let Component::Launcher(launcher) = &unit.kind.equipment.get(component)?.spec else { return None };
        let released = &self.kinds.get(&launcher.unit).ok()?.def;
        let Motion::Missile(spec) = &released.motion else { return None };
        // Bombs and rockets have a mark instead.
        if spec.stages.is_empty() || launcher.drops(released).is_some() {
            return None;
        }
        let now = self.time();
        let line = contact.at(now) - unit.position;
        let (from, along) = unit.muzzle(component);
        let armed = released.components.values().find_map(|c| if let Component::Warhead(w) = c { Some(*w.arming) } else { None });
        let shot = Shot { spec, from, velocity: unit.velocity + along * *launcher.speed, armed: armed.unwrap_or(0.0) };
        let (direction, distance) = (line.normalize_or(unit.forward()), line.length());
        let keeps = Prey { direction, distance, velocity: contact.velocity_at(now) };
        let flees = Prey { direction, distance, velocity: direction.with_y(0.0).normalize_or(direction) * keeps.velocity.length() };
        Some(limited(launcher, shot.reach(&keeps), shot.reach(&flees).0))
    }
}

/// Envelope within the range of a launcher, from the longest and the shortest distance for a target that keeps its course, and the longest one for a target that turns away.
fn limited(launcher: &Launcher, (farthest, nearest): (f64, f64), sure: f64) -> Envelope {
    let [least, most] = launcher.range.map(|r| *r);
    let nearest = nearest.max(least).min(most);
    let within = |distance: f64| (distance * CORRECTIONS).min(most);
    let farthest = within(farthest);
    Envelope { nearest, sure: within(sure).min(farthest), farthest }
}
