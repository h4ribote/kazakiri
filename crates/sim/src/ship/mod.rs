//! Motion of ships, and what stops them: shallow water, piers and other things on the coast, and other ships. Submarines, landings on beaches and hovercraft have files of their own.

pub(crate) mod beach;
mod captain;
mod chase;
mod cushion;
mod dive;
mod dodge;
mod flood;
mod hunter;
mod stalker;

pub use beach::{Flaw, GENTLY, Landfall};
pub(crate) use chase::{Chase, room};
pub(crate) use cushion::rides;
pub use dive::{Dive, Stage};
pub(crate) use dodge::Dodge;
pub use flood::{Compartment, Flood};

use crate::air::GRAVITY;
use crate::damage::first;
use crate::event::Drive;
use crate::flight::STEP;
use crate::mines::berth;
use crate::picture::Contact;
use crate::statics::Statics;
use crate::unit::{MotionState, Unit, UnitId};
use crate::vehicle::block::{Block, flat};
use crate::world::World;
use cushion::{Bed, Ride};
use dive::heights;
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::prop::Obstacle;
use kazakiri_data::unit::motion::Ship;
use kazakiri_data::unit::{Class, Motion};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::ThingId;
use kazakiri_terrain::line::distance_to_segment;
use kazakiri_terrain::noise::smooth;
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

/// Water that must remain below the keel.
const CLEARANCE: f64 = 3.0;
/// Share of the usual distances to shallow water that a ship keeps where there is no room for more.
const CLOSE: f64 = 0.4;
/// Space that a ship keeps beside things and buildings, in beams, and the share of a smaller present distance that it keeps.
const BERTH: f64 = 1.5;
const NARROWER: f64 = 0.8;
/// Steps between two looks at the water ahead.
const LOOKOUT: u64 = 120;
/// Travel of the rudder from the middle to the stop per second.
const RUDDER_RATE: f64 = 0.15;
/// Time in which rudder and hull go from a straight course into the sharpest turn, as an automatic pilot expects it.
const SWINGING: f64 = 15.0;
/// Rudder that an automatic pilot sets for every radian to the ordered course, and that it takes back for the present turn as a share of the sharpest one.
const EASING: [f64; 2] = [2.0, 0.4];
/// Share of the speed that is lost with full rudder.
const TURN_LOSS: f64 = 0.25;
/// Largest list and trim of a sinking wreck.
const WRECK_LIST: f64 = 0.7;
const WRECK_TRIM: f64 = 0.22;
/// Highest speed astern as a share of that ahead.
const ASTERN: f64 = 1.0 / 3.0;
/// Speed with which a ship has got off the ground.
const AFLOAT: f64 = 0.3;
/// Time in which the bow slides up onto a beach.
const PERCHING: f64 = 3.0;
/// Change of the speed within a moment that hurts nobody.
const GENTLE: f64 = 0.5;
/// Changes of the speed that destroy an undamaged ship: on the ground, and against the hull of another ship.
const GROUND_LIMIT: f64 = 25.0;
const HULL_LIMIT: f64 = 12.0;
/// Health of things that a ship runs over, such as boats and buoys, for every metre of its length.
const CRUSHED: f64 = 0.4;
/// Height of a hull above the water.
const FREEBOARD: f64 = 4.0;
/// Water between two ships, one above the other, from which the lookout leaves them alone, and draft that it assumes for ships that it does not belong to.
const SEPARATION: f64 = 5.0;
const STRANGE_DRAFT: f64 = 12.0;
/// Friction between hulls as a share of the force that presses them together.
const FRICTION: f64 = 0.3;
/// Time in which the water takes most of the speed that a ship has got across its own way.
const DRIFTING: f64 = 4.0;
/// Way by which two overlapping hulls are pushed apart within a step at most.
const PARTING: f64 = 0.3;
/// Time over which an automatic pilot foresees collisions.
const FORESIGHT: f64 = 120.0;
/// Longest way that an automatic pilot goes astern from a shoal, in turning radii.
const LONGEST_RETREAT: f64 = 4.0;
/// Turn toward the wanted course that makes it worth to go astern once more.
const GAIN: f64 = 0.3;
/// Speed with which a ship approaches a point that has hardly any room around it.
const CREEPING: f64 = 1.5;
/// Turn away from a ship on a collision course.
const DODGE: f64 = 0.6;

#[derive(Clone, Debug, Default)]
pub struct ShipState {
    /// Speed as a share of the highest speed.
    pub throttle: f64,
    /// Rudder from -1 to 1, positive to the right.
    pub helm: f64,
    /// Ordered heading, clockwise from north, and ordered speed of the automatic pilot.
    pub course: f64,
    pub order: f64,
    /// Distance of the next point of the route to which the ship is on its way, infinite without one.
    goal: f64,
    /// Course and speed that replace them under attack.
    pub(crate) defensive: Option<(f64, f64)>,
    pub heading: f64,
    /// Speed along the heading, negative astern.
    pub speed: f64,
    /// The ship has run aground and has not got off yet.
    pub aground: bool,
    /// Speed of turning to the right.
    turn: f64,
    /// Velocity in addition to the own way, after a collision.
    drift: DVec3,
    /// Way that the automatic pilot still goes astern to get away from a shoal.
    retreat: f64,
    /// Rudder and speed astern on that way.
    backing: (f64, f64),
    /// Where it has begun to go astern.
    trapped: Option<Trap>,
    /// Lean to the left and rise of the bow.
    heel: f64,
    trim: f64,
    /// Heading and speed that keep clear of land.
    clear: (f64, f64),
    /// Which way a wreck lists and trims, from -1 to 1 each.
    pub(crate) list: [f64; 2],
    /// Depth of a submarine.
    pub dive: Option<Dive>,
    /// Water in the hull, if the ship can flood.
    pub(crate) flood: Option<Flood>,
    /// The ship lies on a beach onto which it has run on purpose, and how far its bow has slid up there, from 0 to 1.
    pub beached: bool,
    perched: f64,
    /// Course and speed of a captain who lands, during which the lookout rests. The speed is negative astern.
    landing: Option<(f64, f64)>,
    /// Cushion of a hovercraft.
    ride: Option<Ride>,
}

