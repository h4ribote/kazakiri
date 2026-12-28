//! Automatic landings on runways: the way to the approach, the descent to the runway, the roll and the way off it. Automatic pilots land by their orders, and humans hand their aircraft over for it.

use super::fight::has_enough;
use super::ground::{CORNER, Line, taxi};
use super::route::{circle, lever, navigate, slope_over, usual_speed};
use super::{DIVE, Leg, Orders, launchers};
use crate::air::GRAVITY;
use crate::aircraft::Aircraft;
use crate::deck::Deck;
use crate::event::Refusal;
use crate::flight::{Controls, State};
use crate::kind::Kind;
use crate::ship::{along, heading, wrap};
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::World;
use anyhow::{Context, Result};
use glam::{DQuat, DVec3};
use kazakiri_data::mission::Glidepath;

/// Way behind the beginning of a runway at which the wheels of a human should touch, who lands by eye.
pub const TOUCHDOWN: f64 = 300.0;
/// Slope of the approach, and time in seconds that it takes.
pub const SLOPE: f64 = 0.052;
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
/// The same error above a deck, and speed of the approach to it, relative to the lowest one with flaps, for the sake of the wires.
const PRECISE: f64 = 4.0;
const SLOW: f64 = 1.02;
/// Shares of the length of an approach between which an aircraft that is already on it goes straight on. The nearer end leaves time for the gear, the flaps and the last corrections.
const STRAIGHT: [f64; 2] = [0.3, 1.2];
/// Errors with which it still counts as being on it: beside the line and in height for every metre before the touch, in radians between its way and the line, and in speed relative to the lowest one with flaps.
const ASIDE: f64 = 0.06;
const BESIDE: f64 = 0.02;
const ASKEW: f64 = 0.15;
const HASTE: f64 = 0.25;
/// Rate in radians per second above which a ship counts as turning.
const SWING: f64 = 0.001;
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

/// Where an aircraft with wings lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Index among the runways of the map.
    Strip(usize),
    /// Ship whose deck has wires.
    Ship(UnitId),
}

/// Landing of an aircraft with wings on a runway or on a deck.
#[derive(Clone, Debug, PartialEq)]
pub struct Approach {
    field: Field,
    /// It leads against the direction of takeoff.
    reversed: bool,
    /// Way from the beginning of the runway to the end of the slope.
    aim: f64,
    stage: Stage,
    /// It waits because others use the place or stand in the way, or because the ship turns.
    blocked: bool,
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

/// The place of a landing at one moment.
struct Track {
    line: Line,
    half_width: f64,
    slope: f64,
    /// Velocity of the place, which may lie on a ship.
    velocity: DVec3,
    on_ship: bool,
    /// The ship is in a turn, so that the place swings around.
    swings: bool,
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

/// Speed in the air at a way before the touch, relative to the lowest one with flaps. It falls to that of the last part in the first half of the approach.
fn descent_speed(track: &Track, before: f64, length: f64) -> f64 {
    let share = ((before / length - 0.5) / 0.5).clamp(0.0, 1.0);
    let last = if track.on_ship { SLOW } else { FINAL };
    last + (JOINING - last) * share
}

/// Whether an aircraft already comes down toward a place as on an approach, near enough to its line, its slope and its speed.
fn is_on_approach(craft: &Aircraft, state: &State, track: &Track, aim: f64) -> bool {
    let slowest = approach_speed(craft, state);
    let length = slowest * APPROACH;
    let (way, right) = track.line.local(state.position);
    let before = aim - way;
    let height = state.position.y - craft.spec.center.y - track.line.begin.y;
    let over = (state.velocity - track.velocity).with_y(0.0);
    let fast = state.velocity.length() / slowest - descent_speed(track, before, length);
    !track.swings
        && !state.on_wheels
        && (STRAIGHT[0] * length..STRAIGHT[1] * length).contains(&before)
        && right.abs() < track.half_width + ASIDE * before
        && (height - (track.slope * before).min(SLOPE * length)).abs() < OFF + BESIDE * before
        && over.length() > 1.0
        && over.angle_between(track.line.ahead) < ASKEW
        && state.velocity.length() > 0.95 * slowest
        && fast < HASTE
}

impl Approach {
    pub fn field(&self) -> Field {
        self.field
    }

