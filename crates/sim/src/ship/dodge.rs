//! What automatic ships and submarines do when they hear a hostile torpedo near them: they run away from it, leave noisemakers behind and turn aside after each of them.

use super::{heading, wrap};
use crate::evasion::Answer;
use crate::pilot::launchers;
use crate::unit::{MotionState, Unit};
use crate::world::World;
use kazakiri_data::unit::motion::Ship;

/// Distance of a torpedo in metres from which noisemakers are released, and the time between two of them in seconds.
const CLOSE: f64 = 1500.0;
const PAUSE: f64 = 20.0;
/// Angle by which the ship turns aside after a noisemaker.
const ASIDE: f64 = 1.05;
/// Time in seconds after the last sound of a torpedo for which the ship keeps its course.
const CALM: f64 = 10.0;

/// Course of an attack by torpedoes from the point of view of a ship.
#[derive(Clone, Debug, Default)]
pub(crate) struct Dodge {
    /// Course on which the ship runs until a time.
    course: Option<f64>,
    until: f64,
    /// Side to which it has turned after the last noisemaker, and time from which the next one may follow.
    side: Option<f64>,
    next: f64,
}

impl World {
    /// Course, speed and noisemaker of a ship that a torpedo comes near, or `None` without one. A missile that arrives within seconds goes first.
    pub(crate) fn dodge(&self, unit: &Unit, spec: &Ship, dodge: &mut Dodge) -> Option<Answer> {
        let now = self.time();
        let MotionState::Ship(state) = &unit.motion else { return None };
        if !self.incoming(unit.id).is_empty() {
            return None;
        }
        let mut decoy = None;
        if let Some(line) = self.torpedoes_near(unit.id).first() {
            let away = heading(-*line);
            dodge.until = now + CALM;
            if line.length() < CLOSE && now >= dodge.next {
                decoy = self.noisemaker(unit);
                if decoy.is_some() {
                    // The first turn goes to the side to which the ship already points, and the next one back.
                    let side = dodge.side.map_or(if wrap(state.heading - away) < 0.0 { -1.0 } else { 1.0 }, |side| -side);
                    (dodge.side, dodge.next, dodge.course) = (Some(side), now + PAUSE, Some(away + side * ASIDE));
                }
            }
            if now >= dodge.next {
                dodge.course = Some(away);
            }
        } else if now >= dodge.until {
            *dodge = Dodge::default();
        }
        Some(Answer { course: Some((dodge.course?, state.fastest(spec))), decoy })
    }

    /// Loaded launcher that releases something that makes noise in the water and nothing else.
    fn noisemaker(&self, unit: &Unit) -> Option<usize> {
        launchers(unit).filter(|(_, l)| !l.needs_target && self.is_noisy(l)).map(|(i, _)| i).find(|i| self.can_release(unit, *i, None).is_ok())
    }
}
