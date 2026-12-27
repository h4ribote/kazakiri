//! Crew of a deck: it holds aircraft with wings, tows them between parking places and starts, and launches them at full power.

use super::{Deck, Lashing, footprint, lane};
use crate::STEP;
use crate::kind::Kind;
use crate::pilot::Field;
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::Component;

/// Speed in m/s with which aircraft are towed.
const TOWING: f64 = 3.0;
/// Time in seconds that the crew needs before it moves an aircraft, and before it launches one.
const READY: f64 = 4.0;
/// Position of the power lever from which a pilot wants to start, up to which one wants to be parked, and power of the engines at which an aircraft is let go.
const FULL: f64 = 0.99;
const IDLE: f64 = 0.1;
const POWER: f64 = 0.97;
/// Time in seconds after which a pilot with full power is told that others are in the way.
const PATIENCE: f64 = 4.0;
/// Distance in metres within which an aircraft counts as standing at a place.
const THERE: f64 = 0.5;
/// Places on the way of a tow that are held against other aircraft.
const LOOKS: usize = 12;
/// Times in seconds in which a shuttle comes back to its start, and in which a shield rises or falls.
const RETURNING: f64 = 10.0;
const RAISING: f64 = 3.0;
/// Distance in metres from a ship within which a hook may belong down.
const AROUND: f64 = 15_000.0;

/// Aircraft with wings that the crew of a deck holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tied {
    pub lash: Lashing,
    pub act: Act,
    /// Seconds since the act has begun.
    pub since: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Hold,
    Tow { to: Lashing },
    /// A catapult pulls it between two places of its center up to a speed relative to the ship.
    Launch { from: DVec3, to: DVec3, speed: f64 },
}

impl Tied {
    pub fn new(lash: Lashing) -> Tied {
        Tied { lash, act: Act::Hold, since: 0.0 }
    }

    /// Advances by `STEP`. Gives the velocity relative to the ship, in the coordinates of its model, with which a catapult lets go.
    pub(crate) fn step(&mut self) -> Option<DVec3> {
        self.since += STEP;
        match self.act {
            Act::Hold => None,
            Act::Tow { to } => {
                let (offset, way) = (to.at - self.lash.at, TOWING * STEP);
                let share = way / offset.length().max(way);
                self.lash.at += offset * share;
                self.lash.turn = self.lash.turn.slerp(to.turn, share).normalize();
                if share >= 1.0 {
                    *self = Tied::new(to);
                }
                None
            }
            Act::Launch { from, to, speed } => {
                let (line, length) = ((to - from).normalize(), to.distance(from));
                let way = speed * speed / (4.0 * length) * self.since * self.since;
                self.lash.at = from + line * way.min(length);
                (way >= length).then_some(line * speed)
            }
        }
    }

    /// Acceleration along the nose in m/s2.
    pub(crate) fn push(&self) -> f64 {
        if let Act::Launch { from, to, speed } = self.act { speed * speed / (2.0 * to.distance(from)) } else { 0.0 }
    }
}

/// Situation of an aircraft that the crew holds, for its pilot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// Full power asks for the way to a start.
    Parked,
    Towed,
    /// It stands at a start, and full power launches it, with reheat where it runs over the deck by itself.
    Ready { reheat: bool },
    /// It has full power, and others are in the way.
    Waits,
    Launched,
}

/// What the crew does next with an aircraft that it holds.
enum Next {
    Nothing,
    Act(Act),
    /// Lets it roll by itself.
    Free,
}

impl Deck<'_> {
    /// Way from a start to the end of a catapult, or to the bow for a free run, for the center of an aircraft.
    fn run(&self, kind: &Kind, name: &str) -> Option<[DVec3; 2]> {
        let start = self.berth(kind, name)?;
        let to = match &self.spec.starts.get(name)?.to {
            Some(end) => {
                let (at, _) = self.mount(end)?;
                let line = (at - self.mount(name)?.0).with_y(0.0);
                start.at + line.normalize() * line.length()
            }
            None => {
                let bow = self.spec.outline.iter().map(|c| c[1]).fold(f64::INFINITY, f64::min);
                let ahead = start.turn * DVec3::NEG_Z;
                start.at + ahead * ((start.at.z - bow) / -ahead.z).max(0.0)
            }
        };
        Some([start.at, to])
    }

    /// Start at which an aircraft stands.
    fn start_of(&self, kind: &Kind, l: &Lashing) -> Option<&str> {
        self.spec.starts.keys().find(|name| self.berth(kind, name).is_some_and(|s| s.at.distance(l.at) < THERE)).map(String::as_str)
    }
}

