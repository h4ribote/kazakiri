//! Landing on beaches: how a ship runs onto one on purpose, what it finds there, and how an automatic captain sets its cargo ashore.

use super::cushion::{self, Bed};
use super::{ASTERN, DRIFTING, EASING, RUDDER_RATE, ShipState, TURN_LOSS, Waters, along, hull, hull_point, inertia, look_ahead, outline, turning_lag, wrap};
use crate::cargo::{Space, exits_at, spot};
use crate::damage::first;
use crate::kind::Kind;
use crate::pilot::Orders;
use crate::unit::{MotionState, Unit, UnitId};
use crate::vehicle::block::{Block, ahead, flat, right_of};
use crate::vehicle::slope;
use crate::world::World;
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::mission::Beach;
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::Ship;
use kazakiri_terrain::Terrain;
use std::f64::consts::PI;

/// Highest speed at which a ship runs onto a beach without harm.
pub const GENTLY: f64 = 3.2;
/// Speed at which an automatic captain does it.
const LANDING: f64 = 2.6;
/// Share of the way straight on at which a ship gives up its approach if it does not lie on the line.
const LATEST: f64 = 0.55;
/// How many times farther than usual the rudder is laid on the way straight on.
const FIRM: f64 = 3.0;
/// Places along the front half of a keel that are looked at.
const PARTS: usize = 5;
/// Ways between two looks at the shore: over deep water, near the ground, and for a hovercraft.
const COARSE: f64 = 20.0;
const FINE: f64 = 0.5;
const HOVERED: f64 = 2.0;
/// Water below the draft from which the ground is still far.
const DEEP: f64 = 2.0;
/// Highest ground above the sea at the end of a ramp that still lies on it.
const RAMP: f64 = 1.0;
/// Way inland that the cargo has to be able to drive, the distance between two places on it, and the share of its steepest slope that it is trusted with there.
const INLAND: f64 = 60.0;
const PACES: f64 = 4.0;
const TRUSTED: f64 = 0.8;
/// Space beside a hull that nothing may stand in.
const BESIDE: f64 = 1.0;

/// Why a ship cannot set its cargo ashore at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flaw {
    /// The ground touches the rear half of the hull first.
    Stern,
    /// The cargo cannot wade through the water at the end of the ramp.
    Deep,
    /// The ground at the end of the ramp or behind it is too steep.
    Steep,
    /// Something stands in the way.
    Blocked,
}

/// What a ship meets that goes straight on toward a shore.
#[derive(Clone, Copy, Debug)]
pub struct Landfall {
    /// Way that is left until it lies there.
    pub way: f64,
    /// Depth of the water at the end of its ramp then, negative on dry land.
    pub depth: f64,
    pub flaw: Option<Flaw>,
}

/// Points of a hull that can touch the ground, each to the right of its middle and ahead of it, with the height of the keel there above the draft.
pub(super) fn sole(spec: &Ship) -> impl Iterator<Item = ((f64, f64), f64)> {
    let mut points = [((0.0, 0.0), 0.0); 3 + 2 * PARTS];
    let (side, end) = (spec.beam / 2.0, spec.length / 2.0);
    let count = match &spec.beaching {
        None => {
            outline(spec).into_iter().zip(&mut points).for_each(|(p, point)| *point = (p, 0.0));
            8
        }
        Some(b) => {
            let raised = *spec.draft - *b.draft + *b.ride;
            for i in 0..PARTS {
                let share = i as f64 / (PARTS - 1) as f64;
                let place = (end - *b.foot) * (1.0 - share);
                let wide = side * (0.4 + 0.6 * share);
                points[2 * i] = ((wide, place), raised * (1.0 - share));
                points[2 * i + 1] = ((-wide, place), raised * (1.0 - share));
            }
            let rear = [(side, -end / 2.0), (-side, -end / 2.0), (0.0, -end)];
            rear.into_iter().zip(&mut points[2 * PARTS..]).for_each(|(p, point)| *point = (p, 0.0));
            points.len()
        }
    };
    points.into_iter().take(count)
}

/// Whether a ship that stops on the ground at a speed has run onto a beach, given how far ahead of its middle the last part lies that touches.
pub(super) fn is_landing(spec: &Ship, touched: f64, speed: f64) -> bool {
    spec.beaching.is_some() && touched > -1e-6 && (0.0..=GENTLY).contains(&speed)
}

