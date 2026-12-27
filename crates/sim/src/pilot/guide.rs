//! Flight of an aircraft that a human guides from afar: the human gives a course, and the automatic pilot flies it.

use super::Leg;
use super::route::{circle, navigate};
use crate::flight::{Controls, Way};
use crate::ship::{along, heading};
use crate::unit::{MotionState, UnitId};
use crate::world::World;
use glam::DVec3;

/// Height above the ground at which the course begins to count after a takeoff.
const AWAY: f64 = 30.0;
/// Way up in metres that a human has to ask for on the ground before the takeoff begins.
const LIFTS: f64 = 5.0;
/// Distance to the ground that is kept, and steepest slope of a descent.
const CLEARANCE: f64 = 60.0;
const DESCENT: f64 = 0.12;
/// Largest angle between the present path and the direction given to the autopilot.
const TURN: f64 = 0.35;
/// Acceleration toward the middle in m/s2 that a circle may ask for.
const PULL: f64 = 4.0;

/// Radius that an aircraft can keep at a speed, for a wanted one.
pub fn orbit_radius(wanted: f64, speed: f64) -> f64 {
    wanted.max(speed * speed / PULL)
}

impl World {
    /// Flies the course of a human for one moment.
    pub(super) fn guide(&mut self, id: UnitId) {
        let Some(unit) = self.get(id) else { return };
        let (Some(course), MotionState::Aircraft(state), Some(craft)) = (unit.controls.course, &unit.motion, &unit.kind.aircraft) else { return };
        let mut controls = Controls { pitch: None, roll: None, yaw: 0.0, ..unit.controls.clone() };
        let position = state.position;
        let height = position.y - craft.spec.center.y - self.terrain.surface(position.x, position.z);
        let ahead = state.forward().with_y(0.0).normalize_or(DVec3::NEG_Z);
        if state.on_wheels && course.altitude < position.y + LIFTS {
            (controls.lever, controls.brake, controls.aim) = (0.0, true, None);
        } else if state.on_wheels || (controls.flaps && height < AWAY) {
            self.take_off(craft, state, self.runway_heading(position, ahead), height, &mut controls);
        } else {
            let direction = match course.way {
                Way::Heading(angle) => along(angle),
                Way::Around { center, radius } => circle(position, DVec3::new(center.x, 0.0, center.y), orbit_radius(radius, course.speed)),
            };
            let leg = Leg { direction, altitude: course.altitude, speed: course.speed, clearance: CLEARANCE.min(course.altitude), dive: DESCENT, turn: TURN };
            navigate(craft, state, &self.terrain, &self.statics, &leg, &mut controls);
        }
        self.get_mut(id).unwrap().controls = controls;
    }

    /// Direction in which an aircraft on the ground takes off: along the runway below it, or straight ahead anywhere else.
    pub(super) fn runway_heading(&self, position: DVec3, ahead: DVec3) -> f64 {
        let strip = self.terrain.strips.iter().find(|s| s.on_runway(position.x, position.z));
        strip.map(|s| s.attitude() * DVec3::NEG_Z).map_or(heading(ahead), |r| heading(if r.dot(ahead) < 0.0 { -r } else { r }))
    }
}
