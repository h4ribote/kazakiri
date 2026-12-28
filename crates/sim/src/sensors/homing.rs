//! What the sonar of a torpedo follows: the loudest source ahead, or the strongest echo while it pings.

use crate::logic::Signal;
use crate::picture::{Estimate, Measurement};
use crate::sound::{self, passage, strength};
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::component::Sonar;
use kazakiri_data::unit::{Class, Component};

/// How many times stronger another source must be before the sonar leaves the one that it follows.
const LOYALTY: f64 = 1.5;
/// Pings without an echo after which the sonar only listens for what it has followed.
const MISSED: f64 = 2.5;
/// Error of an echo in metres and as a share of the distance.
const ERROR: [f64; 2] = [2.0, 0.02];

/// Share of the loudest noise around a torpedo below which its sonar misses other sounds and echoes.
const DROWNED: f64 = 0.1;

/// Source that the sonar of a torpedo follows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Homing {
    unit: UnitId,
    /// Direction in which it was last heard, or its place from echoes.
    direction: DVec3,
    place: Option<Estimate>,
    /// Time of the last sound or echo.
    time: f64,
}

/// Echo of a ping that a torpedo has sent.
pub(super) struct Echo {
    pub unit: UnitId,
    pub class: Class,
    pub at: DVec3,
    pub velocity: DVec3,
    pub strength: f64,
}

impl Homing {
    /// Value for the logic: a place while echoes tell it, and else a direction.
    fn signal(&self, now: f64) -> Signal {
        match &self.place {
            Some(e) => Signal::Track { position: e.at(now), velocity: e.velocity },
            None => Signal::Bearing(self.direction),
        }
    }
}

/// The strongest of all sources, unless the one that was followed before is nearly as strong.
fn chosen<T>(all: Vec<T>, before: Option<UnitId>, unit: impl Fn(&T) -> UnitId, strength: impl Fn(&T) -> f64) -> Option<T> {
    let counted = |s: &T| strength(s) * if Some(unit(s)) == before { LOYALTY } else { 1.0 };
    all.into_iter().max_by(|a, b| counted(a).total_cmp(&counted(b)))
}

/// Whether the sonar of a torpedo looks for a class. Decoys sound like what it looks for.
pub(super) fn lures(sonar: &Sonar, class: Class) -> bool {
    class == Class::Decoy || sonar.seeks(class)
}

impl Unit {
    /// What the sonar of a torpedo gives to its logic.
    pub(super) fn homes(&self, now: f64) -> Signal {
        self.torpedo().and_then(|s| s.homing).map_or(Signal::Empty, |h| h.signal(now))
    }

    /// Whether the unit is a torpedo that runs in the water.
    pub(super) fn is_running(&self) -> bool {
        self.torpedo().is_some_and(|s| s.wet)
    }
}

impl World {
    /// Lets the sonar of a torpedo listen once.
    pub(super) fn home(&mut self, i: usize, component: usize, now: f64) {
        let kind = self.units[i].kind.clone();
        let Component::Sonar(sonar) = &kind.equipment[component].spec else { return };
        let me = &self.units[i];
        let Some(state) = me.torpedo() else { return };
        let before = state.homing.filter(|h| now - h.time <= MISSED * *sonar.interval);
        // While echoes come back they tell more than any sound.
        if before.is_some_and(|h| h.place.is_some()) {
            return;
        }
        let (id, from, reach) = (me.id, me.position, *sonar.range * me.hearing(sonar));
        let mut heard = vec![];
        for s in self.sources(me.side).into_iter().filter(|s| s.noise > 0.0 && lures(sonar, s.class)) {
            let line = s.at - from;
            if strength(s.noise, reach, line.length()) < 1.0 || !self.units[i].hears_toward(sonar, super::sonar::flat(line)) {
                continue;
            }
            let loud = strength(s.noise, reach * passage(&self.terrain, self.layer, from, s.at), line.length());
            if loud >= 1.0 && self.airwaves.is_open(&self.terrain, (id, from), (s.id, s.at), now) {
                heard.push((s, loud));
            }
        }
        let din = self.din(i, sonar);
        heard.retain(|(_, loud)| *loud >= din);
        let found = chosen(heard,before.map(|h| h.unit), |s| s.0.id, |s| s.1).map(|(s, loud)| {
            let error = sound::error(*sonar.error, loud);
            let line = (s.at - from).normalize_or(DVec3::NEG_Z);
            let aside = DVec3::new(self.random.normal(), self.random.normal(), self.random.normal()) * error;
            Homing { unit: s.id, direction: (line + aside).normalize_or(line), place: None, time: now }
        });
        if let MotionState::Torpedo(state) = &mut self.units[i].motion {
            state.homing = found;
        }
    }

    /// Least strength of a sound or an echo that a torpedo notices beside the noise around it, from whatever side that comes.
    fn din(&self, i: usize, sonar: &Sonar) -> f64 {
        let me = &self.units[i];
        let reach = *sonar.range * me.hearing(sonar);
        DROWNED * self.sources(me.side).iter().map(|s| strength(s.noise, reach, s.at.distance(me.position))).fold(0.0, f64::max)
    }

    /// Takes in the echoes of a ping of a torpedo.
    pub(super) fn follow_echo(&mut self, i: usize, sonar: &Sonar, mut echoes: Vec<Echo>, now: f64) {
        let din = self.din(i, sonar);
        echoes.retain(|e| e.strength >= din);
        let from = self.units[i].position;
        let Some(before) = self.units[i].torpedo().map(|s| s.homing) else { return };
        let Some(echo) = chosen(echoes, before.map(|h| h.unit), |e| e.unit, |e| e.strength) else { return };
        let line = echo.at - from;
        let sight = line.normalize_or(DVec3::NEG_Z);
        let error = ERROR[0] + ERROR[1] * line.length();
        let aside = DVec3::new(self.random.normal(), self.random.normal(), self.random.normal()) * error;
        let measured = Measurement { time: now, position: echo.at + aside, sight, receding: echo.velocity.dot(sight), error };
        let place = match before.filter(|h| h.unit == echo.unit).and_then(|h| h.place) {
            Some(mut e) => {
                e.measure(&measured);
                e
            }
            None => Estimate::new(&measured, echo.class),
        };
        if let MotionState::Torpedo(state) = &mut self.units[i].motion {
            state.homing = Some(Homing { unit: echo.unit, direction: sight, place: Some(place), time: now });
        }
    }
}
