//! What automatic vehicles do instead of following a route or closing in on a target: they work at firing positions, one after the other.

use super::block::{Block, flat};
use super::driver::Driver;
use super::steepness;
use crate::pilot::Orders;
use crate::unit::{MotionState, Unit};
use crate::world::World;
use glam::DVec2;
use kazakiri_data::unit::Component;
use kazakiri_data::unit::motion::Vehicle;

/// Steepest ground on which a vehicle without a setup works, in radians.
const STEEPEST: f64 = 0.14;
/// Distance between two places that are examined.
const GRID: f64 = 40.0;
/// Free distance around the middle of a vehicle, as a multiple of its length.
const ROOM: f64 = 1.5;
/// Distance between the positions of two vehicles of a side, and between two that the same vehicle takes one after the other.
const SHARED: f64 = 60.0;
const MOVED: f64 = 300.0;
/// Distance from a position at which a vehicle that comes no nearer has reached it.
const REACHED: f64 = 30.0;
/// Time after which a vehicle that has found no position looks again.
const AGAIN: f64 = 20.0;

/// Firing positions of a vehicle.
#[derive(Clone, Debug, Default)]
pub(crate) struct Post {
    /// Index of the zone in the orders.
    zone: usize,
    /// Position that it goes to or has taken.
    place: Option<DVec2>,
    /// What the vehicle was like when it arrived there.
    taken: Option<Taken>,
    /// The position before.
    left: Option<DVec2>,
    /// Places that it could not reach.
    refused: Vec<DVec2>,
    /// Time before which it does not look for another one.
    rests: f64,
}

#[derive(Clone, Debug)]
struct Taken {
    time: f64,
    health: f64,
    /// What was left in each component.
    counts: Vec<u32>,
}

impl Taken {
    fn now(unit: &Unit, time: f64) -> Taken {
        Taken { time, health: unit.health, counts: unit.equipment.iter().map(|e| e.count).collect() }
    }
}

impl Post {
    /// Gives up a position that has been taken, so that the next zone comes.
    pub(super) fn leave(&mut self) {
        if self.taken.is_some() {
            *self = Post { zone: self.zone + 1, left: self.place, ..Post::default() };
        }
    }
}

/// Where a vehicle with such a duty belongs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Duty {
    Go(DVec2),
    Stay,
}

impl World {
    /// Duty of a vehicle whose orders name positions. It takes one, leaves it after enough shots, or when it is hurt or shelled, and goes on to the next one. An order to board comes first.
    pub(super) fn duty(&self, unit: &Unit, spec: &Vehicle, orders: &Orders, driver: &mut Driver) -> Option<Duty> {
        let zones = &orders.given.positions;
        if zones.is_empty() || orders.given.board.is_some() {
            return None;
        }
        let (now, at) = (self.time(), flat(unit.position));
        let has_arrived = driver.has_arrived();
        let post = &mut driver.post;
        if let Some(taken) = &post.taken {
            if !leaves(unit, taken) {
                return Some(Duty::Stay);
            }
            post.leave();
        } else if let Some(place) = post.place {
            if has_arrived != Some(place) {
                return Some(Duty::Go(place));
            }
            if at.distance(place) < REACHED {
                post.taken = Some(Taken::now(unit, now));
                return Some(Duty::Stay);
            }
            post.refused.push(place);
            post.place = None;
        }
        if now < post.rests {
            return Some(Duty::Stay);
        }
        // A vehicle that stands in the zone already begins where it is.
        let here = self.progress.mission.zones.get(&zones[post.zone % zones.len()]).is_some_and(|z| at.distance(DVec2::from(z.at.xz())) < *z.radius);
        if here && post.left.is_none() && post.refused.is_empty() && (unit.is_set_up() || self.has_room(unit, spec, at)) {
            (post.place, post.taken) = (Some(at), Some(Taken::now(unit, now)));
            return Some(Duty::Stay);
        }
        let found = (post.zone..post.zone + zones.len()).find_map(|zone| Some((zone, self.position(unit, spec, &zones[zone % zones.len()], post)?)));
        let Some((zone, place)) = found else {
            // Where everything is taken or refused, the vehicle stays and tries all places again later.
            (post.rests, post.left) = (now + AGAIN, None);
            post.refused.clear();
            return Some(Duty::Stay);
        };
        (post.zone, post.place) = (zone % zones.len(), Some(place));
        Some(Duty::Go(place))
    }

    /// Suitable place in a zone that is the nearest to its middle.
    fn position(&self, unit: &Unit, spec: &Vehicle, zone: &str, post: &Post) -> Option<DVec2> {
        let zone = self.progress.mission.zones.get(zone)?;
        let (middle, radius) = (DVec2::from(zone.at.xz()), *zone.radius);
        let count = (radius / GRID).floor() as i32;
        let mut offsets: Vec<DVec2> = (-count..=count).flat_map(|x| (-count..=count).map(move |y| DVec2::new(x as f64, y as f64) * GRID)).filter(|o| o.length() <= radius).collect();
        offsets.sort_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        let others: Vec<DVec2> = self.units.iter().filter(|u| u.id != unit.id && u.alive() && u.side == unit.side).filter_map(|u| u.orders.driver.post.place).collect();
        let far = |p: DVec2, from: &[DVec2], least: f64| from.iter().all(|o| o.distance(p) >= least);
        let suits = |p: &DVec2| far(*p, &others, SHARED) && far(*p, post.left.as_slice(), MOVED) && far(*p, &post.refused, GRID / 2.0) && self.has_room(unit, spec, *p);
        offsets.into_iter().map(|o| middle + o).find(suits)
    }

    /// Whether a vehicle can stand at a place and set up there: on level and dry ground beside the roads, away from trees, things and everything that does not drive away.
    fn has_room(&self, unit: &Unit, spec: &Vehicle, p: DVec2) -> bool {
        let room = ROOM * *spec.length;
        let steepest = unit.kind.def.setup.as_ref().map_or(STEEPEST, |s| *s.steepest);
        let near = |block: &Block| block.margin(p) < room;
        let stands = |u: &&Unit| u.id != unit.id && (matches!(u.motion, MotionState::Fixed) || !u.alive());
        self.terrain.ground(p.x, p.y) > 0.0
            && steepness(&self.terrain, spec, p.x, p.y) < steepest
            && self.terrain.layout().road_at(p, room).is_none()
            && self.terrain.trees_near(p.x, p.y, room).all(|t| self.felled.get(t.id).is_some())
            && !self.statics.near(p, room).into_iter().flat_map(|t| self.statics.obstacles(t)).any(near)
            && !self.units.iter().filter(stands).filter_map(Block::of).any(|b| near(&b))
    }
}

/// Whether the crew of a vehicle leaves its position: it has fired enough, it was hurt, or shells of others fall around it.
fn leaves(unit: &Unit, taken: &Taken) -> bool {
    let enough = |(i, before): (usize, &u32)| {
        let Component::Launcher(l) = &unit.kind.equipment[i].spec else { return false };
        l.moves_after.is_some_and(|shots| before.saturating_sub(unit.equipment[i].count) >= shots)
    };
    unit.health < taken.health || unit.shelled > taken.time || taken.counts.iter().enumerate().any(enough)
}