/// Moving parts at a start, from 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct StartState {
    /// Place of the shuttle along a catapult.
    pub shuttle: f64,
    /// The shield against the exhaust, which stands while engines run up.
    pub shield: f64,
}

impl World {
    /// Moves the shuttles and shields of all decks by one step.
    pub(crate) fn work_starts(&mut self) {
        let mut busy: Vec<(UnitId, String, f64)> = vec![];
        for unit in self.units.iter().filter(|u| u.alive()) {
            let Some(tied) = unit.flight().and_then(|s| s.tied) else { continue };
            let Some(deck) = self.get(tied.lash.ship).and_then(Deck::of) else { continue };
            let (from, way) = match tied.act {
                Act::Launch { from, to, .. } => (from, tied.lash.at.distance(from) / to.distance(from)),
                Act::Hold if unit.controls.lever >= FULL => (tied.lash.at, 0.0),
                _ => continue,
            };
            if let Some(name) = deck.start_of(&unit.kind, &Lashing { at: from, ..tied.lash }) {
                busy.push((deck.ship, name.into(), way));
            }
        }
        for ship in self.units.iter_mut().filter(|u| u.kind.def.deck().is_some()) {
            let kind = ship.kind.clone();
            for (e, state) in kind.equipment.iter().zip(&mut ship.equipment) {
                let Component::Deck(spec) = &e.spec else { continue };
                for (name, start) in spec.starts.keys().zip(&mut state.starts) {
                    let way = busy.iter().find(|(id, at, _)| *id == ship.id && at == name).map(|b| b.2);
                    start.shuttle = way.filter(|w| *w > 0.0).unwrap_or((start.shuttle - STEP / RETURNING).max(0.0));
                    start.shield = (start.shield + if way.is_some() { STEP } else { -STEP } / RAISING).clamp(0.0, 1.0);
                }
            }
        }
    }

    /// Lets the crews of all decks look after the aircraft that they hold, and the pilots around them lower their hooks.
    pub(crate) fn serve_decks(&mut self) {
        let hooks: Vec<(UnitId, bool)> = self.units.iter().filter(|u| u.alive() && u.kind.aircraft.as_ref().is_some_and(|a| a.spec.hook.is_some())).map(|u| (u.id, self.wants_hook(u))).collect();
        for (id, wants) in hooks {
            if let MotionState::Aircraft(state) = &mut self.get_mut(id).unwrap().motion {
                state.hooks = wants;
            }
        }
        let held: Vec<UnitId> = self.units.iter().filter(|u| u.alive() && u.flight().is_some_and(|s| s.tied.is_some_and(|t| t.act == Act::Hold && t.since > READY))).map(|u| u.id).collect();
        for id in held {
            let next = self.next_on_deck(self.get(id).unwrap());
            let MotionState::Aircraft(state) = &mut self.get_mut(id).unwrap().motion else { continue };
            match next {
                Next::Nothing => {}
                Next::Act(act) => state.tied = state.tied.map(|t| Tied { act, since: 0.0, ..t }),
                Next::Free => state.tied = None,
            }
        }
    }

    /// Whether an aircraft is about to land on wires: the automatic pilot goes there, or a deck of the own side is nearer than all runways.
    fn wants_hook(&self, unit: &Unit) -> bool {
        if let Some(approach) = unit.approach() {
            return matches!(approach.field(), Field::Ship(_));
        }
        let way = |p: DVec3| (p - unit.position).with_y(0.0).length();
        let deck = self.units.iter().filter(|u| u.side == unit.side && Deck::of(u).is_some_and(|d| d.landing().is_some())).map(|u| way(u.position)).fold(AROUND, f64::min);
        deck < AROUND && self.terrain.strips.iter().all(|s| way(s.center) > deck)
    }

