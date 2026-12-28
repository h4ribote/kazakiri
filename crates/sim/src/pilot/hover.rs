//! Automatic flight of helicopters: along a route low over the land, and down to a place near its end where they can stand.

use super::attack::CALM_AFTER;
use super::evade::{Danger, across};
use super::stalk::Shot;
use super::{Landing, Orders, Phase};
use crate::deck::{Deck, Floor};
use crate::rotor::{Helicopter, SLOPE, State, Steer, Wish};
use crate::ship::{heading, wrap};
use crate::unit::{Unit, UnitId};
use crate::vehicle::block::flat;
use crate::world::{TICK, World};
use glam::DVec3;
use std::f64::consts::TAU;

/// Height above ground and water, and above the tops of things, that is kept on the way. It lies above the trees.
const CLEARANCE: f64 = 35.0;
const ROOF_CLEARANCE: f64 = 20.0;
/// Height of the wheels up to which a helicopter climbs straight up.
const LIFTED: f64 = 12.0;
/// Time in seconds and distance in metres for which the pilot looks ahead, and distance between the places at which he looks.
const FORESIGHT: f64 = 12.0;
const NEAREST: f64 = 80.0;
const STRIDE: f64 = 20.0;
/// Deceleration in m/s2 before a stop, and distance to the goal from which it is approached without a turn.
const BRAKING: f64 = 2.0;
pub(super) const CLOSE: f64 = 50.0;
/// Distance to the goal at which the descent begins.
const ABOVE: f64 = 2.5;
/// Farthest place from the end of a route at which a helicopter lands, distance between the places that are compared, and room beyond the rotor.
const FARTHEST: f64 = 240.0;
const GRID: f64 = 12.0;
pub(super) const ROOM: f64 = 4.0;
/// Speed without a route, relative to the highest one.
pub(super) const USUAL: f64 = 0.8;
/// Distance to the left of a ship at which a helicopter waits for a free place on its deck.
const BESIDE: f64 = 150.0;
/// Way to a place at which the ground may hide a helicopter from a missile, and the distance from which the missile looks there.
const SHELTER: f64 = 200.0;
const FARAWAY: f64 = 3000.0;
/// Cosine of the angle between two directions below which a missile comes from elsewhere.
const ELSEWHERE: f64 = 0.7;
/// Speed in m/s below which a helicopter that stops no longer has to look out for the land ahead.
const SLOW: f64 = 2.0;

/// How a helicopter evades a missile, with the direction and the kind of the missile for which that was chosen.
#[derive(Clone, Copy, Debug)]
pub(super) struct Swerve {
    from: DVec3,
    silent: bool,
    way: Out,
}

#[derive(Clone, Copy, Debug)]
enum Out {
    /// To a place that the ground hides.
    Behind(DVec3),
    /// Fast along a direction across the way of a missile that follows heat, so that the decoys stay behind.
    Across(DVec3),
    /// It stops in the air, because a seeker with a radar hardly sees what does not move, and takes the drifting decoys for it.
    Still,
}

/// Where a helicopter goes.
struct Goal {
    place: DVec3,
    /// Velocity of the place, which may lie on a ship.
    velocity: DVec3,
    /// Direction of the nose at the landing.
    nose: Option<DVec3>,
    ship: Option<UnitId>,
    lands: bool,
}

impl Goal {
    /// A place on the land.
    fn still(place: DVec3, lands: bool) -> Goal {
        Goal { place, velocity: DVec3::ZERO, nose: None, ship: None, lands }
    }
}

/// Way over the land toward a goal.
pub(super) struct Trip {
    /// Horizontal way to the goal, and its velocity.
    pub offset: DVec3,
    pub velocity: DVec3,
    /// Direction in which it begins.
    pub direction: DVec3,
    pub speed: f64,
    /// The helicopter comes to a stop at the goal.
    pub stops: bool,
    pub altitude: Option<f64>,
}