/// Rise of the bow of a ship that lies on a beach.
pub(super) fn trim(spec: &Ship) -> f64 {
    spec.beaching.as_ref().map_or(0.0, |b| (*b.ride / (spec.length / 2.0 - *b.foot)).atan())
}

/// Way before a beach on which a ship goes straight on.
pub(crate) fn run_up(spec: &Ship) -> f64 {
    2.0 * (*spec.turning_radius + *spec.length)
}

/// A shore for a ship with its cargo.
pub(crate) struct Shore<'a> {
    pub terrain: &'a Terrain,
    /// What stands in a box.
    pub space: &'a dyn Fn(&Block) -> Space,
    pub ship: &'a Kind,
    pub cargo: Vec<&'a Kind>,
}

impl Shore<'_> {
    /// What the ship meets on a straight way. A hovercraft ends at the end of the way if that is asked for, and else as soon as it is ashore with its whole hull.
    pub fn landfall(&self, from: DVec3, heading: f64, limit: f64, to_the_end: bool) -> Option<Landfall> {
        let Motion::Ship(spec) = &self.ship.def.motion else { return None };
        let place = |way: f64| (from + along(heading) * way, heading);
        let blocked = |way: f64| {
            let height = if spec.cushion.is_some() { Bed::under(self.terrain, spec, place(way)).height } else { 0.0 };
            let body = Block { half: DVec2::new(spec.beam / 2.0 + BESIDE, *spec.length / 2.0), ..hull(spec, -height, place(way)) };
            (self.space)(&body) != Space::Free
        };
        let stopped = |way: f64, flaw: Flaw| Some(Landfall { way, depth: 0.0, flaw: Some(flaw) });
        let far = |way: f64| {
            let bottom = if spec.cushion.is_some() { 0.0 } else { *spec.draft + DEEP };
            [0.0, 0.5, -0.5].iter().all(|side| {
                let p = hull_point(place(way), (side * *spec.beam, spec.length / 2.0 + COARSE));
                self.terrain.ground(p.x, p.z) < -bottom
            })
        };
        let (mut way, mut looked) = (0.0, f64::NEG_INFINITY);
        while way < limit {
            if way - looked >= COARSE {
                if blocked(way) {
                    return stopped(way, Flaw::Blocked);
                }
                looked = way;
            }
            if far(way) {
                way += COARSE;
                continue;
            }
            if let Some(c) = &spec.cushion {
                if !cushion::passes(self.terrain, spec, c, place(way), place(way + HOVERED)) {
                    return stopped(way, Flaw::Steep);
                }
                way += HOVERED;
                if !to_the_end && outline(spec).into_iter().all(|p| super::below(self.terrain, place(way), p) > 0.0) {
                    return Some(self.set_ashore(spec, place(way), way));
                }
                continue;
            }
            let touches = |step: f64| super::strands(self.terrain, spec, *spec.draft, place(way), place(way + step));
            if touches(FINE).is_some() {
                let step = first(FINE, |step| touches(step).is_some());
                if touches(step).is_some_and(|touched| !is_landing(spec, touched, 0.0)) {
                    return stopped(way + step, Flaw::Stern);
                }
                return Some(self.set_ashore(spec, place(way + step), way + step));
            }
            way += FINE;
        }
        (to_the_end && spec.cushion.is_some()).then(|| self.set_ashore(spec, place(limit), limit))
    }

    /// Whether the cargo gets from the ship to the land where it lies.
    fn set_ashore(&self, spec: &Ship, (at, heading): (DVec3, f64), way: f64) -> Landfall {
        let mut exits = self.ship.def.holds().flat_map(|(i, _, hold)| exits_at(self.ship, i, hold, at, DQuat::from_rotation_y(-heading)).map(move |exit| (hold, exit)));
        let Some((hold, (end, out))) = exits.find(|(_, (_, out))| out.dot(ahead(heading)) > 0.5) else {
            return Landfall { way, depth: 0.0, flaw: None };
        };
        let height = |p: DVec2| self.terrain.ground(p.x, p.y);
        let depth = -height(end);
        let flaw = || {
            if depth < -RAMP && spec.beaching.is_some() {
                return Some(Flaw::Steep);
            }
            self.cargo.iter().find_map(|kind| {
                let half = kind.hull.high.z.max(-kind.hull.low.z);
                let (wades, climbs) = match &kind.def.motion {
                    Motion::Vehicle(v) => (if v.swims.is_some() { f64::INFINITY } else { *v.ford }, *v.climb),
                    _ => (0.0, f64::INFINITY),
                };
                let Some((position, _)) = spot(self.terrain, hold, (end, out), kind, self.space) else {
                    let farthest = end + out * (*hold.reach - half).max(half);
                    return Some(if -height(farthest) > wades { Flaw::Deep } else if slope(self.terrain, 2.0 * half, farthest.x, farthest.y) > climbs { Flaw::Steep } else { Flaw::Blocked });
                };
                // Vehicles roll through the water at the end of the ramp, and teams are helped over it.
                if wades > 0.0 && depth > wades {
                    return Some(Flaw::Deep);
                }
                let paces = (0..(INLAND / PACES) as usize).map(|i| flat(position) + out * i as f64 * PACES);
                paces.into_iter().any(|p| height(p) > 0.0 && slope(self.terrain, 2.0 * half, p.x, p.y) > climbs * TRUSTED).then_some(Flaw::Steep)
            })
        };
        Landfall { way, depth, flaw: flaw() }
    }
}