    pub fn is_blocked(&self) -> bool {
        self.blocked
    }

    /// Whether the aircraft stands on the runway or beside it.
    pub fn is_over(&self) -> bool {
        matches!(self.stage, Stage::Stand(_) | Stage::Leave(_) | Stage::Rest)
    }

    /// Whether nothing but the landing counts any more.
    pub(super) fn is_committed(&self) -> bool {
        !matches!(self.stage, Stage::Join)
    }

    /// Whether the landing area of a ship belongs to this landing until the aircraft is held.
    pub(crate) fn uses(&self, ship: UnitId) -> bool {
        self.field == Field::Ship(ship) && self.is_committed() && !self.is_over()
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
            MotionState::Aircraft(state) => self.approach_to(unit, unit.kind.aircraft.as_ref().unwrap(), state, airfield).ok_or(Refusal::NoRunway)?,
            MotionState::Helicopter(state) => {
                let craft = unit.kind.helicopter.as_ref().unwrap();
                let deck = match airfield {
                    Some(name) => self.home_ship(name).and_then(|ship| Some((ship.id, self.free_berth(ship, id)?))),
                    None => self.deck_near(unit.side, id, state.position, SHIPS),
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

    /// Landing on the nearest runway that is long enough or deck with wires of the own side, or on the one that is named. A runway is used from the end that is easier to reach. What the aircraft already comes down to is nearest.
    pub(super) fn approach_to(&self, unit: &Unit, craft: &Aircraft, state: &State, airfield: Option<&str>) -> Option<Landing> {
        let needed = runway_needed(craft, state.mass(craft));
        let v = approach_speed(craft, state);
        let strips = self.terrain.strips.iter().enumerate().filter(|(_, s)| craft.has_gear() && airfield.is_none_or(|a| a == s.name) && 2.0 * s.half_length >= needed);
        let ways = strips.flat_map(|(i, s)| [false, true].map(|reversed| (i, reversed, Line::of(s, reversed))));
        let cost = |line: &Line, field: Field, reversed: bool, aim: f64| {
            if self.track(field, reversed).is_some_and(|t| is_on_approach(craft, state, &t, aim)) {
                return 0.0;
            }
            let start = line.place(MARGIN - v * APPROACH, 0.0);
            (start - state.position).with_y(0.0).length() + if self.is_clear(line, v * APPROACH) { 0.0 } else { DETOUR }
        };
        let runways = ways.map(|(i, reversed, line)| (cost(&line, Field::Strip(i), reversed, MARGIN), Field::Strip(i), reversed, MARGIN));
        let ships = self.units.iter().filter(|u| craft.has_gear() && craft.spec.hook.is_some() && u.side == unit.side && airfield.is_none_or(|a| a == u.name) && self.deck_works(u));
        let decks = ships.filter_map(|u| {
            let area = Deck::of(u)?.area()?;
            Some((cost(&Line::on_deck(&area), Field::Ship(u.id), false, area.aim), Field::Ship(u.id), false, area.aim))
        });
        let (_, field, reversed, aim) = runways.chain(decks).min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(Landing::Runway(Box::new(Approach { field, reversed, aim, stage: Stage::Join, blocked: false })))
    }

    /// Where a landing leads at the moment, or `None` when the ship has sunk.
    fn track(&self, field: Field, reversed: bool) -> Option<Track> {
        match field {
            Field::Strip(i) => {
                let strip = &self.terrain.strips[i];
                Some(Track { line: Line::of(strip, reversed), half_width: strip.half_width, slope: SLOPE, velocity: DVec3::ZERO, on_ship: false, swings: false })
            }
            Field::Ship(id) => {
                let deck = Deck::of(self.get(id)?)?;
                let area = deck.area()?;
                Some(Track { velocity: deck.velocity_at(area.begin), line: Line::on_deck(&area), half_width: area.half_width, slope: area.slope, on_ship: true, swings: deck.turning().abs() > SWING })
            }
        }
    }

    /// An aircraft on the slope before a landing, with a quarter of its fuel and the controls that keep it there.
    pub(crate) fn before_landing(&self, kind: &Kind, path: &Glidepath) -> Result<(State, Controls)> {
        let craft = kind.aircraft.as_ref().context("only aircraft with wings start on an approach")?;
        let strip = self.terrain.strips.iter().position(|s| s.name == path.to).map(Field::Strip);
        let field = strip.or_else(|| self.home_ship(&path.to).map(|u| Field::Ship(u.id))).with_context(|| format!("\"{}\" is neither an airfield nor a ship in the world", path.to))?;
        let track = self.track(field, false).with_context(|| format!("\"{}\" has no landing area", path.to))?;
        let aim = match field {
            Field::Ship(id) => self.get(id).and_then(Deck::of).and_then(|d| d.area()).map_or(0.0, |a| a.aim),
            Field::Strip(_) => TOUCHDOWN.min(track.line.length / 2.0),
        };
        let fuel = *craft.spec.mass.fuel / 4.0;
        let mass = craft.spec.mass.empty + fuel;
        let speed = SLOW * craft.approach_speed(mass);
        let over = speed - track.velocity.dot(track.line.ahead);
        let velocity = track.velocity + (track.line.ahead - DVec3::Y * track.slope) * over;
        let place = track.line.place(aim - *path.distance, 0.0) + DVec3::Y * (track.slope * *path.distance + craft.spec.center.y);
        let mut state = State { fuel, gear: 1.0, flaps: 1.0, hook: (track.on_ship && craft.spec.hook.is_some()) as u8 as f64, hooks: track.on_ship, ..State::airborne(craft, place, velocity) };
        // The nose stands above the path by the angle at which the wing carries the aircraft.
        let level = state.attitude;
        let (mut low, mut high) = (0.0, *craft.spec.wing.stall);
        for _ in 0..20 {
            let alpha = (low + high) / 2.0;
            let flow = state.flow();
            if flow.pressure * craft.spec.wing.area * craft.lift(alpha, 1.0) < mass * GRAVITY { low = alpha } else { high = alpha }
        }
        state.attitude = level * DQuat::from_rotation_x(low);
        let lever = lever(craft, &state, 0.0);
        state.power = lever.min(1.0);
        Ok((state, Controls { lever, flaps: true, gear: true, ..Controls::default() }))
    }

    /// Whether another aircraft of the own side comes down to a ship, so that it should hold its course.
    pub(crate) fn expects_landing(&self, ship: UnitId) -> bool {
        self.units.iter().filter(|u| u.alive()).filter_map(Unit::approach).any(|a| a.uses(ship))
    }

    /// Ship that floats, by the name that an order to land gives. An airfield with the same name comes first.
    pub(super) fn home_ship(&self, name: &str) -> Option<&Unit> {
        self.find(name).filter(|u| u.alive() && self.terrain.strip(name).is_none())
    }

    /// Whether the orders send an aircraft to its airfield or its ship: the fuel only lasts for the way, no weapon for the targets is left, a fighter has had enough, or nothing else is to do.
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
        // Helicopters judge their weapons themselves, because they also fight with guns.
        let armed = given.attack.is_empty() || unit.hover().is_some() || launchers(unit).any(|(_, l)| l.needs_target);
        let guards = self.ward(orders).is_some();
        let tired = (given.hunt.is_some() || guards) && unit.flight().is_some_and(|state| has_enough(unit, state, &orders.fight));
        orders.homeward |= !armed || tired || fuel < flow * (DETOURS * way / speed + RESERVE);
        let gone = |name: &String| self.progress.appeared.get(name).is_some_and(|id| unit.senses.lost.contains(id));
        let ended = match given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r)) {
            Some(route) => !route.repeat && orders.next >= route.points.len(),
            None => given.attack.iter().all(gone) && given.hunt.is_none() && !guards,
        };
        orders.homeward || (ended && given.orbit.is_none())
    }