/// A helicopter with everything around it that its pilot looks at.
pub(super) struct Flight<'a> {
    world: &'a World,
    pub state: &'a State,
    pub craft: &'a Helicopter,
    decks: Vec<Deck<'a>>,
    pub nose: DVec3,
    /// Height of the wheels above the ground, the water or a deck.
    pub height: f64,
    /// Velocity relative to which the flight assistance works.
    frame: DVec3,
}

impl<'a> Flight<'a> {
    pub fn new(world: &'a World, state: &'a State, craft: &'a Helicopter) -> Flight<'a> {
        let decks = world.decks();
        let low = state.position - DVec3::Y * craft.stature(state.gear);
        let floor = Floor::below(&world.terrain, &decks, low, state.lashed.map(|l| l.ship));
        let (height, frame) = (low.y - floor.surface(low.x, low.z), floor.frame(state.position));
        Flight { world, state, craft, decks, nose: state.attitude * DVec3::NEG_Z, height, frame }
    }

    /// Share of the rate of turn that brings the nose to a direction.
    pub fn turn(&self, direction: DVec3) -> f64 {
        self.turn_by(wrap(heading(direction) - heading(self.nose)))
    }

    fn turn_by(&self, angle: f64) -> f64 {
        (1.5 * angle / *self.craft.spec.turn_rate).clamp(-1.0, 1.0)
    }

    /// Slow flight to a place that lies at an offset and has a velocity, in any direction and without a turn.
    pub fn creep(&self, offset: DVec3, velocity: DVec3) -> Steer {
        Steer::at(self.craft, (offset.with_y(0.0) * 0.4).clamp_length_max(8.0) + velocity - self.frame, self.nose)
    }

    /// Flies toward a goal over the land, the things and the ships.
    pub fn travel(&self, trip: &Trip) -> Wish {
        let off = wrap(heading(trip.direction) - heading(self.nose));
        let mut v = trip.speed * (1.0 - off.abs() / 0.8).max(0.0);
        if trip.stops {
            v = v.min((2.0 * BRAKING * (trip.offset.length() - CLOSE / 2.0).max(0.0)).sqrt());
        }
        let (climb, fastest) = self.rise(trip.direction * trip.speed, trip.altitude);
        let ahead = self.nose.with_y(0.0).normalize_or(trip.direction) * v.min(fastest);
        // The assistance flies relative to a ship near by, while the goal may move with another speed.
        Wish { steer: Steer::at(self.craft, ahead + trip.velocity - self.frame, self.nose), climb, turn: self.turn_by(off), gear: false, engines: true }
    }

    /// Lowest altitude above a place that is kept on the way.
    pub fn floor(&self, p: DVec3) -> f64 {
        let room = *self.craft.spec.rotor.radius + ROOM;
        let roofs = self.decks.iter().filter_map(|d| d.roof(p.x, p.z, room)).fold(self.world.statics.roof(p.x, p.z), f64::max);
        (self.world.terrain.surface(p.x, p.z) + CLEARANCE).max(roofs + ROOF_CLEARANCE)
    }

    /// Share of the climb that leads over the land, the things and the ships along a velocity, up to an altitude if one is given, and the speed at which the climb keeps up with them.
    pub fn rise(&self, velocity: DVec3, altitude: Option<f64>) -> (f64, f64) {
        let (from, along) = (self.state.position, velocity.normalize_or_zero());
        let fastest_climb = *self.craft.spec.climb_rate;
        let reach = (velocity.length() * FORESIGHT).max(NEAREST);
        let places = (0..=(reach / STRIDE) as usize).map(|i| i as f64 * STRIDE);
        let (mut highest, mut fastest) = (self.floor(from), f64::INFINITY);
        for way in places {
            let top = self.floor(from + along * way);
            // What lies farther away may still be reached by a climb on the way.
            highest = highest.max(top - way * 0.1);
            // The way slows down only for what would come close, because the rest is climbed over in passing.
            let missing = top - from.y - 0.5 * ROOF_CLEARANCE;
            if missing > 0.0 {
                fastest = fastest.min((way - STRIDE).max(0.0) * fastest_climb / (1.2 * missing));
            }
        }
        let wanted = highest.max(altitude.unwrap_or(f64::NEG_INFINITY));
        ((0.5 * (wanted - from.y) / fastest_climb).clamp(-0.6, 1.0), fastest)
    }
}

impl World {
    /// Flies a helicopter for one moment.
    pub(super) fn fly_helicopter(&mut self, id: UnitId) {
        let unit = self.get(id).unwrap();
        let mut orders = unit.orders.clone();
        let mut shot = None;
        let decoy = if unit.manned || unit.grounded() { None } else { self.take_alarm(unit, &mut orders) };
        let wish = self.decide_hover(unit, &mut orders, &mut shot);
        let kept = self.missiles_kept(unit, &orders);
        let until = self.time() + TICK;
        let unit = self.get_mut(id).unwrap();
        (unit.controls.wish, unit.orders) = (wish, orders);
        kept.into_iter().for_each(|i| unit.equipment[i].claimed = until);
        if let Some((launcher, target)) = shot {
            self.release_from(id, launcher, Some(target)).expect("the launch was found possible");
        }
        if let Some(dispenser) = decoy {
            // Between two releases of a dispenser the decoy is left out.
            _ = self.release_from(id, dispenser, None);
        }
    }

