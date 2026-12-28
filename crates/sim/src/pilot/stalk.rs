//! Helicopters that fight from cover. The pilot flies low and out of sight to a place that the ground hides from the target, rises until a weapon reaches it, sinks again and changes the place. The fire control of the crew shoots by itself.

use super::hover::{CLOSE, Flight, ROOM, Trip, USUAL};
use super::sneak::{Sneak, sees};
use super::{Orders, Phase, STALE, launchers};
use crate::picture::{Contact, ContactId};
use crate::rotor::Wish;
use crate::ship::{along, heading};
use crate::unit::{Unit, UnitId};
use crate::weapons::{controls, suits};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::component::RadarRole;
use kazakiri_data::unit::{Class, Component};
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

/// Classes that a helicopter goes after. Aircraft are left to the fire control.
const SURFACE: [Class; 4] = [Class::Ship, Class::Submarine, Class::Vehicle, Class::Structure];
/// Longest time in seconds for which the movement of a target is thought ahead, and the time that a helicopter needs in its cover before it shoots.
const FORESIGHT: f64 = 90.0;
const SETUP: f64 = 20.0;
/// Distances from the target at which cover is looked for, as shares of the reach of the weapon, the angle between two directions, and how many of them lie on each side of the present one.
const SHARES: [f64; 7] = [0.50, 0.58, 0.66, 0.74, 0.82, 0.88, 0.94];
const APART: f64 = PI / 18.0;
const SIDE: usize = 8;
/// Share of the reach below which an enemy is too near to a place, and the way that is left when the pilot compares the distance between the place and the target again.
const TOO_NEAR: f64 = 0.35;
const CHECKED: f64 = 800.0;
/// Places that are looked at in one moment.
const AT_ONCE: usize = 3;
/// Height of the wheels in cover, longest way up from there, and steps in which it is looked for.
const COVER: f64 = 10.0;
const HIGHEST: f64 = 60.0;
const RUNG: f64 = 6.0;
/// Height by which the cover rises above the line of sight at least, and way up beyond the expected height, in case that the target is lower than expected.
const MARGIN: f64 = 4.0;
const SPARE: f64 = 25.0;
/// Distance between two places that are used one after the other, how many are remembered, and distance from the places of other helicopters.
const ELSEWHERE: f64 = 400.0;
const MEMORY: usize = 4;
const ALONE: f64 = 120.0;
/// Way in metres that a place may be farther for every metre less to rise, for every other enemy that sees it, for every one that sees it after the rise from a distance up to the last value, and for every metre by which the nearest enemy is nearer than that.
const RISES: f64 = 15.0;
const SEEN: f64 = 1500.0;
const WATCHED: f64 = 1000.0;
const CAREFUL: f64 = 2.0;
const THREATENING: f64 = 3500.0;
/// Enemies that count beside the target, and the distance from it, or from the helicopter on its way out, up to which they do.
const OTHERS: usize = 4;
const FAR: f64 = 8000.0;
/// Share of the range of its sensors up to which the crew is sure to find the target.
const SURE: f64 = 0.85;
/// Launches after which the place is changed, and longest time above the cover without a missile on its way.
const VOLLEY: u32 = 2;
const PATIENCE: f64 = 16.0;
/// Places from which a target is looked for that nobody knows any more.
const LOOKS: u32 = 3;
/// Shares of the health and the fuel below which the fight is over.
const WEARY: f64 = 0.55;
const THIRSTY: f64 = 0.2;
/// Errors of place, height and speed with which a helicopter counts as being in its cover.
const THERE: [f64; 3] = [6.0, 4.0, 2.0];
/// Time in seconds before a point of the way at which the turn to the next one begins.
const TURNING: f64 = 2.0;

/// Place in cover.
#[derive(Clone, Copy, Debug)]
struct Den {
    /// Center of the helicopter while it hides.
    place: DVec3,
    /// Altitude from which it should see the target.
    top: f64,
}

