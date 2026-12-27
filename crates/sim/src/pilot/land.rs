//! Automatic landings on runways: the way to the approach, the descent to the runway, the roll and the way off it. Automatic pilots land by their orders, and humans hand their aircraft over for it.

use super::ground::{CORNER, Line, taxi};
use super::route::{circle, lever, navigate, slope_over, usual_speed};
use super::{DIVE, Leg, Orders, launchers};
use crate::aircraft::Aircraft;
use crate::event::Refusal;
use crate::flight::{Controls, State};
use crate::ship::{along, heading, wrap};
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::World;
use glam::DVec3;

/// Slope of the approach, and time in seconds that it takes.
const SLOPE: f64 = 0.052;
const APPROACH: f64 = 70.0;
/// Speeds before and during the approach, relative to the lowest one with flaps.
const JOINING: f64 = 1.6;
const FINAL: f64 = 1.1;
/// Largest angle between the present path and the direction given to the autopilot, and time in seconds in which it flies the radius of the turn that follows.
const TURN: f64 = 0.12;
const TURNING: f64 = 8.0;
/// Height above the runway at which the nose begins to rise, as seconds of flight, and slope at which the wheels touch.
const FLARE: f64 = 0.12;
const TOUCH: f64 = 0.018;
/// Seconds of flight between the end of the slope and the touch, and deceleration in m/s2 of the roll, with something to spare.
const FLOAT: f64 = 5.0;
const BRAKING: f64 = 3.0;
/// Shortest way from the beginning of the runway to the end of the slope, and height at which an approach passes over what stands on it.
const MARGIN: f64 = 100.0;
const OVER: f64 = 20.0;
/// Height at which an approach has to be in order, as seconds of flight, and largest error of the height there.
const DECISION: f64 = 0.6;
const OFF: f64 = 25.0;
/// Seconds of flight within which an aircraft comes back to the center line.
const BACK: f64 = 5.0;
/// Height at which an aircraft turns away after an approach that has failed.
const AWAY: f64 = 120.0;
/// Height between two aircraft that wait for a runway, and distance from it within which they count.
const LAYER: f64 = 300.0;
const AROUND: f64 = 12_000.0;
/// Height that is kept above land and things under the approach.
const CLEAR: f64 = 25.0;
/// Time in seconds that an aircraft stands on the runway before it leaves it.
const PAUSE: f64 = 3.0;
/// Way in metres that an approach may be longer if the land before the other end is in the way.
const DETOUR: f64 = 60_000.0;
/// Distance within which a human who asks for a landing gets a deck instead of the ground below.
const SHIPS: f64 = 3000.0;
/// Time in seconds for which fuel is left at the landing, detours on the way home as a share of it, and flow of the fuel on the way relative to that at full dry power.
const RESERVE: f64 = 300.0;
const DETOURS: f64 = 1.3;
const THRIFT: f64 = 0.6;

/// Landing that the automatic pilot carries out.
#[derive(Clone, Debug, PartialEq)]
pub enum Landing {
    Runway(Box<Approach>),
    /// Place at which a helicopter goes down.
    Place(DVec3),
    /// The same on the deck of a ship, by the name of its mount.
    Deck(UnitId, String),
}

/// Landing of an aircraft on a runway.
#[derive(Clone, Debug, PartialEq)]
pub struct Approach {
    /// Index among the runways of the map.
    strip: usize,
    /// It leads against the direction of takeoff.
    reversed: bool,
    /// Way from the beginning of the runway to the end of the slope.
    aim: f64,
    stage: Stage,
}

#[derive(Clone, Debug, PartialEq)]
enum Stage {
    /// Flies to a place before the approach and waits there until the runway is free.
    Join,
    Descend,
    /// Climbs straight ahead after an approach that has failed.
    Abandon,
    Roll,
    /// Stands on the runway since a time.
    Stand(f64),
    /// Rolls to a place beside the runway.
    Leave(DVec3),
    Rest,
}

/// Speed in the air at which an aircraft approaches a runway.
fn approach_speed(craft: &Aircraft, state: &State) -> f64 {
    let thin = state.velocity.length() / state.indicated_speed().max(1.0);
    craft.approach_speed(state.mass(craft)) * if thin.is_finite() && state.velocity.length() > 20.0 { thin } else { 1.0 }
}

/// Runway behind the end of the slope that an aircraft needs at a mass.
fn stopping(craft: &Aircraft, mass: f64) -> f64 {
    let v = FINAL * craft.approach_speed(mass);
    FLOAT * v + v * v / (2.0 * BRAKING)
}

/// Shortest runway on which an aircraft lands at a mass.
pub(crate) fn runway_needed(craft: &Aircraft, mass: f64) -> f64 {
    MARGIN + stopping(craft, mass)
}

