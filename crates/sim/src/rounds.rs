//! Rounds of guns. Each one flies on its own, falls, slows down, and hits whatever lies in its way.

use crate::air::{self, GRAVITY};
use crate::damage::first;
use crate::event::{Event, Struck};
use crate::flight::STEP;
use crate::kind::{Hull, Kind};
use crate::picture::ContactId;
use crate::random::Random;
use crate::statics::Met;
use crate::unit::{EquipmentState, MotionState, Unit, UnitId};
use crate::world::{TICK, World};
use glam::DVec3;
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::Gun;
use kazakiri_terrain::Terrain;
use std::sync::Arc;

/// Way in every direction for each metre above the ground in which nothing rises up to a round.
const STEEP: f64 = 4.0;
/// Highest index of the strips into which the bodies near rounds are sorted.
const MOST_STRIPS: usize = 4096;
/// Change of height in metres for which the density of the air counts as the same.
const LAYER: f64 = 100.0;
/// Time in seconds in which the laying error of automatic fire finds another value, and in which most of it is corrected.
const WANDER: f64 = 0.5;
const CORRECTION: f64 = 1.0;
/// Share of the laying error that stays.
const UNCORRECTED: f64 = 0.25;
/// Longest time in seconds that a barrel needs to come back after a shot, and its share of the time between two shots.
const RETURN: [f64; 2] = [0.6, 0.8];
/// Time in seconds in which revolving barrels reach their speed, and in which they come to rest.
const SPIN_UP: f64 = 0.1;
const SPIN_DOWN: f64 = 0.7;

/// Round of a gun in flight.
#[derive(Clone)]
pub struct Round {
    pub by: UnitId,
    pub position: DVec3,
    pub velocity: DVec3,
    /// Time at which it left the barrel.
    pub born: f64,
    pub tracer: bool,
    /// Definition of the unit that fired it, and the component there.
    kind: Arc<Kind>,
    component: usize,
    /// Loss of speed per metre at the height for which it was calculated.
    slowing: f64,
    height: f64,
    /// Way that is left before the ground can be near.
    clear: f64,
}

impl Round {
    pub fn gun(&self) -> &Gun {
        gun(&self.kind, self.component).expect("only guns fire rounds")
    }
}

/// Fire of a gun, which lasts for one tick after every order.
#[derive(Clone, Debug, Default)]
pub(crate) struct Fire {
    /// Direction of the barrel at the last order, and its change per second.
    line: DVec3,
    swing: DVec3,
    ordered: f64,
    until: f64,
    /// Time of the next round.
    next: f64,
    /// Start of the burst.
    began: f64,
    /// Contact at which automatic fire goes, how long it has done so, and the angles by which it misses to the right and above.
    target: Option<ContactId>,
    practice: f64,
    miss: [f64; 2],
    /// Rounds per second for which the barrels revolve.
    revolving: f64,
}

impl Fire {
    /// Whether the fire reaches up to a time without a pause.
    pub fn goes_on(&self, now: f64) -> bool {
        self.until > now - TICK / 2.0
    }

    /// Takes the direction of the barrel, and how fast it turns if it has fired a tick ago.
    fn follow(&mut self, line: DVec3, now: f64) {
        self.swing = if self.goes_on(now) { (line - self.line) / (now - self.ordered).max(STEP) } else { DVec3::ZERO };
        (self.line, self.ordered) = (line, now);
    }

    /// Lets the laying error wander, and shrink with the time of the fire at the same target.
    fn correct(&mut self, target: ContactId, error: f64, random: &mut Random) {
        if self.target != Some(target) {
            (self.target, self.practice) = (Some(target), 0.0);
            self.miss = [(); 2].map(|_| error * random.normal());
            return;
        }
        self.practice += TICK;
        let left = error * (UNCORRECTED + (1.0 - UNCORRECTED) * (-self.practice / CORRECTION).exp());
        let keep = (-TICK / WANDER).exp();
        self.miss = self.miss.map(|m| m * keep + left * (1.0 - keep * keep).sqrt() * random.normal());
    }
}

fn gun(kind: &Kind, component: usize) -> Option<&Gun> {
    if let Component::Gun(g) = &kind.equipment[component].spec { Some(g) } else { None }
}

/// Shares of a way at which it enters and leaves a box, or `None` if it passes beside.
fn crosses(hull: &Hull, from: DVec3, way: DVec3) -> Option<[f64; 2]> {
    let (a, b) = ((hull.low - from) / way, (hull.high - from) / way);
    let (enters, leaves) = (a.min(b).max_element(), a.max(b).min_element());
    (enters <= leaves).then_some([enters, leaves])
}