/// How far a ship has carried out its order to land.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Is about to decide whether there is room to turn onto the line that leads onto the beach.
    #[default]
    Look,
    /// Goes out to sea beside the line, until there is room.
    Out,
    /// Goes to the line and turns onto it.
    Approach,
    /// Goes straight on.
    Run,
    /// Lies on the beach.
    Ashore,
    /// Goes astern.
    Back,
    Done,
}

/// Course and speed of a captain who lands.
pub(super) struct Tack {
    pub course: f64,
    pub speed: f64,
    /// Distance of the place to go to, as long as the lookout keeps the ship clear of land.
    pub goal: Option<f64>,
}

impl World {
    /// What a ship meets on a straight way ahead, as far as it looks for shallow water.
    pub fn landfall(&self, unit: UnitId) -> Option<Landfall> {
        let unit = self.get(unit).filter(|u| u.alive())?;
        let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { return None };
        if spec.beaching.is_none() && spec.cushion.is_none() {
            return None;
        }
        let space = |body: &Block| self.space(body, unit.id);
        let shore = Shore { terrain: &self.terrain, space: &space, ship: &unit.kind, cargo: unit.cargo.iter().map(|c| &*c.unit.kind).collect() };
        shore.landfall(unit.position, state.heading, look_ahead(spec, state.speed.abs()), false)
    }

