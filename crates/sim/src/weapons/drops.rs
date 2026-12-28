//! Bombs and rockets that aircraft release without steering them: where they would strike, series while a human holds the trigger, and doors that open before.

use crate::ballistics::Shell;
use crate::event::{Event, Refusal};
use crate::flight::STEP;
use crate::gunnery::Mark;
use crate::setup::has_doors;
use crate::unit::{MotionState, Unit, UnitId};
use crate::vehicle::block::{Block, flat};
use crate::world::{TICK, World};
use glam::DVec3;
use kazakiri_data::unit::motion::Brake;
use kazakiri_data::unit::{Class, Component};

/// Time in seconds for which doors stay open after a release, or after somebody has wanted one.
const DOORS: f64 = 4.0;
/// Time in seconds for which a single release that a human has asked for waits for the doors.
const PATIENCE: f64 = 10.0;
/// Distance beside the track of the mark up to which a chosen target counts as ahead of it, in metres and as a share of the way to it.
const ASIDE: [f64; 2] = [150.0, 0.35];
/// Time in seconds over which the speed of the mark is measured, and the lowest one in metres per second at which it comes nearer to a target.
const LATER: f64 = 0.25;
const CREEPING: f64 = 1.0;
/// Distance from the expected impact within which buildings are looked at.
const NEAR: f64 = 300.0;

/// Fall of a bomb or flight of a rocket that would leave now.
#[derive(Clone, Copy, Debug)]
pub struct Drop {
    /// Where it would strike.
    pub at: DVec3,
    /// Time in seconds until then.
    pub time: f64,
    /// The warhead would not be armed yet.
    pub too_low: bool,
    /// Seconds until the mark of a bomb passes the chosen target, or `None` if none lies ahead of it. Without an end while the mark does not come nearer.
    pub wait: Option<f64>,
}

impl World {
    /// Flight of what a launcher drops without steering, if it is a bomb or a rocket of an aircraft.
    pub(crate) fn falling(&self, spec: &Component) -> Option<(Shell<'_>, Option<Brake>)> {
        let Component::Launcher(l) = spec else { return None };
        let m = l.drops(&self.kinds.get(&l.unit).ok()?.def)?;
        Some((Shell { speed: *l.speed, drag: m.drag, lifetime: *m.lifetime, stages: &m.stages }, m.brake))
    }

    /// Where a bomb or a rocket strikes that leaves a unit after it has flown on for a time, with the time of its flight.
    fn falls_to(&self, unit: &Unit, component: usize, later: f64) -> Option<(DVec3, f64)> {
        let (shell, brake) = self.falling(&unit.kind.equipment[component].spec)?;
        let (from, direction) = unit.muzzle(component);
        let (from, velocity) = (from + unit.velocity * later, unit.velocity + direction * shell.speed);
        let flight = shell.flight(from.y, 1.0).braked(brake);
        let strike = |walls: &[Block]| self.strike(from, velocity, (&flight, shell.lifetime), f64::INFINITY, walls);
        let open = strike(&[]);
        let near = |o: &&Unit| matches!(o.motion, MotionState::Fixed) && o.alive() && (o.side.is_none() || o.side != unit.side) && flat(o.position - open.at).length() < NEAR + o.kind.hull.reach();
        let walls: Vec<Block> = self.units.iter().filter(near).filter_map(Block::of).collect();
        let met = if walls.is_empty() { open } else { strike(&walls) };
        Some((met.at, met.time))
    }

    /// What a human has chosen on land or water for a bomb: a contact, or a spot of the map.
    pub(crate) fn goal_below(&self, unit: &Unit, component: usize) -> Option<Mark> {
        let now = self.time();
        let below = |class: Class| matches!(class, Class::Ship | Class::Submarine | Class::Vehicle | Class::Structure);
        let contact = unit.target.and_then(|t| self.contact(unit, t)).filter(|c| below(c.class) && !c.under);
        contact.map(|c| Mark { contact: Some(c.id), at: c.at(now), velocity: c.velocity_at(now) }).or_else(|| unit.spot_for(component).map(Mark::place))
    }