/// Place in front of land without a free course, the course that was wanted there, and the angle between it and the bow.
#[derive(Clone, Copy, Debug)]
struct Trap {
    at: DVec3,
    wanted: f64,
    off: f64,
}

/// Angle between -PI and PI.
pub fn wrap(angle: f64) -> f64 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// Heading of a direction, clockwise from north.
pub fn heading(direction: DVec3) -> f64 {
    direction.x.atan2(-direction.z)
}

/// Horizontal direction of a heading.
pub fn along(heading: f64) -> DVec3 {
    DVec3::new(heading.sin(), 0.0, -heading.cos())
}

/// Depth of water that a ship needs.
pub fn depth(spec: &Ship) -> f64 {
    spec.draft + CLEARANCE
}

/// Time constant with which the speed follows the engines.
fn inertia(spec: &Ship) -> f64 {
    spec.response / std::f64::consts::LN_10
}

/// Time in which the hull follows the rudder at a speed.
fn turning_lag(spec: &Ship, speed: f64) -> f64 {
    (spec.length / (2.0 * speed.abs().max(1.0))).clamp(2.0, 15.0)
}

/// Way over which a ship looks for shallow water ahead: enough to stop or to turn away.
fn look_ahead(spec: &Ship, speed: f64) -> f64 {
    3.0 * spec.turning_radius + 1.5 * speed * inertia(spec) + *spec.length
}

/// Highest speed from which a ship can stop within a free way.
fn stopping(spec: &Ship, free: f64) -> f64 {
    (free - spec.length * 1.5) / (1.3 * inertia(spec))
}

/// Points on the outline of the hull relative to its middle: to the right and toward the bow.
fn outline(spec: &Ship) -> [(f64, f64); 8] {
    let (side, end) = (spec.beam / 2.0, spec.length / 2.0);
    [(0.0, end), (side, end / 2.0), (-side, end / 2.0), (side, 0.0), (-side, 0.0), (side, -end / 2.0), (-side, -end / 2.0), (0.0, -end)]
}

/// Point of a hull in the world, given to the right and ahead of its middle.
fn hull_point((at, heading): (DVec3, f64), (right, ahead): (f64, f64)) -> DVec3 {
    let bow = along(heading);
    at + bow * ahead + DVec3::new(-bow.z, 0.0, bow.x) * right
}

/// Height of the ground below a point of a hull.
fn below(terrain: &Terrain, hull: (DVec3, f64), point: (f64, f64)) -> f64 {
    let p = hull_point(hull, point);
    terrain.ground(p.x, p.z)
}

/// Finds the parts of the hull, whose keel lies at a depth, that a move leads onto ground, or farther up on it. Returns how far ahead of the middle the last one of them lies.
fn strands(terrain: &Terrain, spec: &Ship, keel: f64, from: (DVec3, f64), to: (DVec3, f64)) -> Option<f64> {
    let touching = beach::sole(spec).filter(|(point, raised)| {
        let (p, keel) = (hull_point(to, *point), keel - raised);
        if terrain.ceiling(p.x, p.z) <= -keel {
            return false;
        }
        let after = terrain.ground(p.x, p.z);
        after > -keel && after > below(terrain, from, *point)
    });
    touching.map(|((_, ahead), _)| ahead).min_by(f64::total_cmp)
}

/// Outline of a hull at a depth, at a place with a heading.
fn hull(spec: &Ship, sunk: f64, (at, heading): (DVec3, f64)) -> Block {
    Block { center: flat(at), ahead: flat(along(heading)), half: DVec2::new(*spec.beam, *spec.length) / 2.0, height: heights(spec, sunk) }
}

/// Everything besides other ships that a ship can run into.
#[derive(Clone, Copy)]
struct Waters<'a> {
    terrain: &'a Terrain,
    statics: &'a Statics,
    /// Buildings that are units, such as piers.
    buildings: &'a [Block],
    /// Known mines that the ship would set off, which only its captain minds.
    mines: &'a [DVec2],
}