impl Approach {
    /// Runway of the landing, as an index among those of the map.
    pub fn strip(&self) -> usize {
        self.strip
    }

    /// Whether the aircraft stands on the runway or beside it.
    pub fn is_over(&self) -> bool {
        matches!(self.stage, Stage::Stand(_) | Stage::Leave(_) | Stage::Rest)
    }

    /// Whether nothing but the landing counts any more.
    pub(super) fn is_committed(&self) -> bool {
        !matches!(self.stage, Stage::Join)
    }

    /// Whether the runway belongs to this landing.
    fn occupies(&self) -> bool {
        !matches!(self.stage, Stage::Join | Stage::Rest)
    }
}

impl Unit {
    /// Landing on a runway that the automatic pilot carries out.
    pub fn approach(&self) -> Option<&Approach> {
        if let Some(Landing::Runway(a)) = &self.controls.landing { Some(a) } else { None }
    }

    /// Ship and place on its deck to which a helicopter is on its way or on which it has landed.
    pub(crate) fn heads_for(&self) -> Option<(UnitId, &str)> {
        match &self.controls.landing {
            Some(Landing::Deck(ship, place)) => Some((*ship, place)),
            _ => self.orders.berth.as_ref().filter(|_| !self.manned).map(|(ship, place)| (*ship, place.as_str())),
        }
    }
}

impl World {
    /// Hands the aircraft of a human to the automatic pilot for a landing, on an airfield if one is named.
    pub(crate) fn begin_landing(&mut self, id: UnitId, airfield: Option<&str>) -> Result<(), Refusal> {
        let unit = self.get(id).ok_or(Refusal::Unknown)?;
        let landing = match &unit.motion {
            MotionState::Aircraft(state) => self.approach_to(unit.kind.aircraft.as_ref().unwrap(), state, airfield).ok_or(Refusal::NoRunway)?,
            MotionState::Helicopter(state) => {
                let craft = unit.kind.helicopter.as_ref().unwrap();
                let rotor = *craft.spec.rotor.radius;
                let deck = match airfield {
                    Some(name) => self.home_ship(name).and_then(|ship| Some((ship.id, self.free_berth(ship, id, rotor)?))),
                    None => self.deck_near(unit.side, id, state.position, rotor, SHIPS),
                };
                let ground = || airfield.map_or_else(|| self.landing_place(craft, state.position), |name| self.helipad(craft, id, name));
                deck.map(|(ship, place)| Landing::Deck(ship, place)).or_else(|| ground().map(Landing::Place)).ok_or(Refusal::NoGround)?
            }
            _ => return Err(Refusal::Unknown),
        };
        let unit = self.get_mut(id).unwrap();
        (unit.manned, unit.controls.course, unit.controls.landing) = (true, None, Some(landing));
        Ok(())
    }