    /// Goes on with the landing that the controls of an aircraft carry.
    pub(super) fn go_down(&self, unit: &Unit, craft: &Aircraft, state: &State, c: &mut Controls) {
        if let Some(Landing::Runway(mut approach)) = c.landing.take()
            && let Some(track) = self.track(approach.field, approach.reversed)
        {
            self.land(unit, craft, state, &track, &mut approach, c);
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
        here.is_some_and(|strip| self.units.iter().filter(|u| u.alive() && u.id != unit.id).filter_map(Unit::approach).any(|a| a.field == Field::Strip(strip) && a.occupies()))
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
    fn free_run(&self, id: UnitId, craft: &Aircraft, approach: &Approach, reversed: bool, needed: f64) -> Option<f64> {
        let Track { line, half_width, .. } = self.track(approach.field, reversed)?;
        let occupied = self.units.iter().filter(|u| u.alive() && u.id != id).filter_map(Unit::approach).any(|a| a.field == approach.field && a.occupies());
        if let Field::Ship(ship) = approach.field {
            // The way of the wires has to be free of everything that stands on the deck.
            let deck = Deck::of(self.get(ship).filter(|s| self.deck_works(s))?)?;
            let lane = deck.landing_lane(craft)?;
            let free = !occupied && !self.taken(&deck, id).iter().any(|t| lane.touch(t).is_some());
            return free.then_some(approach.aim);
        }
        let mut standing = vec![];
        for u in self.units.iter().filter(|u| u.alive() && u.id != id) {
            if occupied {
                return None;
            }
            let (way, right) = line.local(u.position);
            if u.position.y < line.begin.y + 15.0 && right.abs() < half_width + 10.0 && (0.0..line.length).contains(&way) {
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
    fn land(&self, unit: &Unit, craft: &Aircraft, state: &State, track: &Track, a: &mut Approach, c: &mut Controls) {
        let line = &track.line;
        // Speeds in the air count for the wing, and those over the runway or the deck for the way.
        let over = state.velocity - track.velocity;
        let v = state.velocity.length();
        let slowest = approach_speed(craft, state);
        let height = state.position.y - craft.spec.center.y - line.begin.y;
        let (way, right) = line.local(state.position);
        let length = slowest * APPROACH;
        if a.stage == Stage::Join
            && is_on_approach(craft, state, track, a.aim)
            && let Some(aim) = self.free_run(unit.id, craft, a, a.reversed, stopping(craft, state.mass(craft)))
        {
            (a.aim, a.stage, a.blocked) = (aim, Stage::Descend, false);
        }
        match a.stage {
            Stage::Join => {
                let joining = JOINING * slowest;
                let radius = joining * TURNING;
                let entry = line.place(a.aim - length - 2.0 * radius, 0.0);
                let distance = (entry - state.position).with_y(0.0).length();
                let near = distance < 2.5 * radius;
                let waits = self.units.iter().filter(|u| u.alive() && u.id < unit.id && u.position.distance(line.begin) < AROUND).filter_map(Unit::approach).filter(|o| o.field == a.field && o.stage == Stage::Join).count();
                let altitude = line.begin.y + SLOPE * length + LAYER * waits as f64;
                a.blocked = near && (waits > 0 || track.swings);
                if near && !a.blocked && state.position.y - altitude < 0.4 * SLOPE * length && v < 1.25 * joining {
                    let needed = stopping(craft, state.mass(craft));
                    let run = |reversed| self.free_run(unit.id, craft, a, reversed, needed);
                    let other = || !track.on_ship && run(!a.reversed).is_some() && self.track(a.field, !a.reversed).is_some_and(|t| self.is_clear(&t.line, length));
                    if let Some(aim) = run(a.reversed) {
                        (a.aim, a.stage) = (aim, Stage::Descend);
                    } else if other() {
                        a.reversed = !a.reversed;
                    } else {
                        a.blocked = true;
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
                let slope = track.slope * before;
                // The wires leave less room for errors than a runway.
                let [aside, off] = if track.on_ship { [0.35 * track.half_width, PRECISE] } else { [0.6 * track.half_width, OFF] };
                let fails = v > 1.3 * FINAL * slowest || right.abs() > aside || (height - slope).abs() > off;
                // On a deck the wheels touch at the end of the slope, without a flare.
                let flare = if track.on_ship { 0.0 } else { FLARE * v };
                let decides = height < if track.on_ship { DECISION / 2.0 * v } else { DECISION * v };
                let taken = || self.free_run(unit.id, craft, a, a.reversed, stopping(craft, state.mass(craft))).is_none();
                if state.on_wheels {
                    a.stage = Stage::Roll;
                } else if height > flare && (before < -OFF / SLOPE || (decides && fails) || taken()) {
                    a.stage = Stage::Abandon;
                }
                let nose = line.toward(right, BACK * v);
                if height < flare {
                    let sink = TOUCH + (SLOPE - TOUCH) * (height / flare).clamp(0.0, 1.0);
                    c.aim = Some((nose - DVec3::Y * sink).normalize());
                    (c.lever, c.brake, c.gear, c.flaps) = (0.0, false, true, true);
                    return;
                }
                // The wanted way leads over the deck, and the path in the air follows from it with the motion of the ship.
                let pace = over.with_y(0.0).length();
                let path = state.velocity.with_y(0.0).normalize_or(line.ahead);
                let turn = wrap(heading(nose * pace + track.velocity) - heading(path)).clamp(-TURN, TURN);
                let direction = along(heading(path) + turn);
                let top = SLOPE * length;
                let steady = if slope < top { -track.slope } else { 0.0 };
                let ease = if track.on_ship { 3.0 } else { 6.0 };
                let sink = steady + (slope.min(top) - height) / (ease * pace.max(1.0));
                let mut climb = (sink * pace / state.velocity.with_y(0.0).length().max(1.0)).clamp(-0.12, 0.08);
                if before > 0.3 * length {
                    climb = climb.max(slope_over(&self.terrain, &self.statics, state.position, direction, v, CLEAR).min(0.15));
                }
                c.aim = Some((direction + DVec3::Y * climb).normalize());
                let speed = slowest * descent_speed(track, before, length);
                c.lever = lever(craft, state, ((speed - v) * 0.3).clamp(-4.0, 3.0));
                (c.gear, c.flaps, c.brake) = (true, before < length, v > speed + 10.0);
            }
            Stage::Abandon => {
                self.take_off(craft, state, heading(line.ahead), height, c);
                if height > AWAY {
                    a.stage = Stage::Join;
                }
            }
            // Until a wire holds, the engines run up for another approach.
            Stage::Roll if track.on_ship => {
                let held = state.wire.is_some() || state.tied.is_some();
                c.aim = Some((line.ahead + DVec3::Y * if held { 0.0 } else { 0.05 }).normalize());
                (c.lever, c.brake, c.gear, c.flaps) = (if held { 0.0 } else { craft.full_power() }, held, true, true);
                if state.tied.is_some() {
                    a.stage = Stage::Rest;
                } else if !held && (way > line.length || height > OFF) {
                    a.stage = Stage::Abandon;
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
                if let Field::Strip(i) = a.field
                    && !unit.manned
                    && self.time() - since > PAUSE
                {
                    a.stage = self.stand(unit, craft, &self.terrain.strips[i], line, way).map_or(Stage::Rest, Stage::Leave);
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