#[derive(Clone, Debug, Default)]
enum Step {
    #[default]
    Idle,
    /// Collects places with their costs, of which some have been tried already.
    Search { tried: usize, dens: Vec<(Den, f64)> },
    /// Compares the ways to them.
    Plan { dens: Vec<Den>, sneak: Box<Sneak> },
    /// Flies to a place along points, of which the last is the place.
    Go { den: Den, way: Vec<DVec3> },
    /// Rises above the cover and stays there while its missiles need it. It remembers the time at which it began or last had a missile on its way, the missiles left and the health at the beginning.
    Rise { den: Den, since: f64, loaded: u32, health: f64 },
    Duck(Den),
    /// Looks for a way out of the fight that enemies do not see, and flies along its points.
    Withdraw(Box<Sneak>),
    Leave(Vec<DVec3>),
}

impl Step {
    const SEARCH: Step = Step::Search { tried: 0, dens: vec![] };
}

/// Fight of a helicopter with the targets of its orders.
#[derive(Clone, Debug, Default)]
pub(crate) struct Stalk {
    prey: Option<(UnitId, Class)>,
    /// Place of the target as far as it is known.
    at: DVec3,
    /// Places from which it was looked for in vain, one after the other.
    looks: u32,
    step: Step,
    /// Places that have been used, the latest last.
    used: Vec<DVec3>,
    /// Hostile units on the surface with the places where the side has last known them. The pilot remembers them for longer than the picture does.
    dangers: BTreeMap<UnitId, DVec3>,
    /// A fight has begun and the way out of it has not.
    engaged: bool,
    /// Place at which the first target appeared, and to which a helicopter without a route returns.
    pub(super) home: Option<DVec3>,
}

impl Stalk {
    /// Place that it uses or flies to.
    fn den(&self) -> Option<&Den> {
        match &self.step {
            Step::Go { den, .. } | Step::Rise { den, .. } | Step::Duck(den) => Some(den),
            _ => None,
        }
    }

    /// Whether a helicopter at a place is at its cover, above it, or where it has just gone down.
    pub(super) fn is_covered(&self, at: DVec3) -> bool {
        let here = |place: DVec3| (place - at).with_y(0.0).length() < CLOSE;
        match &self.step {
            Step::Search { .. } | Step::Plan { .. } => self.used.last().is_some_and(|p| here(*p)),
            _ => self.den().is_some_and(|den| here(den.place)),
        }
    }

    /// Known enemies other than the target around a place, the nearest first.
    fn others(&self, around: DVec3, within: f64) -> Vec<DVec3> {
        let mut near: Vec<DVec3> = self.dangers.iter().filter(|(id, at)| self.prey.is_none_or(|p| p.0 != **id) && at.distance(around) < within).map(|(_, at)| *at).collect();
        near.sort_by(|a, b| a.distance(around).total_cmp(&b.distance(around)));
        near.truncate(OTHERS);
        near
    }

    /// Gives a target up. Who has risen goes down first.
    fn give_up(&mut self) {
        self.prey = None;
        self.step = match self.step {
            Step::Rise { den, .. } | Step::Duck(den) => Step::Duck(den),
            _ => Step::Idle,
        };
    }
}

/// What a pilot has to do with a launcher that no fire control handles: release it at a contact.
pub(super) type Shot = Option<(usize, ContactId)>;

impl World {
    /// Launchers against targets on the surface that the pilot keeps from the fire control during a fight. Their missiles need the target in view, which only the time above the cover offers.
    pub(super) fn missiles_kept(&self, unit: &Unit, orders: &Orders) -> Vec<usize> {
        if matches!(orders.stalk.step, Step::Idle | Step::Rise { .. }) {
            return vec![];
        }
        let steered = |i: usize| self.shell(&unit.kind.equipment[i].spec).is_none();
        launchers(unit).filter(|(i, l)| SURFACE.iter().any(|c| suits(l, *c)) && steered(*i)).map(|(i, _)| i).collect()
    }