/// Unit that rounds can hit, with what decides whether one is near.
struct Body<'a> {
    at: DVec3,
    /// Farthest that a round can be from the center at the beginning of a step and still meet the unit.
    reach: f64,
    unit: &'a Unit,
}

/// Bodies from the west to the east.
struct Bodies<'a> {
    row: Vec<Body<'a>>,
    widest: f64,
    /// Place of the first body, and for every strip from there on that is as wide as the largest reach, how many bodies lie west of it.
    west: f64,
    strips: Vec<usize>,
}

impl<'a> Bodies<'a> {
    /// Shells are too small to be hit, and wrecks stop nothing. A round goes at most a given way during the step.
    fn new(units: &'a [Unit], longest: f64) -> Bodies<'a> {
        let solid = |u: &&Unit| u.alive() && !matches!(u.motion, MotionState::Cloud) && !u.launch.is_some_and(|l| l.shell);
        let body = |u: &'a Unit| Body { at: u.position, reach: u.kind.hull.reach() + longest + u.velocity.length() * STEP, unit: u };
        let mut row: Vec<Body> = units.iter().filter(solid).map(body).collect();
        // Equal places leave the order of the ids.
        row.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
        let widest = row.iter().map(|b| b.reach).fold(1.0, f64::max);
        let west = row.first().map_or(0.0, |b| b.at.x);
        let mut strips = vec![];
        for (i, b) in row.iter().enumerate() {
            let strip = ((b.at.x - west) / widest) as usize;
            // The bodies of far places share the last strip.
            while strips.len() <= strip.min(MOST_STRIPS) {
                strips.push(i);
            }
        }
        Bodies { row, widest, west, strips }
    }

    /// Bodies that may be near a place, from the west on.
    fn near(&self, x: f64) -> impl Iterator<Item = &Body<'a>> {
        let strip = ((x - self.widest - self.west) / self.widest).max(0.0) as usize;
        let first = self.strips.get(strip).or(if strip > MOST_STRIPS { self.strips.last() } else { None }).copied().unwrap_or(self.row.len());
        self.row[first..].iter().take_while(move |b| b.at.x <= x + self.widest)
    }

    /// First unit that a round meets on its way between two shares of it, with the share, and place and way relative to the unit.
    fn meet(&self, round: &Round, from: DVec3, way: DVec3, [start, end]: [f64; 2]) -> Option<(f64, Hit)> {
        let mut best: Option<(f64, Hit)> = None;
        for b in self.near(from.x) {
            if (b.at - from).abs().max_element() > b.reach || b.unit.id == round.by {
                continue;
            }
            // The unit has moved already, so that its movement is taken from the way of the round.
            let (into, moved) = (b.unit.attitude.inverse(), b.unit.velocity * STEP);
            let (local, along) = (into * (from - b.at + moved), into * (way - moved));
            let Some([enters, leaves]) = crosses(&b.unit.kind.hull, local, along) else { continue };
            let share = enters.max(start);
            if share <= leaves.min(end) && best.as_ref().is_none_or(|(s, _)| share < *s) {
                best = Some((share, Hit { unit: b.unit.id, at: local + along * share, way: along }));
            }
        }
        best
    }
}

/// Where a round meets a unit, relative to it.
struct Hit {
    unit: UnitId,
    at: DVec3,
    way: DVec3,
}

/// How the flight of a round ends within a step.
struct Stop {
    round: usize,
    at: DVec3,
    what: Struck,
    hit: Option<Hit>,
}

impl Round {
    /// Moves by one step in the same way as shells.
    fn fly(&mut self) {
        if (self.position.y - self.height).abs() > LAYER {
            (self.slowing, self.height) = (slowing(self.gun(), self.position.y), self.position.y);
        }
        // Drag takes at most the whole speed within a step.
        self.velocity -= (self.velocity * (self.slowing * self.velocity.length()).min(1.0 / STEP) + DVec3::Y * GRAVITY) * STEP;
        self.position += self.velocity * STEP;
    }

    /// Share of the last way at which the round has met the surface, and whether that is water.
    fn lands(&mut self, terrain: &Terrain, from: DVec3, way: DVec3) -> Option<(f64, bool)> {
        self.clear -= way.length();
        let p = self.position;
        if p.y > 0.0 && (self.clear > 0.0 || p.y > terrain.ceiling(p.x, p.z)) {
            return None;
        }
        let ground = terrain.ground(p.x, p.z);
        let free = p.y - ground.max(0.0);
        if free > 0.0 {
            self.clear = free / STEEP;
            return None;
        }
        let share = first(1.0, |t| {
            let p = from + way * t;
            p.y <= 0.0 || p.y <= terrain.ground(p.x, p.z)
        });
        let p = from + way * share;
        Some((share, terrain.ground(p.x, p.z) < 0.0))
    }
}