    /// Landing on the nearest runway that is long enough, or on that of an airfield, from the end that is easier to reach.
    pub(super) fn approach_to(&self, craft: &Aircraft, state: &State, airfield: Option<&str>) -> Option<Landing> {
        let needed = runway_needed(craft, state.mass(craft));
        let v = approach_speed(craft, state);
        let strips = self.terrain.strips.iter().enumerate().filter(|(_, s)| craft.has_gear() && airfield.is_none_or(|a| a == s.name) && 2.0 * s.half_length >= needed);
        let ways = strips.flat_map(|(i, s)| [false, true].map(|reversed| (i, reversed, Line::of(s, reversed))));
        let cost = |line: &Line| {
            let start = line.place(MARGIN - v * APPROACH, 0.0);
            (start - state.position).with_y(0.0).length() + if self.is_clear(line, v * APPROACH) { 0.0 } else { DETOUR }
        };
        let (_, strip, reversed) = ways.map(|(i, reversed, line)| (cost(&line), i, reversed)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(Landing::Runway(Box::new(Approach { strip, reversed, aim: MARGIN, stage: Stage::Join })))
    }

    /// Ship that floats, by the name that an order to land gives. An airfield with the same name comes first.
    pub(super) fn home_ship(&self, name: &str) -> Option<&Unit> {
        self.find(name).filter(|u| u.alive() && self.terrain.strip(name).is_none())
    }

    /// Whether the orders send an aircraft to its airfield or its ship: the fuel only lasts for the way, no weapon for the targets is left, or nothing else is to do.
    pub(super) fn turns_home(&self, unit: &Unit, orders: &mut Orders) -> bool {
        let given = &orders.given;
        let place = |name: &String| self.terrain.strip(name).map(|s| s.center).or_else(|| self.home_ship(name).map(|s| s.position));
        let Some(home) = given.land.as_ref().and_then(place) else { return false };
        let (fuel, flow, speed) = match (&unit.motion, &unit.kind.aircraft, &unit.kind.helicopter) {
            (MotionState::Aircraft(s), Some(a), _) => (s.fuel, THRIFT * *a.spec.engine.dry_flow, usual_speed(a)),
            (MotionState::Helicopter(s), _, Some(h)) => (s.fuel, *h.spec.fuel_flow, super::hover::USUAL * *h.spec.max_speed),
            _ => return false,
        };
        let way = (home - unit.position).with_y(0.0).length();
        let armed = given.attack.is_empty() || launchers(unit).any(|(_, l)| l.needs_target);
        orders.homeward |= !armed || fuel < flow * (DETOURS * way / speed + RESERVE);
        let gone = |name: &String| self.progress.appeared.get(name).is_some_and(|id| unit.senses.lost.contains(id));
        let ended = match given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r)) {
            Some(route) => !route.repeat && orders.next >= route.points.len(),
            None => given.attack.iter().all(gone),
        };
        orders.homeward || (ended && given.orbit.is_none())
    }

    /// Goes on with the landing that the controls of an aircraft carry.
    pub(super) fn go_down(&self, unit: &Unit, craft: &Aircraft, state: &State, c: &mut Controls) {
        if let Some(Landing::Runway(mut approach)) = c.landing.take() {
            self.land(unit, craft, state, &mut approach, c);
            c.landing = Some(Landing::Runway(approach));
        }
    }

    /// Lands the aircraft of a human for one moment.
    pub(super) fn land_for_human(&mut self, id: UnitId) {
        let Some(unit) = self.get(id) else { return };
        let (MotionState::Aircraft(state), Some(craft)) = (&unit.motion, &unit.kind.aircraft) else { return };
        let mut controls = Controls { pitch: None, roll: None, yaw: 0.0, ..unit.controls.clone() };
        self.go_down(unit, craft, state, &mut controls);
        self.get_mut(id).unwrap().controls = controls;
    }

    /// Whether another aircraft comes down to the runway at a place, or has just landed on it.
    pub(super) fn runway_is_taken(&self, unit: &Unit) -> bool {
        let here = self.terrain.strips.iter().position(|s| s.outside(unit.position.x, unit.position.z) == 0.0);
        here.is_some_and(|strip| self.units.iter().filter(|u| u.alive() && u.id != unit.id).filter_map(Unit::approach).any(|a| a.strip == strip && a.occupies()))
    }

    /// Whether the slope leads over the land and the things before a runway.
    fn is_clear(&self, line: &Line, length: f64) -> bool {
        const STRIDE: f64 = 50.0;
        (8..(length / STRIDE) as usize).all(|i| {
            let way = i as f64 * STRIDE;
            let p = line.place(MARGIN - way, 0.0);
            line.begin.y + SLOPE * way > self.terrain.surface(p.x, p.z).max(self.statics.roof(p.x, p.z)) + CLEAR
        })
    }

    /// Way from the beginning of a runway to the end of the slope that leaves enough free runway behind it, or `None` while others use it or stand in the way.
    fn free_run(&self, id: UnitId, approach: &Approach, reversed: bool, needed: f64) -> Option<f64> {
        let strip = &self.terrain.strips[approach.strip];
        let line = Line::of(strip, reversed);
        let mut standing = vec![];
        for u in self.units.iter().filter(|u| u.alive() && u.id != id) {
            if u.approach().is_some_and(|a| a.strip == approach.strip && a.occupies()) {
                return None;
            }
            let (way, right) = line.local(u.position);
            if u.position.y < line.begin.y + 15.0 && right.abs() < strip.half_width + 10.0 && (0.0..line.length).contains(&way) {
                if u.velocity.length() > CORNER {
                    return None;
                }
                standing.push(way);
            }
        }
        let blocks = |aim: f64| standing.iter().any(|way| (aim - OVER / SLOPE..aim + needed + 50.0).contains(way));
        let behind = standing.iter().map(|way| way + OVER / SLOPE + 1.0);
        behind.chain([MARGIN]).filter(|aim| *aim + needed <= line.length && !blocks(*aim)).min_by(f64::total_cmp)
    }

    /// Flies an aircraft on its way down for one moment. Under a human it stays where it has come to rest.
    pub(super) fn land(&self, unit: &Unit, craft: &Aircraft, state: &State, a: &mut Approach, c: &mut Controls) {
        let strip = &self.terrain.strips[a.strip];
        let line = Line::of(strip, a.reversed);
        let v = state.velocity.length();
        let slowest = approach_speed(craft, state);
        let height = state.position.y - craft.spec.center.y - line.begin.y;
        let (way, right) = line.local(state.position);
        let length = slowest * APPROACH;
        match a.stage {
            Stage::Join => {
                let joining = JOINING * slowest;
                let radius = joining * TURNING;
                let entry = line.place(a.aim - length - 2.0 * radius, 0.0);
                let distance = (entry - state.position).with_y(0.0).length();
                let near = distance < 2.5 * radius;
                let waits = self.units.iter().filter(|u| u.alive() && u.id < unit.id && u.position.distance(line.begin) < AROUND).filter_map(Unit::approach).filter(|o| o.strip == a.strip && o.stage == Stage::Join).count();
                let altitude = line.begin.y + SLOPE * length + LAYER * waits as f64;
                if near && waits == 0 && state.position.y - altitude < 0.4 * SLOPE * length && v < 1.25 * joining {
                    let needed = stopping(craft, state.mass(craft));
                    let run = |reversed| self.free_run(unit.id, a, reversed, needed);
                    if let Some(aim) = run(a.reversed) {
                        (a.aim, a.stage) = (aim, Stage::Descend);
                    } else if run(!a.reversed).is_some() && self.is_clear(&Line::of(strip, !a.reversed), length) {
                        a.reversed = !a.reversed;
                    }
                }
                let direction = if distance < 2.0 * radius { circle(state.position, entry, radius) } else { (entry - state.position).with_y(0.0).normalize() };
                let spare = (distance - 2.0 * radius).max(0.0);
                let speed = (joining * joining + 3.0 * spare).sqrt().min(usual_speed(craft).max(joining));
                let leg = Leg { direction, altitude: altitude.max(state.position.y.min(altitude + 0.1 * spare)), speed, clearance: 0.4 * SLOPE * length, dive: DIVE, turn: TURN };
                navigate(craft, state, &self.terrain, &self.statics, &leg, c);
            }
            Stage::Descend => {
                let before = a.aim - way;
                let slope = SLOPE * before;
                let fails = v > 1.3 * FINAL * slowest || right.abs() > 0.6 * strip.half_width || (height - slope).abs() > OFF;
                let flare = FLARE * v;
                let taken = || self.free_run(unit.id, a, a.reversed, stopping(craft, state.mass(craft))).is_none();
                if state.on_wheels {
                    a.stage = Stage::Roll;
                } else if height > flare && (before < -OFF / SLOPE || (height < DECISION * v && fails) || taken()) {
                    a.stage = Stage::Abandon;
                }
                let nose = line.toward(right, BACK * v);
                if height < flare {
                    let sink = TOUCH + (SLOPE - TOUCH) * (height / flare).clamp(0.0, 1.0);
                    c.aim = Some((nose - DVec3::Y * sink).normalize());
                    (c.lever, c.brake, c.gear, c.flaps) = (0.0, false, true, true);
                    return;
                }
                let path = state.velocity.with_y(0.0).normalize_or(line.ahead);
                let turn = wrap(heading(nose) - heading(path)).clamp(-TURN, TURN);
                let direction = along(heading(path) + turn);
                let top = SLOPE * length;
                let steady = if slope < top { -SLOPE } else { 0.0 };
                let mut climb = (steady + (slope.min(top) - height) / (6.0 * v)).clamp(-0.12, 0.08);
                if before > 0.3 * length {
                    climb = climb.max(slope_over(&self.terrain, &self.statics, state.position, direction, v, CLEAR).min(0.15));
                }
                c.aim = Some((direction + DVec3::Y * climb).normalize());
                // The speed falls to that of the approach in the first half of it.
                let share = ((before / length - 0.5) / 0.5).clamp(0.0, 1.0);
                let speed = slowest * (FINAL + (JOINING - FINAL) * share);
                c.lever = lever(craft, state, ((speed - v) * 0.3).clamp(-4.0, 3.0));
                (c.gear, c.flaps, c.brake) = (true, before < length, v > speed + 10.0);
            }
            Stage::Abandon => {
                self.take_off(craft, state, heading(line.ahead), height, c);
                if height > AWAY {
                    a.stage = Stage::Join;
                }
            }
            Stage::Roll => {
                c.aim = Some(line.toward(right, 60.0));
                (c.lever, c.brake, c.gear, c.flaps) = (0.0, true, true, false);
                if height > OFF {
                    a.stage = Stage::Abandon;
                } else if v < 0.3 {
                    a.stage = Stage::Stand(self.time());
                }
            }
            Stage::Stand(since) => {
                (c.lever, c.brake, c.aim) = (0.0, true, None);
                if !unit.manned && self.time() - since > PAUSE {
                    a.stage = self.stand(unit, craft, strip, &line, way).map_or(Stage::Rest, Stage::Leave);
                }
            }
            Stage::Leave(place) => {
                if taxi(craft, state, place, c) {
                    a.stage = Stage::Rest;
                }
            }
            Stage::Rest => (c.lever, c.brake, c.aim) = (0.0, true, None),
        }
    }
}