    /// What the crew of a deck does with an aircraft that it holds.
    pub fn held_on_deck(&self, unit: &Unit) -> Option<Held> {
        let tied = unit.flight()?.tied?;
        let deck = Deck::of(self.get(tied.lash.ship)?)?;
        let runs_free = deck.start_of(&unit.kind, &tied.lash).map(|name| deck.spec.starts[name].speed.is_none());
        Some(match (tied.act, runs_free) {
            (Act::Tow { .. }, _) => Held::Towed,
            (Act::Launch { .. }, _) => Held::Launched,
            (Act::Hold, _) if unit.controls.lever >= FULL && tied.since > READY + PATIENCE => Held::Waits,
            (Act::Hold, Some(runs_free)) => Held::Ready { reheat: runs_free && unit.kind.aircraft.as_ref()?.reheats() },
            (Act::Hold, None) => Held::Parked,
        })
    }

    fn next_on_deck(&self, unit: &Unit) -> Next {
        let (Some(state), Some(tied)) = (unit.flight(), unit.flight().and_then(|s| s.tied)) else { return Next::Nothing };
        let Some(ship) = self.get(tied.lash.ship).filter(|s| self.deck_works(s)) else { return Next::Nothing };
        let Some(deck) = Deck::of(ship) else { return Next::Nothing };
        let mut taken = self.taken(&deck, unit.id);
        let lands = |u: &Unit| u.id != unit.id && u.alive() && u.approach().is_some_and(|a| a.uses(ship.id));
        taken.extend(self.units.iter().filter(|u| lands(u)).filter_map(|u| deck.landing_lane(u.kind.aircraft.as_ref()?)));
        let (half, reheats) = unit.kind.aircraft.as_ref().map_or((0.0, false), |a| (*a.spec.wing.span / 2.0, a.reheats()));
        let is_clear = |[from, to]: [DVec3; 2]| {
            let lane = lane(from, to, half);
            !taken.iter().any(|t| lane.touch(t).is_some())
        };
        let lever = unit.controls.lever;
        if let Some(name) = deck.start_of(&unit.kind, &tied.lash) {
            let Some(run) = deck.run(&unit.kind, name).filter(|run| is_clear(*run)) else { return Next::Nothing };
            return match deck.spec.starts.get(name).and_then(|s| s.speed) {
                _ if lever < FULL || state.power < POWER => Next::Nothing,
                Some(speed) => Next::Act(Act::Launch { from: run[0], to: run[1], speed: *speed }),
                None if reheats && state.reheat < POWER => Next::Nothing,
                None => Next::Free,
            };
        }
        let free = |l: &Lashing| !taken.iter().any(|t| footprint(&unit.kind, l).touch(t).is_some());
        let goals: Vec<Lashing> = if lever >= FULL {
            let clear = |name: &&String| deck.run(&unit.kind, name).is_some_and(is_clear);
            deck.spec.starts.keys().filter(clear).filter_map(|name| deck.berth(&unit.kind, name)).filter(free).collect()
        } else if lever <= IDLE {
            let all = || deck.spec.parking.iter().filter_map(|name| deck.berth(&unit.kind, name));
            if all().any(|l| l.at.distance(tied.lash.at) < THERE) { vec![] } else { all().filter(free).collect() }
        } else {
            vec![]
        };
        // A way past the others comes before the first place of the list.
        let passes = |l: &&Lashing| {
            (1..LOOKS).all(|i| {
                let share = i as f64 / LOOKS as f64;
                free(&Lashing { at: tied.lash.at.lerp(l.at, share), turn: tied.lash.turn.slerp(l.turn, share), ..**l })
            })
        };
        goals.iter().find(passes).or(goals.first()).map_or(Next::Nothing, |to| Next::Act(Act::Tow { to: *to }))
    }
}