/// Loss of speed of a round per metre at a height.
fn slowing(gun: &Gun, height: f64) -> f64 {
    0.5 * air::at(height).density * gun.drag
}

/// Moves the barrels of a gun or launcher by one step: back from their recoil, and around as long as the gun fires.
fn settle_barrels(state: &mut EquipmentState, spec: &Component, now: f64) {
    let interval = match spec {
        Component::Gun(g) => 1.0 / g.rate,
        Component::Launcher(l) => *l.interval,
        _ => return,
    };
    let time = RETURN[0].min(RETURN[1] * interval * state.recoil.len() as f64);
    state.recoil.iter_mut().for_each(|r| *r = (*r - STEP / time.max(STEP)).max(0.0));
    if let Component::Gun(g) = spec {
        let fires = now < state.fire.until && state.count > 0;
        let revolving = &mut state.fire.revolving;
        *revolving = if fires { (*revolving + g.rate * STEP / SPIN_UP).min(g.rate) } else { (*revolving - g.rate * STEP / SPIN_DOWN).max(0.0) };
        state.spin += *revolving * STEP;
    }
}

impl World {
    /// Lets a gun fire along its barrel until the next tick. Automatic fire goes at a contact, in bursts and with a laying error; that of a human does not.
    pub(crate) fn open_fire(&mut self, id: UnitId, component: usize, target: Option<ContactId>) {
        let now = self.time();
        let World { units, random, .. } = self;
        let i = units.binary_search_by_key(&id, |u| u.id).expect("the unit exists");
        let unit = &mut units[i];
        let line = unit.muzzle(component).1;
        let kind = unit.kind.clone();
        let Some(gun) = gun(&kind, component) else { return };
        let state = &mut unit.equipment[component];
        let fire = &mut state.fire;
        fire.follow(line, now);
        let begins = !fire.goes_on(now);
        // Releasing the trigger for a moment makes no gun faster.
        fire.next = fire.next.max(now);
        fire.until = now + TICK;
        let Some(target) = target else {
            (fire.target, fire.miss) = (None, [0.0; 2]);
            return;
        };
        fire.correct(target, *gun.error, random);
        if *gun.pause > 0.0 {
            if begins {
                fire.began = now;
            }
            let end = fire.began + *gun.burst;
            if fire.until > end - STEP / 2.0 {
                (fire.until, state.ready) = (end, end + *gun.pause);
            }
        }
    }

    /// Releases the rounds that leave the barrels during the coming step, and moves the barrels.
    pub(crate) fn fire_rounds(&mut self) {
        let now = self.time();
        let World { units, random, rounds, events, .. } = self;
        let has_barrels = |u: &&mut Unit| u.alive() && !u.launch.is_some_and(|l| l.shell) && u.equipment.iter().any(|e| !e.recoil.is_empty());
        for unit in units.iter_mut().filter(has_barrels) {
            let kind = unit.kind.clone();
            for (i, e) in kind.equipment.iter().enumerate() {
                settle_barrels(&mut unit.equipment[i], &e.spec, now);
                let Component::Gun(gun) = &e.spec else { continue };
                let state = &unit.equipment[i];
                if state.fire.until <= now || state.count == 0 || !state.active() {
                    continue;
                }
                let barrel = unit.muzzle(i).1;
                while unit.equipment[i].count > 0 && unit.equipment[i].fire.next < (now + STEP).min(unit.equipment[i].fire.until) {
                    let state = &unit.equipment[i];
                    let (fire, count) = (&state.fire, state.count);
                    let born = fire.next;
                    // A turret turns evenly between two ticks. A fixed gun follows the unit in every step.
                    let line = if e.turret.is_some() { (fire.line + fire.swing * (born - fire.ordered)).normalize() } else { barrel };
                    let right = line.any_orthonormal_vector();
                    let right = line.cross(DVec3::Y).try_normalize().unwrap_or(right);
                    let aside = fire.miss.map(|m| m + gun.spread * random.normal());
                    let direction = (line + right * aside[0] + right.cross(line) * aside[1]).normalize();
                    let mount = gun.rounds.saturating_sub(count) as usize % e.mounts.len();
                    let from = unit.place(unit.pose(i, mount).0);
                    let push = direction * *gun.speed;
                    let velocity = unit.velocity + push;
                    // At the beginning of the step the round lies behind the muzzle by the way that it does not go during the step.
                    let position = from - push * (born - now).max(0.0);
                    let tracer = gun.tracer > 0 && count.is_multiple_of(gun.tracer);
                    rounds.push(Round { by: unit.id, position, velocity, born, tracer, kind: kind.clone(), component: i, slowing: slowing(gun, from.y), height: from.y, clear: 0.0 });
                    events.push(Event::Fired { by: unit.id, component: i, from, direction });
                    let state = &mut unit.equipment[i];
                    state.recoil[mount] = 1.0;
                    state.count -= 1;
                    state.fire.next += 1.0 / gun.rate;
                }
            }
        }
    }