    /// Lets the pilot of a flying helicopter evade a missile that he notices, until some time after the last sign of it. Gives the dispenser that releases a decoy now.
    fn take_alarm(&self, unit: &Unit, orders: &mut Orders) -> Option<usize> {
        let now = self.time();
        let (danger, decoy) = self.alarm(unit, &self.threats(unit.id), false, orders);
        if let Some(danger) = danger.filter(|d| d.near) {
            orders.phase = Phase::Evade { danger, until: now + CALM_AFTER };
        } else if matches!(orders.phase, Phase::Evade { until, .. } if now >= until) {
            (orders.phase, orders.swerve) = (Phase::Follow, None);
        }
        decoy
    }

    /// Evades a missile: behind the ground if that hides the helicopter near by, and otherwise by what the seeker of the missile is bad at.
    fn swerve(&self, flight: &Flight, danger: &Danger, swerve: &mut Option<Swerve>) -> Wish {
        let place = flight.state.position;
        // The choice stays until a missile of another kind or from elsewhere counts.
        swerve.take_if(|s| s.silent != danger.silent || s.from.dot(danger.direction) < ELSEWHERE);
        let way = swerve.get_or_insert_with(|| {
            let sides = across(flight.nose, danger);
            let missile = place + danger.direction * FARAWAY;
            let hidden = |p: &DVec3| self.terrain.blocks(missile, p.with_y(flight.floor(*p)));
            let shelter = [place, place + sides[0] * SHELTER, place + sides[1] * SHELTER].into_iter().find(hidden);
            let way = match shelter {
                Some(p) => Out::Behind(p),
                None if danger.silent => Out::Across(sides[0]),
                None => Out::Still,
            };
            Swerve { from: danger.direction, silent: danger.silent, way }
        });
        let speed = *flight.craft.spec.max_speed;
        match way.way {
            Out::Behind(p) => {
                let offset = (p - place).with_y(0.0);
                if offset.length() < CLOSE {
                    return Wish { steer: flight.creep(offset, DVec3::ZERO), climb: flight.rise(DVec3::ZERO, None).0, gear: false, ..Wish::HOVER };
                }
                flight.travel(&Trip { offset, velocity: DVec3::ZERO, direction: offset.normalize(), speed, stops: true, altitude: None })
            }
            Out::Across(direction) => {
                let off = wrap(heading(direction) - heading(flight.nose));
                let (climb, fastest) = flight.rise(direction * speed, None);
                // Until the nose has come around, the helicopter also slips toward the new direction.
                let steer = Steer::Speed { ahead: (off.cos().max(0.0) * speed).min(fastest) / speed, aside: off.sin() };
                Wish { steer, climb, turn: flight.turn(direction), gear: false, engines: true }
            }
            Out::Still => {
                let velocity = flight.state.velocity.with_y(0.0);
                let climb = if velocity.length() > SLOW { flight.rise(velocity, None).0.max(0.0) } else { 0.0 };
                Wish { climb, gear: false, ..Wish::HOVER }
            }
        }
    }