    /// Flies a helicopter with orders to attack for one moment, or gives `None` while it has nothing to fight.
    pub(super) fn stalk(&self, unit: &Unit, flight: &Flight, orders: &mut Orders, shot: &mut Shot) -> Option<Wish> {
        if orders.given.attack.is_empty() {
            return None;
        }
        let now = self.time();
        let mut s = std::mem::take(&mut orders.stalk);
        let spent = unit.health < WEARY * unit.kind.def.health || flight.state.fuel < THIRSTY * *flight.craft.spec.mass.fuel;
        let unarmed = launchers(unit).all(|(_, l)| !l.needs_target) && guns(unit).next().is_none();
        if (spent || unarmed) && !orders.homeward {
            (orders.homeward, orders.waiting) = (true, None);
        }
        // A target that is gone is no reason to stay in view.
        if s.prey.is_some_and(|(prey, _)| orders.homeward || !self.assigned(unit).any(|id| id == prey)) {
            s.give_up();
        }
        s.dangers.extend(self.known(unit.id).iter().filter(|c| c.hostile && on_the_surface(c.class)).map(|c| (c.unit, c.at(now))));
        s.dangers.retain(|id, _| !unit.senses.lost.contains(id));
        if s.prey.is_none() && matches!(s.step, Step::Idle | Step::Withdraw(_) | Step::Leave(_)) && !orders.homeward {
            // Targets that others already take care of count as farther away.
            let far = |c: &Contact| c.at(now).distance(flight.state.position) * (1.0 + self.attackers(unit, c.id) as f64);
            let targets = self.attackable(unit).filter(|c| on_the_surface(c.class) && self.weapon_for(unit, c.class).is_some());
            if let Some(c) = targets.min_by(|a, b| far(a).total_cmp(&far(b))) {
                (s.prey, s.step, s.looks) = (Some((c.unit, c.class)), Step::SEARCH, 0);
                s.home.get_or_insert(flight.state.position);
                s.engaged = true;
                orders.waiting = None;
            }
        }
        if s.engaged && matches!(s.step, Step::Idle) {
            s.engaged = false;
            // Who still has a route goes on with it.
            let ends = if orders.homeward || orders.given.route.is_none() { self.refuge(orders, &s) } else { None };
            let enemies = s.others(flight.state.position, FAR);
            if let Some(end) = ends.filter(|_| !enemies.is_empty()) {
                s.step = Step::Withdraw(Box::new(Sneak::new(self, flight.state.position, vec![(end, 0.0)], &enemies)));
            }
        }
        let alarmed = matches!(orders.phase, Phase::Evade { .. });
        let wish = self.stalk_on(unit, flight, &mut s, shot, alarmed);
        orders.stalk = s;
        wish
    }