    /// Moves all rounds by one step and ends those that meet something.
    pub(crate) fn move_rounds(&mut self) {
        if self.rounds.is_empty() {
            return;
        }
        let now = self.time();
        let longest = self.rounds.iter().map(|r| r.velocity.length_squared()).fold(0.0, f64::max).sqrt() * STEP;
        let bodies = Bodies::new(&self.units, longest);
        let mut stops: Vec<Stop> = vec![];
        for (round, r) in self.rounds.iter_mut().enumerate() {
            let from = r.position;
            r.fly();
            let way = r.position - from;
            let landed = r.lands(&self.terrain, from, way);
            // A round that leaves its barrel during the step begins there.
            let (start, end) = (((r.born - now) / STEP).clamp(0.0, 1.0), landed.map_or(1.0, |(share, _)| share));
            let thing = self.statics.meet(from, way, [start, end]);
            if let Some((share, hit)) = bodies.meet(r, from, way, [start, thing.map_or(end, |m| m.share)]) {
                stops.push(Stop { round, at: from + way * share, what: Struck::Unit { unit: hit.unit, share: 0.0 }, hit: Some(hit) });
            } else if let Some(Met { thing, share }) = thing {
                stops.push(Stop { round, at: from + way * share, what: Struck::Thing { thing, share: 0.0 }, hit: None });
            } else if let Some((share, water)) = landed {
                stops.push(Stop { round, at: from + way * share, what: if water { Struck::Water } else { Struck::Land }, hit: None });
            } else if now + STEP - r.born >= *r.gun().lifetime {
                stops.push(Stop { round, at: r.position, what: Struck::Air, hit: None });
            }
        }
        for stop in &mut stops {
            let r = self.rounds[stop.round].clone();
            if let Some(hit) = &stop.hit {
                let share = self.pierce(hit.unit, r.gun(), hit.at, hit.way, r.by);
                stop.what = Struck::Unit { unit: hit.unit, share };
            }
            if let Struck::Thing { thing, share } = &mut stop.what {
                *share = self.statics.batter(*thing, r.gun().damage, r.gun().penetration);
            }
            self.events.push(Event::Struck { by: r.by, at: stop.at, velocity: r.velocity, caliber: *r.gun().caliber, color: r.gun().tracer_color, what: stop.what });
        }
        for stop in stops.iter().rev() {
            self.rounds.swap_remove(stop.round);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_cross_boxes_between_their_faces() {
        let hull = Hull { low: DVec3::new(-1.0, 0.0, -5.0), high: DVec3::new(1.0, 2.0, 5.0) };
        assert_eq!(crosses(&hull, DVec3::new(9.0, 1.0, 0.0), DVec3::X * -20.0), Some([0.4, 0.5]));
        assert_eq!(crosses(&hull, DVec3::new(9.0, 3.0, 0.0), DVec3::X * -20.0), None);
    }

    #[test]
    fn the_laying_error_shrinks_with_the_fire_and_begins_anew_at_another_target() {
        let mut random = Random::new(1);
        // Mean square of the error of many guns after some ticks of fire.
        let mut after = |ticks: usize, target: u32| {
            let all = (0..2000).map(|_| {
                let mut fire = Fire::default();
                (0..ticks).for_each(|_| fire.correct(ContactId(0), 1.0, &mut random));
                fire.correct(ContactId(target), 1.0, &mut random);
                fire.miss[0].powi(2)
            });
            (all.sum::<f64>() / 2000.0).sqrt()
        };
        let (start, later, other) = (after(0, 0), after(100, 0), after(100, 1));
        assert!((start - 1.0).abs() < 0.1 && (0.2..0.35).contains(&later) && (other - 1.0).abs() < 0.1, "{start:.2} {later:.2} {other:.2}");
    }
}