impl Waters<'_> {
    /// Whether a move leads a hull at a depth into something that stops it, or farther into it. Lighter things that it touches are added to the list.
    fn strikes(&self, spec: &Ship, sunk: f64, from: (DVec3, f64), to: (DVec3, f64), crushed: &mut Vec<ThingId>) -> bool {
        let (before, after) = (hull(spec, sunk, from), hull(spec, sunk, to));
        let depth = |hull: &Block, boxes: &[Block]| boxes.iter().filter_map(|b| hull.touch(b)).map(|t| t.depth).fold(0.0, f64::max);
        let mut stopped = self.buildings.iter().map(std::slice::from_ref).any(|b| depth(&after, b) > depth(&before, b));
        for thing in self.statics.near(after.center, after.reach()) {
            let Some(prop) = self.statics.prop(thing).filter(|p| p.vehicles != Obstacle::Yields) else { continue };
            let bodies = self.statics.bodies(thing);
            let now = depth(&after, bodies);
            if now > 0.0 && prop.health <= CRUSHED * *spec.length {
                crushed.push(thing);
            } else if now > depth(&before, bodies) {
                stopped = true;
            }
        }
        stopped
    }

    /// Whether a move of the middle of a ship leads closer to a known mine than a distance. From one that is closer already it only has to lead away.
    fn mined(&self, from: DVec3, to: DVec3, space: f64) -> bool {
        let (a, b) = (flat(from), flat(to));
        self.mines.iter().any(|m| distance_to_segment(*m, a, b).0 < space.min(a.distance(*m) - 1e-6))
    }

    /// Whether something stands closer to a hull than a distance. Something that is closer now may stay almost as close.
    fn bar(&self, spec: &Ship, now: &Block, hull: &Block, space: f64) -> bool {
        let close = |b: &Block| {
            let level = b.height[0] < hull.height[1] && hull.height[0] < b.height[1];
            let near = level && b.center.distance_squared(hull.center) < (b.reach() + hull.reach() + space).powi(2);
            near && hull.gap(b) < space.min({
                let gap = now.gap(b);
                if gap > 0.0 { NARROWER * gap } else { gap }
            })
        };
        let stops = |t: &ThingId| self.statics.prop(*t).is_some_and(|p| p.vehicles != Obstacle::Yields && p.health > CRUSHED * *spec.length);
        self.buildings.iter().any(close) || self.statics.near(hull.center, hull.reach() + space).iter().filter(|t| stops(t)).any(|t| self.statics.bodies(*t).iter().any(close))
    }
}

/// Another ship as the lookout sees it.
struct Neighbor {
    id: UnitId,
    at: DVec3,
    velocity: DVec3,
    length: f64,
}

impl ShipState {
    /// Ship under way with a heading and a speed. A submarine lies at a depth and stays there, and knows the depth of the layer in the water.
    pub fn new(heading: f64, speed: f64, sunk: f64, layer: Option<f64>, spec: &Ship) -> ShipState {
        let dive = spec.dive.as_ref().map(|_| Dive::new(sunk, layer));
        let state = ShipState { course: heading, order: speed, goal: f64::INFINITY, heading, speed, clear: (heading, speed), dive, flood: spec.flooding.as_ref().map(Flood::new), ..ShipState::default() };
        ShipState { throttle: speed / state.fastest(spec), ..state }
    }

    /// Rate of the turn to the right in radians per second.
    pub fn turning(&self) -> f64 {
        self.turn
    }

    /// Orders the automatic pilot to stay on the present course and speed.
    pub(crate) fn keep_course(&mut self) {
        (self.course, self.order, self.defensive, self.landing) = (self.heading, self.speed.max(0.0), None, None);
        self.clear = (self.course, self.order);
    }

    /// Position of the engine lever that holds the present speed.
    pub(crate) fn lever(&self, spec: &Ship) -> f64 {
        let share = self.speed / self.fastest(spec);
        if share < 0.0 { (share / ASTERN).max(-1.0) } else { share.min(1.0) }
    }

    /// Length of the way to a course that is free of shallow water, of known mines and of things that stop ships, up to a limit. The care is the share of the usual distances to the bottom and to the sides.
    fn free(&self, waters: Waters, spec: &Ship, from: DVec3, course: f64, limit: f64, care: f64) -> f64 {
        const STRIDE: f64 = 40.0;
        let expected = |way: f64| self.dive.as_ref().zip(spec.dive.as_ref()).map_or(0.0, |(d, dive)| d.expected(dive, self.speed, way));
        let now = hull(spec, self.sunk(), (from, self.heading));
        // A ship that begins to move from rest turns more widely.
        let sharpest = 1.0 / (spec.turning_radius * if self.retreat > 0.0 { 1.6 } else { 1.15 });
        let bend = wrap(course - self.heading);
        // The present turn goes on until rudder and hull have changed it.
        let mut curve = (self.turn / self.speed.abs().max(1.0)).clamp(-sharpest, sharpest);
        let change = sharpest * STRIDE / (self.speed.abs().max(1.0) * SWINGING);
        let (mut p, mut way, mut turned) = (from, 0.0, 0.0);
        while way < limit {
            way += STRIDE;
            // The rudder eases toward the end of a turn, as in `follow`.
            let helm = (EASING[0] / (1.0 + EASING[1]) * (bend - turned)).clamp(-1.0, 1.0);
            curve += (helm * sharpest - curve).clamp(-change, change);
            turned += curve * STRIDE;
            let ahead = along(self.heading + turned);
            if waters.mined(p, p + ahead * STRIDE, berth(spec, care)) {
                return way - STRIDE;
            }
            p += ahead * STRIDE;
            let side = DVec3::new(-ahead.z, 0.0, ahead.x) * (spec.beam * 2.0 * care);
            let sunk = expected(way);
            let shuts = match &spec.cushion {
                Some(_) => waters.shuts(spec, (p, self.heading + turned), *spec.beam * care),
                None => [p, p + side, p - side].iter().any(|q| waters.terrain.ground(q.x, q.z) > -(spec.draft + sunk + CLEARANCE * care)),
            };
            if shuts {
                return way - STRIDE;
            }
            // The hulls of small boats are extended, so that nothing remains unseen between two of them.
            let there = hull(spec, sunk, (p, self.heading + turned));
            let there = Block { half: there.half.max(DVec2::new(0.0, STRIDE / 2.0)), ..there };
            if waters.bar(spec, &now, &there, BERTH * *spec.beam * care) {
                return way - STRIDE;
            }
        }
        limit
    }