    /// Place to which a helicopter goes after a fight: that of the order to land, else the end of its route, else where it was before.
    fn refuge(&self, orders: &Orders, s: &Stalk) -> Option<DVec3> {
        let home = orders.given.land.as_ref().and_then(|name| self.terrain.strip(name).map(|r| r.center).or_else(|| self.home_ship(name).map(|ship| ship.position)));
        let route = || orders.given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r)).map(|r| r.points.last().unwrap().xz());
        home.or_else(|| route().map(|(x, z)| DVec3::new(x, 0.0, z))).or(s.home)
    }

    /// Goes on with the present step of a fight. While a missile is about, it stays behind the cover.
    fn stalk_on(&self, unit: &Unit, flight: &Flight, s: &mut Stalk, shot: &mut Shot, alarmed: bool) -> Option<Wish> {
        let (now, state) = (self.time(), flight.state);
        // In cover it stays as low as it is, but it does not run into a slope while it slows down.
        let climb = if state.velocity.with_y(0.0).length() > THERE[2] { flight.rise(state.velocity, None).0 } else { 0.0 };
        let waits = Some(Wish { gear: state.on_ground, climb, ..Wish::HOVER });
        let speed = USUAL * *flight.craft.spec.max_speed;
        match &mut s.step {
            Step::Duck(den) => {
                let den = *den;
                if state.position.y < den.place.y + THERE[1] || state.on_ground {
                    s.used.push(den.place);
                    s.used.drain(..s.used.len().saturating_sub(MEMORY));
                    s.step = if s.prey.is_some() { Step::SEARCH } else { Step::Idle };
                }
                return Some(hover_at(flight, den.place, den.place.y, flight.nose));
            }
            Step::Withdraw(sneak) => {
                if let Some((_, way)) = sneak.go_on(self, flight) {
                    s.step = Step::Leave(way);
                }
                return waits;
            }
            Step::Leave(way) => {
                pass(way, state.position, speed);
                if way.len() > 1 {
                    return Some(go(flight, way, speed));
                }
                // The rest leads to the landing.
                s.step = Step::Idle;
                return None;
            }
            _ => {}
        }
        let (prey, class) = s.prey?;
        let contact = self.attackable(unit).find(|c| c.unit == prey);
        if let Some(c) = contact {
            (s.at, s.looks) = (c.at(now), 0);
        }
        // What is left may suit another target.
        let Some((weapon, reach)) = self.weapon_for(unit, class) else {
            s.give_up();
            return waits;
        };
        let to_prey = (s.at - state.position).with_y(0.0);
        let (step, wish) = match std::mem::take(&mut s.step) {
            Step::Idle | Step::Duck(_) | Step::Withdraw(_) | Step::Leave(_) => return None,
            Step::Search { tried, mut dens } => {
                let count = SHARES.len() * (2 * SIDE + 1);
                let next = (tried + AT_ONCE).min(count);
                let others = s.others(s.at, FAR);
                // The place where the target will be when the helicopter is ready to shoot.
                let far = (to_prey.length() - SHARES[SHARES.len() / 2] * reach).max(0.0);
                let ahead = contact.map_or(DVec3::ZERO, |c| c.velocity_at(now).with_y(0.0)) * (far / speed + SETUP).min(FORESIGHT);
                let prey = s.at + ahead;
                dens.extend((tried..next).filter_map(|i| self.den(unit, flight, s, (prey, reach), i, &others)));
                let step = if next < count {
                    Step::Search { tried: next, dens }
                } else if dens.is_empty() && !s.used.is_empty() {
                    // Rather than from an open place it fights from one that it has used before.
                    s.used.clear();
                    Step::SEARCH
                } else {
                    if dens.is_empty() {
                        dens.push((open_den(flight, prey, reach), 0.0));
                    }
                    let enemies: Vec<DVec3> = others.into_iter().chain([s.at]).collect();
                    let sneak = Sneak::new(self, state.position, dens.iter().map(|(d, cost)| (d.place, *cost)).collect(), &enemies);
                    Step::Plan { dens: dens.into_iter().map(|d| d.0).collect(), sneak: Box::new(sneak) }
                };
                (step, waits)
            }
            Step::Plan { dens, mut sneak } => match sneak.go_on(self, flight).filter(|_| !alarmed) {
                Some((i, way)) => (Step::Go { den: dens[i], way }, waits),
                None => (Step::Plan { dens, sneak }, waits),
            },
            Step::Go { den, mut way } => {
                pass(&mut way, state.position, speed);
                let offset = (den.place - state.position).with_y(0.0);
                let distance = (den.place - s.at).with_y(0.0).length();
                let there = offset.length() < THERE[0] && (state.position.y - den.place.y).abs() < THERE[1] && state.velocity.length() < THERE[2];
                let wish = if offset.length() < CLOSE {
                    let altitude = if offset.length() < 10.0 { den.place.y } else { den.place.y.max(flight.floor(state.position)) };
                    hover_at(flight, den.place, altitude, to_prey)
                } else {
                    go(flight, &way, speed)
                };
                let step = if offset.length() < CHECKED && (distance > reach || distance < TOO_NEAR * reach) {
                    // The target has driven on.
                    Step::SEARCH
                } else if there {
                    Step::Rise { den, since: now, loaded: unit.equipment[weapon].count, health: unit.health }
                } else {
                    Step::Go { den, way }
                };
                (step, Some(wish))
            }
            Step::Rise { den, since, loaded, health } => {
                let missile = matches!(unit.kind.equipment[weapon].spec, Component::Launcher(_));
                let open = contact.filter(|c| self.open(unit, weapon, c.id));
                let busy = self.waits_for_missiles(unit);
                *shot = open.filter(|c| missile && !busy && !controls(unit, weapon) && c.is_fresh(now, STALE) && self.can_release(unit, weapon, Some(c.id)).is_ok()).map(|c| (weapon, c.id));
                let since = if busy { now } else { since };
                let launched = missile && loaded.saturating_sub(unit.equipment[weapon].count) >= VOLLEY;
                // A fire radar alone does not call it away from a missile that it guides.
                let warned = alarmed || !busy && self.threats(unit.id).iter().any(|t| t.role == RadarRole::Fire);
                let tired = !busy && (launched || now - since > PATIENCE);
                let step = if warned || tired || unit.health < health {
                    if contact.is_none() {
                        s.looks += 1;
                        // Another target whose place is known comes before one that has to be found again.
                        if s.looks >= LOOKS || self.attackable(unit).next().is_some() {
                            s.prey = None;
                        }
                    }
                    Step::Duck(den)
                } else {
                    Step::Rise { den, since, loaded, health }
                };
                (step, Some(hover_at(flight, den.place, if open.is_some() { state.position.y } else { den.top + SPARE }, to_prey)))
            }
        };
        s.step = step;
        wish
    }

    /// Weapon for a class with the distance from which it can be used, which its own sensors limit if they look for the class at all. A gun serves when no missile is left.
    fn weapon_for(&self, unit: &Unit, class: Class) -> Option<(usize, f64)> {
        let missiles = launchers(unit).filter(|(_, l)| suits(l, class)).map(|(i, l)| (i, *l.range[1]));
        let (weapon, range) = missiles.max_by(|a, b| a.1.total_cmp(&b.1)).or_else(|| guns(unit).max_by(|a, b| a.1.total_cmp(&b.1)))?;
        let sensors = unit.kind.equipment.iter().zip(&unit.equipment).filter(|(_, state)| state.active()).filter_map(|(e, _)| match &e.spec {
            Component::Optic(o) if class.sought(&o.detects) => Some(o.range.min(self.visibility)),
            Component::Radar(r) if class.sought(&r.detects) => Some(*r.range),
            _ => None,
        });
        Some((weapon, range.min(sensors.max_by(f64::total_cmp).map_or(f64::INFINITY, |r| SURE * r))))
    }

    /// The place with a number among those that are compared, with its cost apart from the way, if it hides the helicopter from a target and lets it see that after a rise.
    fn den(&self, unit: &Unit, flight: &Flight, s: &Stalk, (at, reach): (DVec3, f64), number: usize, others: &[DVec3]) -> Option<(Den, f64)> {
        let craft = flight.craft;
        let (share, turn) = (SHARES[number % SHARES.len()], number / SHARES.len());
        // Directions alternate between both sides of the present one.
        let turn = turn.div_ceil(2) as f64 * if turn.is_multiple_of(2) { APART } else { -APART };
        let p = at.with_y(0.0) + along(heading((flight.state.position - at).with_y(0.0)) + turn) * share * reach;
        let level = |o: DVec3| (o - p).with_y(0.0).length();
        let room = *craft.spec.rotor.radius + ROOM;
        if s.used.iter().any(|u| level(*u) < ELSEWHERE) || others.iter().any(|o| level(*o) < TOO_NEAR * reach) || !self.is_open_ground(p, room) {
            return None;
        }
        // Others of the own side may stand there or fight from there.
        let mut friends = self.units.iter().filter(|u| u.id != unit.id && u.alive() && (u.side == unit.side || u.side.is_none()));
        if friends.any(|u| u.orders.stalk.den().map_or(level(u.position) < u.kind.hull.reach() + room, |d| level(d.place) < ALONE)) {
            return None;
        }
        let rim = (0..8).map(|i| p + along(i as f64 / 8.0 * TAU) * room);
        let ground = rim.map(|r| self.terrain.surface(r.x, r.z)).fold(self.terrain.surface(p.x, p.z), f64::max);
        let place = p.with_y(ground + COVER + craft.stature(0.0));
        let mast = place + DVec3::Y * (craft.spec.rotor.at.y - craft.spec.center.y + MARGIN);
        if sees(self, at, mast) {
            return None;
        }
        let rise = (1..=(HIGHEST / RUNG) as usize).map(|i| i as f64 * RUNG).find(|h| sees(self, at, place + DVec3::Y * *h))?;
        // Those who see it only after the rise matter while they are near.
        let risk = |o: &DVec3| if sees(self, *o, mast) { SEEN } else if level(*o) < THREATENING && sees(self, *o, place + DVec3::Y * rise) { WATCHED } else { 0.0 };
        let nearest = others.iter().chain([&at]).map(|o| level(*o)).fold(f64::INFINITY, f64::min);
        let cost = RISES * rise + others.iter().map(risk).sum::<f64>() + CAREFUL * (THREATENING - nearest).max(0.0);
        Some((Den { place, top: place.y + rise }, cost))
    }
}

