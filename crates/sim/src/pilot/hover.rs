//! Automatic flight of helicopters: along a route low over the land, and down to a place near its end where they can stand.

use super::{Landing, Orders};
use crate::rotor::{Helicopter, SLOPE, State, Steer, Wish};
use crate::ship::{heading, wrap};
use crate::unit::{Unit, UnitId};
use crate::vehicle::block::flat;
use crate::world::World;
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
const CLOSE: f64 = 50.0;
/// Distance to the goal at which the descent begins.
const ABOVE: f64 = 2.5;
/// Farthest place from the end of a route at which a helicopter lands, distance between the places that are compared, and room beyond the rotor.
const FARTHEST: f64 = 240.0;
const GRID: f64 = 12.0;
const ROOM: f64 = 4.0;
/// Speed without a route, relative to the highest one.
pub(super) const USUAL: f64 = 0.8;

impl World {
    /// Flies a helicopter for one moment.
    pub(super) fn fly_helicopter(&mut self, id: UnitId) {
        let unit = self.get(id).unwrap();
        let mut orders = unit.orders.clone();
        let wish = self.decide_hover(unit,unit.hover().unwrap(), unit.kind.helicopter.as_ref().unwrap(), &mut orders);
        let unit = self.get_mut(id).unwrap();
        (unit.controls.wish, unit.orders) = (wish, orders);
    }

    fn decide_hover(&self, unit: &Unit, state: &State, craft: &Helicopter, orders: &mut Orders) -> Wish {
        // On the ground it waits for those who are to get in, and while somebody gets in or out.
        if state.on_ground && (self.time() < unit.halts || self.awaits(unit)) {
            return Wish { engines: false, ..Wish::HOVER };
        }
        // A human has handed it over for a landing at a place.
        let asked = if let Some(Landing::Place(p)) = unit.controls.landing.as_ref().filter(|_| unit.manned) { Some(*p) } else { None };
        let homeward = asked.is_none() && self.turns_home(unit, orders);
        let field = unit.orders.given.land.as_deref().filter(|_| asked.is_none());
        let route = orders.given.route.as_ref().filter(|_| asked.is_none()).and_then(|r| self.progress.mission.routes.get(r));
        if asked.is_none() && route.is_none() && !homeward {
            // Without a destination it stays where it is.
            return Wish { gear: state.on_ground, engines: !state.on_ground, ..Wish::HOVER };
        }
        let height = state.position.y - craft.stature(state.gear) - self.terrain.surface(state.position.x, state.position.z);
        let speed = route.map_or(USUAL * *craft.spec.max_speed, |r| r.speed.min(*craft.spec.max_speed));
        let reach = (speed * 1.5).max(30.0);
        let next = if homeward || asked.is_some() { None } else { self.next_point(orders, |p| p.distance(unit.position.with_y(0.0)) < reach) };
        let goal = next.or(asked).unwrap_or_else(|| {
            *orders.waiting.get_or_insert_with(|| {
                let (x, z) = route.map_or((unit.position.x, unit.position.z), |r| r.points.last().unwrap().xz());
                let place = field.and_then(|name| self.helipad(craft, unit.id, name)).or_else(|| self.landing_place(craft, DVec3::new(x, 0.0, z)));
                place.unwrap_or(DVec3::new(x, f64::INFINITY, z))
            })
        });
        let (offset, lands) = ((goal - state.position).with_y(0.0), next.is_none() && goal.y.is_finite());
        if state.on_ground && next.is_none() && offset.length() < FARTHEST {
            return Wish { engines: false, ..Wish::HOVER };
        }
        if height < LIFTED && (next.is_some() || offset.length() > CLOSE) {
            return Wish { climb: 1.0, ..Wish::HOVER };
        }
        if next.is_none() && offset.length() < CLOSE {
            let ahead = (state.attitude * DVec3::NEG_Z).with_y(0.0).normalize_or(DVec3::NEG_Z);
            let wanted = (offset * 0.4).clamp_length_max(8.0);
            let steer = Steer::Speed { ahead: wanted.dot(ahead) / *craft.spec.max_speed, aside: wanted.dot(ahead.cross(DVec3::Y)) / crate::rotor::ASIDE };
            let down = lands && offset.length() < ABOVE;
            let climb = if down { -1.0 } else { self.rise(state, craft, DVec3::ZERO, None).0 };
            return Wish { steer, climb, gear: lands, ..Wish::HOVER };
        }
        let direction = offset.normalize_or(DVec3::NEG_Z);
        let off = wrap(heading(direction) - heading(state.attitude * DVec3::NEG_Z));
        let mut v = speed * (1.0 - off.abs() / 0.8).max(0.0);
        if next.is_none() {
            v = v.min((2.0 * BRAKING * (offset.length() - CLOSE / 2.0).max(0.0)).sqrt());
        }
        let (climb, fastest) = self.rise(state, craft, direction * speed, route.and_then(|r| r.altitude).map(|a| *a));
        Wish { steer: Steer::Speed { ahead: v.min(fastest) / *craft.spec.max_speed, aside: 0.0 }, climb, turn: (1.5 * off / *craft.spec.turn_rate).clamp(-1.0, 1.0), gear: false, engines: true }
    }

    /// Share of the climb that leads over the land and the things along a velocity, up to an altitude if one is given, and the speed at which the climb keeps up with them.
    fn rise(&self, state: &State, craft: &Helicopter, velocity: DVec3, altitude: Option<f64>) -> (f64, f64) {
        let (from, along) = (state.position, velocity.normalize_or_zero());
        let floor = |p: DVec3| (self.terrain.surface(p.x, p.z) + CLEARANCE).max(self.statics.roof(p.x, p.z) + ROOF_CLEARANCE);
        let reach = (velocity.length() * FORESIGHT).max(NEAREST);
        let places = (0..=(reach / STRIDE) as usize).map(|i| i as f64 * STRIDE);
        let (mut highest, mut fastest) = (floor(from), f64::INFINITY);
        for way in places {
            let top = floor(from + along * way);
            // What lies farther away may still be reached by a climb on the way.
            highest = highest.max(top - way * 0.1);
            // The way slows down only for what would come close, because the rest is climbed over in passing.
            let missing = top - from.y - 0.5 * ROOF_CLEARANCE;
            if missing > 0.0 {
                fastest = fastest.min((way - STRIDE).max(0.0) * *craft.spec.climb_rate / (1.2 * missing));
            }
        }
        let wanted = highest.max(altitude.unwrap_or(f64::NEG_INFINITY));
        ((0.5 * (wanted - from.y) / *craft.spec.climb_rate).clamp(-0.6, 1.0), fastest)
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
            ground > 0.5 && level && self.terrain.trees_near(p.x, p.z, room).all(|t| self.felled.get(t.id).is_some()) && self.statics.near(flat(p), room).is_empty()
        };
        let rings = (0..=(FARTHEST / GRID) as usize).flat_map(|r| {
            let count = (r * 6).max(1);
            (0..count).map(move |i| (r as f64 * GRID, i as f64 / count as f64 * TAU))
        });
        let mut places = rings.map(|(way, angle)| around + DVec3::new(angle.sin(), 0.0, -angle.cos()) * way);
        places.find(|p| suits(*p)).map(|p| p.with_y(self.terrain.ground(p.x, p.z)))
    }
}