    /// Follows the order to land. Returns nothing once it is carried out.
    pub(super) fn go_ashore(&self, unit: &Unit, orders: &mut Orders, spec: &Ship) -> Option<Tack> {
        let beach = orders.given.beach.clone()?;
        let MotionState::Ship(state) = &unit.motion else { return None };
        let place = Place::before(&beach, unit.position, state.heading);
        let run = run_up(spec);
        // A hovercraft lies where it can stop at once.
        let stops = spec.cushion.is_some() && inertia(spec) * state.speed.abs() < *spec.length;
        let lies = state.beached || (stops && place.left < 2.0 && place.left > -*spec.length && place.aside.abs() < *spec.length);
        let evades = state.defensive.is_some() && orders.alarm.is_attack();
        orders.landing = match orders.landing {
            Stage::Look | Stage::Out | Stage::Approach | Stage::Run if lies => Stage::Ashore,
            Stage::Look | Stage::Approach if place.leads(state.speed, run, spec, 1.0) => Stage::Run,
            // An evasion can end anywhere.
            Stage::Look | Stage::Out | Stage::Approach if evades => Stage::Look,
            Stage::Look if place.left > entry(run, spec) => Stage::Approach,
            Stage::Out if place.left > entry(run, spec) + 3.0 * *spec.turning_radius => Stage::Approach,
            Stage::Look if place.settles(state, run, spec, (0.65, 1.0)) => Stage::Approach,
            Stage::Look => Stage::Out,
            // Whoever has gone out does so far enough for a wide margin.
            Stage::Out if place.settles(state, run, spec, (0.85, 0.5)) => Stage::Approach,
            Stage::Approach if place.is_late(LATEST * run) => Stage::Out,
            // Whoever has touched the ground otherwise, or has passed the place or left the line, tries again.
            Stage::Run if state.aground || place.left < -*spec.length || place.strays(spec) => Stage::Look,
            Stage::Ashore if !beach.stays && unit.cargo.is_empty() && unit.transfer.is_none() && !self.awaits(unit) => Stage::Back,
            // A human has taken the ship away from the beach in the meantime.
            Stage::Ashore if !lies && !state.aground => Stage::Look,
            Stage::Back if place.left > 0.6 * run => Stage::Done,
            stage => stage,
        };
        let (angle, speed, goal) = match orders.landing {
            Stage::Look | Stage::Approach => {
                let (angle, speed, goal) = place.approach(state.speed, run, spec);
                (angle, speed, Some(goal))
            }
            Stage::Out => (place.outward(spec), agile(spec), Some(f64::INFINITY)),
            Stage::Run => {
                let speed = if spec.cushion.is_some() { (place.left / (2.5 * inertia(spec))).max(0.8) } else { LANDING + (place.left - 0.4 * run).max(0.0) / slowing(spec) };
                // The bow and the rudder have to follow faster than the ship gets onto the line, or it would swing across it.
                let angle = -(place.aside / (0.15 * run + 6.0 * state.speed.abs())).atan().clamp(-0.3, 0.3);
                (place.turned + FIRM * (angle - place.turned), speed.min(*spec.max_speed), None)
            }
            Stage::Ashore => (place.turned, 0.0, None),
            Stage::Back => (0.0, -ASTERN * *spec.max_speed, None),
            Stage::Done => return None,
        };
        Some(Tack { course: *beach.heading + angle, speed, goal })
    }
}

/// Time in which most of the speed of a ship is gone.
fn slowing(spec: &Ship) -> f64 {
    1.5 * inertia(spec)
}

/// Highest speed at which the rudder follows the turn onto a line.
fn agile(spec: &Ship) -> f64 {
    spec.max_speed.min(spec.turning_radius / 12.0)
}

/// Way before a beach from which a ship has room to turn onto the line from every side.
fn entry(run: f64, spec: &Ship) -> f64 {
    run + 3.5 * *spec.turning_radius
}

/// Where a ship lies relative to the line that leads onto a beach.
#[derive(Clone, Copy)]
struct Place {
    /// Way to the beach along the line, and distance to the right of the line.
    left: f64,
    aside: f64,
    /// Angle to the right of the line at which the bow points.
    turned: f64,
}

impl Place {
    fn before(beach: &Beach, position: DVec3, heading: f64) -> Place {
        let (x, z) = beach.at.xz();
        let ahead = ahead(*beach.heading);
        let offset = flat(position) - DVec2::new(x, z);
        Place { left: -offset.dot(ahead), aside: offset.dot(right_of(ahead)), turned: wrap(heading - *beach.heading) }
    }

    /// Whether a ship with a speed can go straight on from here, given the share of the usual distance and angle to the line that is allowed. Close to the beach it has to lie right on the line already, and it needs the way to slow down, a hovercraft to a stop.
    fn leads(&self, speed: f64, run: f64, spec: &Ship, share: f64) -> bool {
        let (aside, turned) = (self.aside.abs() / share, self.turned.abs() / share);
        let lined_up = (0.5 * run..1.05 * run).contains(&self.left) && aside < self.berth(run, spec) && turned < 0.2;
        let close = (*spec.length..0.5 * run).contains(&self.left) && aside < 0.5 * *spec.beam && turned < 0.05;
        let last = if spec.cushion.is_some() { 0.0 } else { LANDING };
        (lined_up || close) && 2.2 * inertia(spec) * (speed - last) < self.left - *spec.length / 2.0
    }

    /// Distance beside the line from which a ship gets onto it while it goes straight on.
    fn berth(&self, run: f64, spec: &Ship) -> f64 {
        spec.beam.max(0.12 * (self.left - 0.3 * run))
    }