    /// Course and speed that keep clear of other ships. The ship that follows another one, or that has a crossing one to its right, gives way.
    fn give_way(&self, spec: &Ship, me: UnitId, from: DVec3, others: &[Neighbor]) -> (f64, f64) {
        let (ordered, speed_ordered) = self.defensive.unwrap_or((self.course, self.order));
        let (mut course, mut order) = (ordered, speed_ordered);
        let ahead = along(ordered);
        let right = DVec3::new(-ahead.z, 0.0, ahead.x);
        for o in others.iter().filter(|_| speed_ordered > 0.0) {
            let line = (o.at - from).with_y(0.0);
            let closing = ahead * speed_ordered - o.velocity;
            let safe = 0.75 * (spec.length + o.length);
            let when = (line.dot(closing) / closing.length_squared().max(1e-6)).clamp(0.0, FORESIGHT);
            if (line - closing * when).length() > safe || line.dot(closing) <= 0.0 {
                continue;
            }
            let (way, before) = (o.velocity.dot(ahead), line.dot(ahead));
            let speed = o.velocity.length();
            if speed > 1.0 && way > 0.5 * speed {
                // Of two ships side by side, the one that appeared later falls back.
                if before > *spec.beam || (before > -*spec.beam && me > o.id) {
                    let gap = line.length() - (spec.length + o.length) / 2.0;
                    order = order.min(way * (gap / safe).clamp(0.3, 1.0));
                }
            } else if speed < 1.0 || way < -0.5 * speed {
                // Ships that meet pass on the side on which there is more room, which is the same one for both.
                let side = if line.dot(right) > 0.1 * line.length() { -1.0 } else { 1.0 };
                course = ordered + side * DODGE;
            } else if line.dot(right) > 0.0 {
                course = ordered + DODGE;
                order = order.min(0.6 * speed_ordered);
            }
        }
        (course, order)
    }

    /// Finds the free course nearest to the ordered one, or slows down so that the ship can stop in front of the land. From there it goes astern until it has room for another course.
    fn look_out(&mut self, waters: Waters, spec: &Ship, me: UnitId, from: DVec3, others: &[Neighbor]) {
        let (wanted, order) = self.give_way(spec, me, from, others);
        let limit = look_ahead(spec, self.speed.max(order));
        // Staying on the side that was chosen before avoids swinging back and forth.
        let side = if wrap(self.clear.0 - wanted) < 0.0 { -1.0 } else { 1.0 };
        let mut best = (wanted, -1.0);
        // Next to a shoal, a course that passes it closely is better than none.
        for care in [1.0, CLOSE] {
            for i in 0..24 {
                for sign in if i == 0 { &[1.0][..] } else { &[1.0, -1.0][..] } {
                    let course = wanted + side * sign * i as f64 * PI / 24.0;
                    let free = self.free(waters, spec, from, course, limit, care);
                    // A ship goes to a point of its route even if there is no more room behind it, but only as fast as it can stop there.
                    let speed = if free >= limit { order } else { order.min(stopping(spec, free).max(CREEPING)) };
                    if free >= limit || i <= 2 && free >= self.goal {
                        (self.clear, self.retreat, self.trapped) = ((course, speed), 0.0, None);
                        return;
                    }
                    if free > best.1 {
                        best = (course, free);
                    }
                }
            }
        }
        let speed = stopping(spec, best.1);
        self.clear = (best.0, if speed < 0.3 { 0.0 } else { speed.min(order) });
        self.backing = self.astern(waters, spec, from, wanted);
        if self.backing.1 == 0.0 {
            self.retreat = 0.0;
        } else if self.retreat > 0.0 {
            return;
        }
        // Where the bow points no closer to the wanted course than at the last stop, the ship waits for another order.
        let off = wrap(wanted - self.heading).abs();
        self.trapped = self.trapped.filter(|t| t.at.distance(from) < 2.0 * LONGEST_RETREAT * spec.turning_radius && wrap(t.wanted - wanted).abs() < DODGE);
        if self.trapped.is_some_and(|t| off > t.off - GAIN) {
            self.clear.1 = 0.0;
        } else if self.clear.1 == 0.0 && order > 0.0 && self.speed.abs() < AFLOAT && self.backing.1 > 0.0 {
            (self.trapped, self.retreat) = (Some(Trap { at: from, wanted, off }), LONGEST_RETREAT * spec.turning_radius);
        }
    }