/// Place without cover at a long distance from the target, for land that hides nothing.
fn open_den(flight: &Flight, at: DVec3, reach: f64) -> Den {
    let from = flight.state.position;
    let p = at.with_y(0.0) + (from - at).with_y(0.0).normalize_or(DVec3::Z) * reach * SHARES[SHARES.len() - 1];
    let place = p.with_y(flight.floor(p));
    Den { place, top: place.y + HIGHEST }
}

/// Takes the points out of a way that a helicopter has reached, apart from the last one.
fn pass(way: &mut Vec<DVec3>, at: DVec3, speed: f64) {
    let reached = way.iter().take(way.len() - 1).take_while(|p| (**p - at).with_y(0.0).length() < (speed * TURNING).max(CLOSE)).count();
    way.drain(..reached);
}

/// Flies to the next point of a way, and comes to a stop at the last one.
fn go(flight: &Flight, way: &[DVec3], speed: f64) -> Wish {
    let offset = (way[0] - flight.state.position).with_y(0.0);
    flight.travel(&Trip { offset, velocity: DVec3::ZERO, direction: offset.normalize_or(DVec3::NEG_Z), speed, stops: way.len() == 1, altitude: None })
}

/// Moves slowly to a place and an altitude with the nose along a direction.
fn hover_at(flight: &Flight, place: DVec3, altitude: f64, nose: DVec3) -> Wish {
    let climb = ((altitude - flight.state.position.y) / *flight.craft.spec.climb_rate).clamp(-1.0, 1.0);
    Wish { steer: flight.creep(place - flight.state.position, DVec3::ZERO), climb, turn: flight.turn(nose), gear: false, engines: true }
}

fn on_the_surface(class: Class) -> bool {
    SURFACE.contains(&class)
}

/// Guns that still shoot, with their range.
fn guns(unit: &Unit) -> impl Iterator<Item = (usize, f64)> {
    let ready = |i: usize| unit.equipment[i].active() && unit.equipment[i].count > 0;
    unit.kind.equipment.iter().enumerate().filter(move |(i, _)| ready(*i)).filter_map(|(i, e)| if let Component::Gun(g) = &e.spec { Some((i, *g.range)) } else { None })
}
