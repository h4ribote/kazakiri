//! Parachutes of torpedoes and buoys that aircraft release.

use crate::air::GRAVITY;
use crate::flight::STEP;
use crate::unit::{MotionState, Unit};
use kazakiri_data::quantity::Speed;
use kazakiri_data::unit::{Class, Motion};

/// Way in metres below the aircraft after which the parachute opens.
const CLEAR: f64 = 4.0;

impl Unit {
    /// Speed to which an open parachute slows the unit, or `None` while it has none or has reached the water. Ships release without one.
    fn sinks_at(&self) -> Option<f64> {
        let (parachute, falls): (&Option<Speed>, bool) = match (&self.kind.def.motion, &self.motion) {
            (Motion::Torpedo(spec), MotionState::Torpedo(state)) => (&spec.parachute, !state.wet),
            (Motion::Buoy(spec), MotionState::Buoy) => (&spec.parachute, self.position.y > 0.0),
            _ => return None,
        };
        let released = self.launch.filter(|l| falls && l.carrier == Class::Aircraft)?;
        parachute.filter(|_| released.from.y - self.position.y > CLEAR).map(|s| *s)
    }

    /// Whether the unit hangs on its parachute.
    pub fn is_under_parachute(&self) -> bool {
        self.sinks_at().is_some()
    }

    /// Moves the unit through the air by one step.
    pub(crate) fn fall(&mut self) {
        let drag = self.sinks_at().map_or(0.0, |speed| GRAVITY * self.velocity.length() / (speed * speed));
        self.velocity -= self.velocity * (drag * STEP).min(1.0);
        self.velocity.y -= GRAVITY * STEP;
        self.position += self.velocity * STEP;
    }
}