    fn decide_hover(&self, unit: &Unit, orders: &mut Orders, shot: &mut Shot) -> Wish {
        let (state, craft) = (unit.hover().unwrap(), unit.kind.helicopter.as_ref().unwrap());
        // On the ground it waits for those who are to get in, and while somebody gets in or out.
        if state.on_ground && (self.time() < unit.halts || self.awaits(unit)) {
            return Wish { engines: false, ..Wish::HOVER };
        }
        // A human has handed it over for a landing.
        let asked = unit.controls.landing.as_ref().filter(|_| unit.manned);
        let homeward = asked.is_none() && self.turns_home(unit, orders);
        let flight = Flight::new(self, state, craft);
        // Who is at a place in cover goes down there instead.
        if let Phase::Evade { danger, .. } = &orders.phase
            && asked.is_none()
            && !state.on_ground
            && !orders.stalk.is_covered(state.position)
        {
            return self.swerve(&flight, danger, &mut orders.swerve);
        }
        if asked.is_none()
            && let Some(wish) = self.stalk(unit, &flight, orders, shot)
        {
            return wish;
        }
        let home = unit.orders.given.land.as_deref().filter(|_| asked.is_none());
        let route = orders.given.route.as_ref().filter(|_| asked.is_none()).and_then(|r| self.progress.mission.routes.get(r));
        let back = orders.stalk.home.filter(|_| asked.is_none());
        if asked.is_none() && route.is_none() && !homeward && back.is_none() {
            // Without a destination it stays where it is.
            return Wish { gear: state.on_ground, engines: !state.on_ground, ..Wish::HOVER };
        }
        let speed = route.map_or(USUAL * *craft.spec.max_speed, |r| r.speed.min(*craft.spec.max_speed));
        let reach = (speed * 1.5).max(30.0);
        // Who has had enough of a fight goes to the end of the route at once.
        let next = if homeward || orders.homeward || asked.is_some() { None } else { self.next_point(orders, |p| p.distance(unit.position.with_y(0.0)) < reach) };
        let goal = match (next, asked) {
            (Some(point), _) => {
                orders.berth = None;
                Goal::still(point, false)
            }
            (None, Some(Landing::Deck(ship, place))) => self.goal_on_deck(*ship, Some(place)).unwrap_or(Goal::still(unit.position, false)),
            (None, Some(Landing::Place(p))) => Goal::still(*p, true),
            (None, _) => {
                if let Some(ship) = home.and_then(|name| self.home_ship(name)) {
                    if orders.berth.as_ref().is_none_or(|b| b.0 != ship.id) {
                        orders.berth = self.free_berth(ship, unit.id).map(|place| (ship.id, place));
                    }
                    self.goal_on_deck(ship.id, orders.berth.as_ref().map(|b| b.1.as_str())).unwrap_or(Goal::still(unit.position, false))
                } else {
                    let place = *orders.waiting.get_or_insert_with(|| {
                        let start = back.unwrap_or(unit.position);
                        let (x, z) = route.map_or((start.x, start.z), |r| r.points.last().unwrap().xz());
                        let place = home.and_then(|name| self.helipad(craft, unit.id, name)).or_else(|| self.landing_place(craft, DVec3::new(x, 0.0, z)));
                        place.unwrap_or(DVec3::new(x, f64::INFINITY, z))
                    });
                    Goal::still(place, place.y.is_finite())
                }
            }
        };
        let offset = (goal.place - state.position).with_y(0.0);
        let there = if goal.ship.is_some() { state.lashed.map(|l| l.ship) == goal.ship } else { offset.length() < FARTHEST };
        if state.on_ground && next.is_none() && there {
            return Wish { engines: false, ..Wish::HOVER };
        }
        if flight.height < LIFTED && (next.is_some() || offset.length() > CLOSE) {
            return Wish { climb: 1.0, ..Wish::HOVER };
        }
        if next.is_none() && offset.length() < CLOSE {
            let down = goal.lands && offset.length() < ABOVE;
            let climb = if down { -1.0 } else { flight.rise(DVec3::ZERO, None).0 };
            return Wish { steer: flight.creep(offset, goal.velocity), climb, turn: goal.nose.map_or(0.0, |n| flight.turn(n)), gear: goal.lands, engines: true };
        }
        let direction = offset.normalize_or(DVec3::NEG_Z);
        flight.travel(&Trip { offset, velocity: goal.velocity, direction, speed, stops: next.is_none(), altitude: route.and_then(|r| r.altitude).map(|a| *a) })
    }