    /// Rudder and speed with which a ship can go astern and stop again without touching anything. Where there is room, the rudder swings the bow toward a course. The speed is zero without a way.
    fn astern(&self, waters: Waters, spec: &Ship, from: DVec3, course: f64) -> (f64, f64) {
        const STRIDE: f64 = 20.0;
        let (now, time, fastest, sunk) = ((from, self.heading), 1.3 * inertia(spec), ASTERN * *spec.max_speed, self.sunk());
        let way = |helm: f64| {
            let (mut at, mut heading, mut way) = (from, self.heading, 0.0);
            while way < fastest * time {
                heading -= helm * STRIDE / *spec.turning_radius;
                let next = at - along(heading) * STRIDE;
                if waters.mined(at, next, berth(spec, CLOSE)) {
                    break;
                }
                at = next;
                let ends = match &spec.cushion {
                    Some(cushion) => !cushion::passes(waters.terrain, spec, cushion, now, (at, heading)),
                    None => strands(waters.terrain, spec, spec.draft + sunk + CLEARANCE * CLOSE, now, (at, heading)).is_some(),
                };
                if ends || waters.bar(spec, &hull(spec, sunk, now), &hull(spec, sunk, (at, heading)), 0.0) {
                    break;
                }
                way += STRIDE;
            }
            way
        };
        // Astern, the rudder turns the ship the other way.
        let over = (-EASING[0] * wrap(course - self.heading)).clamp(-1.0, 1.0);
        let (turning, straight) = (way(over), way(0.0));
        let (helm, way) = if turning >= straight / 2.0 { (over, turning) } else { (0.0, straight) };
        let speed = (way / time).min(fastest);
        (helm, if speed < AFLOAT { 0.0 } else { speed })
    }

    /// Follows the course and speed that keep clear of land. After running aground, the ship goes astern until it has room to turn.
    fn follow(&mut self, spec: &Ship) {
        if let Some((course, order)) = self.landing {
            // Astern, the rudder turns the ship the other way.
            let wish = EASING[0] * wrap(course - self.heading) * if order < 0.0 { -1.0 } else { 1.0 } - EASING[1] * self.turn * spec.turning_radius / self.speed.abs().max(0.5);
            return self.steer(spec, wish.clamp(-1.0, 1.0), order);
        }
        if self.aground && self.retreat <= 0.0 {
            (self.retreat, self.backing) = (LONGEST_RETREAT * spec.turning_radius, (0.0, ASTERN * *spec.max_speed));
        }
        if self.retreat > 0.0 {
            self.retreat += self.speed.min(0.0) * STEP;
            return self.steer(spec, self.backing.0, -self.backing.1);
        }
        let (course, order) = self.clear;
        // Under attack, getting away matters more than the holes.
        let order = if self.defensive.is_none() { order.min(self.sparing(spec)) } else { order };
        let circle = spec.turning_radius / self.speed.max(0.5);
        let wish = (EASING[0] * wrap(course - self.heading) - EASING[1] * self.turn * circle).clamp(-1.0, 1.0);
        self.steer(spec, wish, order);
    }

    /// Follows the controls of a human.
    fn obey(&mut self, spec: &Ship, drive: &Drive) {
        let throttle = drive.throttle.clamp(-1.0, 1.0);
        self.steer(spec, drive.turn.clamp(-1.0, 1.0), throttle * self.fastest(spec) * if throttle < 0.0 { ASTERN } else { 1.0 });
    }

    /// Moves the rudder toward its ordered position, and lets engines and rudder act on the hull. A submarine on the ground breaks free first.
    fn steer(&mut self, spec: &Ship, rudder: f64, order: f64) {
        self.helm += (rudder - self.helm).clamp(-RUDDER_RATE * STEP, RUDDER_RATE * STEP);
        if self.dive.as_mut().is_some_and(|d| d.held(order)) {
            (self.speed, self.turn, self.throttle, self.drift) = (0.0, 0.0, 0.0, DVec3::ZERO);
            return;
        }
        // Without a full cushion a hovercraft stands.
        if self.ride.as_mut().is_some_and(|r| !r.carries(order)) {
            self.accelerate(0.0, spec);
            (self.turn, self.speed) = (0.0, if self.speed.abs() < AFLOAT { 0.0 } else { self.speed });
            return;
        }
        let lost = 1.0 - TURN_LOSS * self.helm * self.helm;
        self.accelerate(order.min(self.fastest(spec) * self.dragged(spec)) * lost, spec);
        self.turn += (self.helm * self.speed / spec.turning_radius - self.turn) * STEP / turning_lag(spec, self.speed);
    }

    fn accelerate(&mut self, wish: f64, spec: &Ship) {
        let change = (wish - self.speed) / inertia(spec);
        self.speed += change * STEP;
        self.throttle = self.speed / self.fastest(spec);
        // Ships lean out of a turn, and the bow rises with the acceleration.
        self.heel += (1.2 * self.speed * self.turn / GRAVITY - self.heel) * STEP / 3.0;
        self.trim += (0.5 * change / GRAVITY - self.trim) * STEP / 3.0;
    }
}