    /// Whether a ship that goes straight on has come so far off the line that two short turns do not bring it back before the beach.
    fn strays(&self, spec: &Ship) -> bool {
        self.aside.abs() > (2.0 * *spec.beam).max(self.left * self.left / (9.0 * *spec.turning_radius)) || self.turned.abs() > 0.5
    }

    /// Whether a ship is closer to the beach than a distance and goes on toward it.
    fn is_late(&self, distance: f64) -> bool {
        self.left < distance && self.turned.cos() > 0.0
    }

    /// Angle to the line and speed with which a ship gets onto it, and the distance to the place to which it goes. From afar it goes to a point from which it has room to turn onto the line, and swings onto it as soon as it is near.
    fn approach(&self, speed: f64, run: f64, spec: &Ship) -> (f64, f64, f64) {
        if self.left < entry(run, spec) || self.aside.abs() < (1.2 * *spec.turning_radius).max(0.2 * (self.left - run)) {
            // Whoever is fast turns early, and nobody is so fast that the rudder could not follow.
            let angle = -(self.aside / (0.7 * *spec.turning_radius + 6.0 * speed.abs())).atan();
            return (angle, agile(spec).min(LANDING + (self.left - 0.8 * run).max(0.0) / slowing(spec)), (self.left - 0.7 * run).max(0.0));
        }
        let goal = DVec2::new(-self.aside, self.left - entry(run, spec));
        (goal.x.atan2(goal.y), spec.max_speed.min(LANDING + goal.length() / slowing(spec)), goal.length())
    }

    /// Angle to the line at which a ship goes out to sea, so far beside the line that it can turn back onto it.
    fn outward(&self, spec: &Ship) -> f64 {
        let beside = (1.5 * *spec.turning_radius).copysign(self.aside);
        PI - ((beside - self.aside) / *spec.turning_radius).atan()
    }

    /// Whether a ship that begins its approach now will lie on the line by a share of the way straight on, and within a share of what is allowed there.
    fn settles(mut self, state: &ShipState, run: f64, spec: &Ship, (by, share): (f64, f64)) -> bool {
        /// Steps for every turning radius, and the longest way that is looked at in turning radii.
        const STEPS: usize = 8;
        const FAR: usize = 24;
        let radius = *spec.turning_radius;
        let (mut speed, mut helm, mut turn) = (state.speed.max(1.0), state.helm, state.turn);
        for _ in 0..STEPS * FAR {
            if self.leads(speed, run, spec, share) {
                return true;
            }
            if self.is_late(by * run) {
                return false;
            }
            let (angle, order, _) = self.approach(speed, run, spec);
            let time = radius / STEPS as f64 / speed;
            // Rudder and hull follow as in `follow` and `steer`.
            let wish = EASING[0] * wrap(angle - self.turned) - EASING[1] * turn * radius / speed;
            helm += (wish.clamp(-1.0, 1.0) - helm).clamp(-RUDDER_RATE * time, RUDDER_RATE * time);
            speed = (speed + (order * (1.0 - TURN_LOSS * helm * helm) - speed) * (time / inertia(spec)).min(1.0)).max(1.0);
            turn += (helm * speed / radius - turn) * (time / turning_lag(spec, speed)).min(1.0);
            let before = self.turned;
            self.turned = wrap(before + turn * time);
            // Way along the present heading, and the way that a hovercraft slides on in the turn.
            let (way, slides) = (speed * time, if spec.cushion.is_some() { cushion::SLIDE * speed * DRIFTING } else { 0.0 });
            self.left -= self.turned.cos() * (way - slides) + before.cos() * slides;
            self.aside += self.turned.sin() * (way - slides) + before.sin() * slides;
        }
        false
    }
}

impl Waters<'_> {
    /// Whether a hovercraft cannot follow a course at a place.
    pub(super) fn shuts(&self, spec: &Ship, at: (DVec3, f64), beside: f64) -> bool {
        let Some(cushion) = &spec.cushion else { return false };
        let bed = Bed::under(self.terrain, spec, at);
        !bed.carries(cushion) || (bed.height > 0.0 && self.terrain.trees_near(at.0.x, at.0.z, *spec.length / 2.0 + beside).next().is_some())
    }
}