    /// Place on the deck of a ship as a goal, or beside the ship while there is none.
    fn goal_on_deck(&self, ship: UnitId, place: Option<&str>) -> Option<Goal> {
        let ship = self.get(ship)?;
        let deck = Deck::of(ship)?;
        let berth = place.and_then(|name| deck.mount(name)).map(|(at, nose)| (deck.world(at), Some(deck.along(nose))));
        let beside = || (ship.position + ship.attitude * DVec3::NEG_X * BESIDE, None);
        let (at, nose) = berth.unwrap_or_else(beside);
        Some(Goal { place: at, velocity: deck.velocity_at(at), nose, ship: Some(deck.ship), lands: berth.is_some() })
    }

    /// Free place beside the runway of an airfield for a helicopter, the nearest to its middle.
    pub(super) fn helipad(&self, craft: &Helicopter, id: UnitId, airfield: &str) -> Option<DVec3> {
        let strip = self.terrain.strip(airfield)?;
        let room = *craft.spec.rotor.radius + ROOM;
        let aside = strip.half_width + 2.0 * room;
        let others: Vec<DVec3> = self.units.iter().filter(|u| u.alive() && u.id != id).flat_map(|u| [Some(u.position), u.orders.waiting].into_iter().flatten()).collect();
        let suits = |p: &DVec3| {
            let free = others.iter().all(|o| (*o - *p).with_y(0.0).length() > 2.5 * room);
            free && self.statics.near(flat(*p), room).is_empty() && self.terrain.trees_near(p.x, p.z, room).next().is_none()
        };
        let ways = (0..(strip.half_length / GRID) as usize).flat_map(|i| [i as f64 * GRID, i as f64 * -GRID]);
        ways.flat_map(|back| [aside, -aside].map(|right| strip.place(right, back))).find(suits)
    }

    /// Whether neither trees nor things of the map stand within a distance of a place.
    pub(super) fn is_open_ground(&self, p: DVec3, room: f64) -> bool {
        self.terrain.trees_near(p.x, p.z, room).all(|t| self.felled.get(t.id).is_some()) && self.statics.near(flat(p), room).is_empty()
    }

    /// Nearest place around another one where a helicopter can stand with room for its rotor.
    pub(super) fn landing_place(&self, craft: &Helicopter, around: DVec3) -> Option<DVec3> {
        let room = *craft.spec.rotor.radius + ROOM;
        let suits = |p: DVec3| {
            let clear = |angle: f64| {
                let rim = p + DVec3::new(angle.sin(), 0.0, angle.cos()) * room;
                self.terrain.ground(rim.x, rim.z)
            };
            let ground = self.terrain.ground(p.x, p.z);
            let level = (0..8).all(|i| (clear(i as f64 / 8.0 * TAU) - ground).abs() < 0.6 * SLOPE.tan() * room);
            ground > 0.5 && level && self.is_open_ground(p, room)
        };
        let rings = (0..=(FARTHEST / GRID) as usize).flat_map(|r| {
            let count = (r * 6).max(1);
            (0..count).map(move |i| (r as f64 * GRID, i as f64 / count as f64 * TAU))
        });
        let mut places = rings.map(|(way, angle)| around + DVec3::new(angle.sin(), 0.0, -angle.cos()) * way);
        places.find(|p| suits(*p)).map(|p| p.with_y(self.terrain.ground(p.x, p.z)))
    }
}