impl World {
    /// Moves ships by one step, including those that sink.
    pub(crate) fn move_ships(&mut self) {
        let now = self.time();
        let due = |unit: &Unit| unit.alive() && !unit.manned && matches!(&unit.motion, MotionState::Ship(s) if s.landing.is_none()) && (self.steps + unit.id.0 as u64 * 7).is_multiple_of(LOOKOUT);
        let watched = |u: &Unit| if let Motion::Ship(spec) = &u.kind.def.motion { 1.5 * look_ahead(spec, *spec.max_speed) } else { 0.0 };
        let lookouts: Vec<Option<(Vec<Neighbor>, Vec<DVec2>)>> = self.units.iter().map(|u| due(u).then(|| (self.neighbors(u), self.mines_around(u, watched(u))))).collect();
        let (mut stranded, mut sinking) = (vec![], vec![]);
        let mut crushed: BTreeMap<ThingId, f64> = BTreeMap::new();
        let afloat = self.units.iter().any(|u| matches!(u.motion, MotionState::Ship(_)));
        let buildings: Vec<Block> = self.units.iter().filter(|u| afloat && matches!(u.motion, MotionState::Fixed)).filter_map(Block::of).collect();
        // On land a hovercraft also meets vehicles, parked aircraft and other hovercraft.
        let hovers = self.units.iter().any(|u| u.hovers().is_some());
        let ashore: Vec<(UnitId, Block)> = self.units.iter().filter(|_| hovers).filter_map(|u| Some((u.id, Block::of(u)?))).collect();
        for (unit, watch) in self.units.iter_mut().zip(lookouts) {
            let (MotionState::Ship(state), Motion::Ship(spec)) = (&mut unit.motion, &unit.kind.def.motion) else { continue };
            let around: Vec<Block> = ashore.iter().filter(|(id, b)| spec.cushion.is_some() && *id != unit.id && b.center.distance(flat(unit.position)) < b.reach() + look_ahead(spec, state.speed.abs())).map(|(_, b)| *b).collect();
            let mines = watch.as_ref().map_or(&[][..], |(_, mines)| mines);
            let waters = Waters { terrain: &self.terrain, statics: &self.statics, buildings: if spec.cushion.is_some() { &around } else { &buildings }, mines };
            let (mut heel, mut trim) = (0.0, 0.0);
            let weight = state.burden(spec);
            if let (Some(dive), Some(depths)) = (&mut state.dive, &spec.dive)
                && unit.destroyed.is_none()
            {
                if self.steps.is_multiple_of(dive::SOUNDING) {
                    dive.sound(&self.terrain, spec, depths, (unit.position, state.heading), (state.speed, state.turn));
                }
                dive.step(depths, state.speed, weight);
                trim = dive.trim(state.speed);
                if dive.is_crushed(depths) {
                    sinking.push(unit.id);
                }
            }
            let burden = state.leak(spec, unit.destroyed.is_some());
            if burden.sinks {
                sinking.push(unit.id);
            }
            if let Some(cushion) = &spec.cushion {
                let bed = Bed::under(&self.terrain, spec, (unit.position, state.heading));
                let ride = state.ride.get_or_insert_with(|| Ride::new(cushion, bed));
                ride.follow(bed, state.speed);
                ride.ramp = unit.kind.def.holds().any(|(i, ..)| unit.equipment[i].on);
                (heel, trim) = ride.lean();
            }
            let mut sunk = state.sunk();
            match unit.destroyed {
                None if unit.manned => {
                    state.hand_over();
                    state.retreat = 0.0;
                    state.obey(spec, &unit.drive);
                }
                None => {
                    if let Some((others, _)) = &watch {
                        state.look_out(waters, spec, unit.id, unit.position, others);
                    }
                    state.save(spec);
                    state.follow(spec);
                }
                Some(since) => {
                    state.accelerate(0.0, spec);
                    state.turn -= state.turn * STEP / 10.0;
                    let k = ((now - since) / spec.sinks_in).min(1.0);
                    heel = state.list[0] * WRECK_LIST * smooth(k * 1.4);
                    trim = state.list[1] * WRECK_TRIM * smooth(k);
                    // The end that comes up last is below the surface when the time is over.
                    let bottom = outline(spec).into_iter().map(|p| below(&self.terrain, (unit.position, state.heading), p)).fold(f64::MIN, f64::max);
                    sunk = (sunk + (spec.length / 2.0 * WRECK_TRIM + 2.0 * spec.beam) * k * k).min((-bottom - *spec.draft).max(sunk));
                }
            }
            let before = unit.position;
            let heading = wrap(state.heading + state.turn * STEP);
            state.drift -= state.drift * STEP / DRIFTING;
            if spec.cushion.is_some() {
                state.drift += cushion::slide(state.heading, heading, state.speed);
            }
            let after = before + (along(heading) * state.speed + state.drift) * STEP;
            let (old, new) = ((before, state.heading), (after, heading));
            let mut touched = vec![];
            let struck = old != new && waters.strikes(spec, sunk, old, new, &mut touched);
            crushed.extend(touched.into_iter().map(|t| (t, state.heading)));
            // A hovercraft never touches the ground, but slopes, steps and trees stop it.
            let touched = match (&spec.cushion, &state.ride) {
                (Some(cushion), Some(ride)) if old != new => (!cushion::passes(&self.terrain, spec, cushion, old, new) || cushion::meets_trees(&self.terrain, &self.felled, spec, ride.height(), old, new)).then_some(0.0),
                (Some(_), _) => None,
                _ => strands(&self.terrain, spec, *spec.draft + sunk, old, new),
            };
            if struck || touched.is_some() {
                let impact = (after - before).length() / STEP;
                let lands = !struck && unit.destroyed.is_none() && touched.is_some_and(|ahead| beach::is_landing(spec, ahead, state.speed));
                if impact > GENTLE && unit.destroyed.is_none() && !lands {
                    // The end that goes ahead meets the ground.
                    let end = if state.speed < 0.0 { unit.kind.hull.high.z } else { unit.kind.hull.low.z };
                    stranded.push((unit.id, DVec3::new(0.0, unit.kind.hull.low.y, end), (impact / GROUND_LIMIT).powi(2)));
                }
                // A ship that lies on a beach stays there when something touches it gently, such as its own cargo before the ramp.
                let rests = lands || state.beached && impact <= GENTLE;
                // An automatic pilot that finds no way out astern tries it ahead again.
                state.aground = !rests && (state.retreat <= 0.0 || state.speed >= 0.0);
                state.beached = rests || state.beached && !state.aground;
                (state.speed, state.turn, state.drift, state.retreat) = (0.0, 0.0, DVec3::ZERO, 0.0);
            } else {
                (unit.position, state.heading) = (after, heading);
                state.aground &= state.speed.abs() < AFLOAT;
                state.beached &= state.speed.abs() < AFLOAT;
            }
            state.perched = (state.perched + if state.beached { STEP } else { -STEP } / PERCHING).clamp(0.0, 1.0);
            trim += beach::trim(spec) * smooth(state.perched);
            unit.position.y = unit.kind.center.y - sunk - burden.deeper;
            unit.velocity = (unit.position - before) / STEP;
            unit.attitude = DQuat::from_rotation_y(-state.heading) * DQuat::from_rotation_x(state.trim + trim + burden.trim) * DQuat::from_rotation_z(state.heel + heel + burden.heel);
        }
        for (thing, push) in crushed {
            self.statics.raze(thing, Some(push));
        }
        for (id, at, share) in stranded {
            self.hurt(id, share * self.get(id).unwrap().kind.def.health, None, None);
            self.breach(id, at, share, None);
        }
        for id in sinking {
            if self.get(id).is_some_and(|u| u.alive()) {
                self.destroy(id, self.holed(id));
            }
        }
        self.part_ships();
    }