    /// Where the next bomb or rocket of a launcher would strike.
    pub fn drop(&self, unit: &Unit, component: usize) -> Option<Drop> {
        let Component::Launcher(l) = &unit.kind.equipment[component].spec else { return None };
        let (at, time) = self.falls_to(unit, component, 0.0)?;
        let released = self.kinds.get(&l.unit).ok()?;
        let arming = released.def.components.values().find_map(|c| if let Component::Warhead(w) = c { Some(*w.arming) } else { None });
        Some(Drop { at, time, too_low: arming.is_some_and(|a| time < a), wait: self.countdown(unit, component, (at, time)) })
    }

    /// Seconds until the mark of a bomb passes the chosen target. Rockets are aimed with the nose and never wait.
    fn countdown(&self, unit: &Unit, component: usize, (at, time): (DVec3, f64)) -> Option<f64> {
        let (shell, _) = self.falling(&unit.kind.equipment[component].spec)?;
        let goal = self.goal_below(unit, component).filter(|_| shell.stages.is_empty())?;
        let track = flat(unit.velocity).try_normalize()?;
        let line = |at: DVec3, time: f64| flat(goal.at + goal.velocity * time - at);
        let ahead = line(at, time).dot(track);
        if ahead <= 0.0 || line(at, time).perp_dot(track).abs() > ASIDE[0].max(ASIDE[1] * ahead) {
            return None;
        }
        let (at, time) = self.falls_to(unit, component, LATER)?;
        let speed = (ahead - line(at, time + LATER).dot(track)) / LATER;
        Some(if speed > CREEPING { ahead / speed } else { f64::INFINITY })
    }

    /// Keeps the doors before a launcher open for a while.
    pub(crate) fn open_doors(&mut self, id: UnitId, component: usize) {
        let now = self.time();
        let unit = self.get_mut(id).unwrap();
        if has_doors(&unit.kind.equipment[component].spec) {
            unit.equipment[component].opened = now + DOORS;
        }
    }

    /// Releases one unit from a launcher for a human. Behind closed doors the release waits until they are open.
    pub(crate) fn release_by_order(&mut self, id: UnitId, component: usize) -> Result<(), Refusal> {
        let result = self.launch(id, component).map(|_| ());
        let waits = result == Err(Refusal::Folded) && has_doors(&self.get(id).unwrap().kind.equipment[component].spec);
        self.get_mut(id).unwrap().equipment[component].pending = if waits { self.time() + PATIENCE } else { 0.0 };
        if waits { Ok(()) } else { result }
    }

    /// Goes on with releases that wait for doors, and finds the moment for the next bomb or rocket of every trigger that a human holds.
    pub(crate) fn prepare_drops(&mut self) {
        let now = self.time();
        for id in self.units.iter().filter(|u| u.alive() && u.manned).map(|u| u.id).collect::<Vec<_>>() {
            for i in 0..self.get(id).unwrap().equipment.len() {
                let unit = self.get(id).unwrap();
                let state = &unit.equipment[i];
                if now < state.pending {
                    match self.launch(id, i) {
                        Err(Refusal::Folded | Refusal::NotReady) => {}
                        result => {
                            let unit = self.get_mut(id).unwrap();
                            unit.equipment[i].pending = 0.0;
                            let component = unit.kind.equipment[i].name.clone();
                            self.events.extend(result.err().map(|reason| Event::Refused { unit: id, component, reason }));
                        }
                    }
                    continue;
                }
                let held = state.trigger && self.falling(&unit.kind.equipment[i].spec).is_some();
                let wait = if held { self.drop(unit, i).and_then(|d| d.wait).unwrap_or(0.0) } else { f64::INFINITY };
                if held {
                    self.open_doors(id, i);
                }
                self.get_mut(id).unwrap().equipment[i].due = (wait < TICK).then_some(now + wait);
            }
        }
    }

    /// Releases the bombs and rockets whose moment has come.
    pub(crate) fn release_drops(&mut self) {
        let now = self.time() + STEP / 2.0;
        let due = |u: &Unit| u.manned && u.equipment.iter().any(|e| e.due.is_some_and(|t| t <= now));
        for id in self.units.iter().filter(|u| u.alive() && due(u)).map(|u| u.id).collect::<Vec<_>>() {
            for i in 0..self.get(id).unwrap().equipment.len() {
                if self.get(id).unwrap().equipment[i].due.is_some_and(|t| t <= now) {
                    self.get_mut(id).unwrap().equipment[i].due = None;
                    // What is not ready yet gets another moment with the next look at the trigger.
                    _ = self.launch(id, i);
                }
            }
        }
    }
}