    /// Ships that the lookout of a ship watches: those of its side, and the others that it knows of. Ships pass above or below a submarine that is and stays deep enough.
    fn neighbors(&self, unit: &Unit) -> Vec<Neighbor> {
        let length = |u: &Unit| if let Motion::Ship(spec) = &u.kind.def.motion { Some(*spec.length) } else { None };
        let own = length(unit).unwrap_or(0.0);
        let layer = span(unit).unwrap_or([0.0; 2]);
        let meets = |other: [f64; 2]| layer[0] - other[1] < SEPARATION && other[0] - layer[1] < SEPARATION;
        let friends = self.units.iter().filter(|u| u.id != unit.id && u.alive() && u.side == unit.side && span(u).is_some_and(meets));
        let friends = friends.filter_map(|u| Some(Neighbor { id: u.id, at: u.position, velocity: u.velocity, length: length(u)? }));
        // Without an echo nobody knows the depth of a boat, which then counts as being on the surface.
        let height = |c: &Contact| if c.under && c.position.y < -STRANGE_DRAFT { [c.position.y - STRANGE_DRAFT, c.position.y + STRANGE_DRAFT] } else { [-STRANGE_DRAFT, FREEBOARD] };
        let others = self.known(unit.id).iter().filter(|c| matches!(c.class, Class::Ship | Class::Submarine) && meets(height(c)));
        friends.chain(others.map(|c| Neighbor { id: c.unit, at: c.at(self.time()), velocity: c.velocity_at(self.time()), length: own })).collect()
    }

    /// Pushes ships apart whose hulls overlap, and lets the impact change their speeds and damage them.
    fn part_ships(&mut self) {
        let afloat: Vec<usize> = (0..self.units.len()).filter(|i| self.units[*i].alive() && matches!(self.units[*i].motion, MotionState::Ship(_))).collect();
        let mut impacts = vec![];
        for (n, i) in afloat.iter().enumerate() {
            for j in &afloat[n + 1..] {
                let [a, b] = self.units.get_disjoint_mut([*i, *j]).expect("both ships exist and differ");
                let Some((normal, overlap)) = overlap(a, b) else { continue };
                // Each ship yields in proportion to the weight of the other one.
                let (yields_a, yields_b) = (weight(b) / (weight(a) + weight(b)), weight(a) / (weight(a) + weight(b)));
                let apart = normal * overlap.min(PARTING);
                a.position -= apart * yields_a;
                b.position += apart * yields_b;
                let meeting = (a.velocity - b.velocity).with_y(0.0);
                let closing = meeting.dot(normal);
                if closing <= 0.0 {
                    continue;
                }
                let rubbing = (meeting - normal * closing).clamp_length_max(FRICTION * closing);
                let change = normal * closing + rubbing;
                shove(a, -change * yields_a);
                shove(b, change * yields_b);
                if closing > GENTLE {
                    let share = |yields: f64| (closing * yields / HULL_LIMIT).powi(2);
                    impacts.push((a.id, b.id, share(yields_a)));
                    impacts.push((b.id, a.id, share(yields_b)));
                }
            }
        }
        for (id, by, share) in impacts {
            let (unit, other) = (self.get(id).unwrap(), self.get(by).unwrap());
            // The hull is torn where it comes closest to the middle of the other one.
            let at = unit.local(other.position).with_y(unit.kind.hull.low.y);
            self.hurt(id, share * unit.kind.def.health, Some(by), None);
            self.breach(id, at, share, Some(by));
        }
    }

    /// Way in metres that a ship can still go along its present course until it runs aground, or `None` if the water is deep enough for as long as it takes to stop or turn.
    pub fn shoal(&self, unit: UnitId) -> Option<f64> {
        const STRIDE: f64 = 20.0;
        let unit = self.get(unit).filter(|u| u.alive())?;
        let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { return None };
        if state.beached || state.dive.as_ref().is_some_and(|d| d.bottomed) {
            return None;
        }
        if spec.cushion.is_some() {
            return self.landfall(unit.id).filter(|l| matches!(l.flaw, Some(Flaw::Steep | Flaw::Blocked))).map(|l| l.way);
        }
        let bow = along(state.heading);
        let side = DVec3::new(-bow.z, 0.0, bow.x) * (spec.beam / 2.0);
        let ahead = if state.speed < -AFLOAT { -bow } else { bow };
        let front = unit.position + ahead * (spec.length / 2.0);
        // A submarine climbs over the ground as far as its speed leaves it time.
        let climbed = |way: f64| state.dive.as_ref().zip(spec.dive.as_ref()).map_or(0.0, |(d, dive)| d.climbed(dive, state.speed, way));
        let shallow = |way: f64| {
            let p = front + ahead * way;
            let keel = *spec.draft + climbed(way);
            [p, p + side, p - side].iter().any(|q| self.terrain.ground(q.x, q.z) > -keel)
        };
        if shallow(0.0) {
            return Some(0.0);
        }
        let strides = (look_ahead(spec, state.speed.abs()) / STRIDE) as usize;
        let before = (0..strides).map(|i| i as f64 * STRIDE).find(|way| shallow(way + STRIDE))?;
        Some(before + first(STRIDE, |w| shallow(before + w)))
    }
}

/// Weight of a ship in proportion to the space that its hull takes.
fn weight(unit: &Unit) -> f64 {
    let Motion::Ship(spec) = &unit.kind.def.motion else { return 1.0 };
    spec.length * *spec.beam * *spec.draft
}

/// Changes the velocity of a ship. What does not lie along its course becomes drift.
fn shove(unit: &mut Unit, change: DVec3) {
    let MotionState::Ship(state) = &mut unit.motion else { return };
    let bow = along(state.heading);
    let ahead = change.dot(bow);
    state.speed += ahead;
    state.drift += change - bow * ahead;
    unit.velocity += change;
}

/// Lowest and highest point of a ship between its present and its ordered depth.
fn span(unit: &Unit) -> Option<[f64; 2]> {
    let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { return None };
    let ordered = state.dive.as_ref().zip(spec.dive.as_ref()).map_or(0.0, |(d, dive)| d.wanted().min(*dive.limit));
    Some([heights(spec, state.sunk().max(ordered))[0], heights(spec, state.sunk().min(ordered))[1]])
}

/// Overlap of two hulls at the same height seen from above: the direction from the first to the second in which the way apart is shortest, and that way.
fn overlap(a: &Unit, b: &Unit) -> Option<(DVec3, f64)> {
    let height = |u: &Unit| if let (MotionState::Ship(state), Motion::Ship(spec)) = (&u.motion, &u.kind.def.motion) { Some(heights(spec, state.sunk())) } else { None };
    let (upright_a, upright_b) = (height(a)?, height(b)?);
    if upright_a[0] >= upright_b[1] || upright_b[0] >= upright_a[1] {
        return None;
    }
    let shape = |u: &Unit| {
        let (MotionState::Ship(state), Motion::Ship(spec)) = (&u.motion, &u.kind.def.motion) else { return None };
        let bow = along(state.heading);
        Some(([bow, DVec3::new(-bow.z, 0.0, bow.x)], [spec.length / 2.0, spec.beam / 2.0]))
    };
    let ((axes_a, half_a), (axes_b, half_b)) = (shape(a)?, shape(b)?);
    let line = (b.position - a.position).with_y(0.0);
    if line.length() > half_a[0].hypot(half_a[1]) + half_b[0].hypot(half_b[1]) {
        return None;
    }
    let reach = |axes: &[DVec3; 2], half: &[f64; 2], along: DVec3| axes.iter().zip(half).map(|(axis, half)| axis.dot(along).abs() * half).sum::<f64>();
    let mut best: Option<(DVec3, f64)> = None;
    for axis in axes_a.iter().chain(&axes_b) {
        let way = line.dot(*axis);
        let depth = reach(&axes_a, &half_a, *axis) + reach(&axes_b, &half_b, *axis) - way.abs();
        if depth <= 0.0 {
            return None;
        }
        if best.is_none_or(|(_, least)| depth < least) {
            best = Some((*axis * if way < 0.0 { -1.0 } else { 1.0 }, depth));
        }
    }
    best
}
