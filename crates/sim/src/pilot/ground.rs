//! Automatic movement of aircraft on the ground: from the runway to a place beside it, and back to the beginning of a takeoff.

use super::route::lever;
use crate::aircraft::Aircraft;
use crate::deck::Area;
use crate::flight::{Controls, State};
use crate::ship::{along, heading, wrap};
use crate::unit::Unit;
use crate::vehicle::block::flat;
use crate::world::World;
use glam::DVec3;
use kazakiri_terrain::Strip;

/// Speeds in m/s, straight ahead and in turns.
const TAXI: f64 = 9.0;
pub(super) const CORNER: f64 = 3.0;
/// Room beyond the wings of an aircraft that stands beside a runway.
const ROOM: f64 = 5.0;
/// Length of the run before a takeoff relative to the computed one, and part of the runway that is always left out of it.
const SPARE: f64 = 1.4;
const ENDS: f64 = 250.0;
/// Way in metres that is rolled back beyond the length of the run, and largest distance from the center line at its beginning.
const BEYOND: f64 = 100.0;
const ASIDE: f64 = 4.0;

/// Center line of a runway in one of its two directions.
pub(super) struct Line {
    pub begin: DVec3,
    pub ahead: DVec3,
    pub length: f64,
}

impl Line {
    pub fn of(strip: &Strip, reversed: bool) -> Line {
        let ahead = strip.attitude() * if reversed { DVec3::Z } else { DVec3::NEG_Z };
        Line { begin: strip.center - ahead * strip.half_length, ahead, length: 2.0 * strip.half_length }
    }

    /// Way along the line from its beginning, and distance to the right of it.
    pub fn local(&self, p: DVec3) -> (f64, f64) {
        let off = p - self.begin;
        (off.dot(self.ahead), off.dot(self.right()))
    }

    fn right(&self) -> DVec3 {
        self.ahead.cross(DVec3::Y)
    }

    /// Middle line of the landing area of a deck.
    pub fn on_deck(area: &Area) -> Line {
        Line { begin: area.begin, ahead: area.ahead, length: area.length }
    }

    pub fn place(&self, way: f64, right: f64) -> DVec3 {
        self.begin + self.ahead * way + self.right() * right
    }

    /// Direction that leads back to the line within a distance.
    pub fn toward(&self, right: f64, within: f64) -> DVec3 {
        along(heading(self.ahead) - (right / within).atan())
    }
}

/// Rolls to a place on the ground. Returns whether the aircraft has come to rest there.
pub(super) fn taxi(craft: &Aircraft, state: &State, place: DVec3, c: &mut Controls) -> bool {
    let (offset, v) = ((place - state.position).with_y(0.0), state.velocity.length());
    let direction = offset.normalize_or(state.forward());
    let off = wrap(heading(direction) - heading(state.forward())).abs();
    let arrived = offset.length() < 4.0 || (offset.length() < 15.0 && off > 1.2);
    let speed = if arrived { 0.0 } else { (CORNER + (TAXI - CORNER) * (1.0 - off / 0.5).max(0.0)).min(1.0 + 0.3 * offset.length()) };
    c.aim = (!arrived).then_some(direction);
    // The wheels resist a little on their own.
    c.lever = if arrived || v > speed { 0.0 } else { lever(craft, state, (0.15 + (speed - v) * 0.4).min(1.0)) };
    (c.brake, c.gear, c.flaps) = (arrived || v > speed + 1.0, true, false);
    arrived && v < 0.3
}

/// Way on the wheels that an aircraft needs for a takeoff, with something to spare.
fn takeoff_run(craft: &Aircraft, state: &State) -> f64 {
    let mass = state.mass(craft);
    let v = craft.approach_speed(mass);
    let engine = &craft.spec.engine;
    SPARE * v * v * mass / (2.0 * engine.reheat.map_or(*engine.dry, |r| *r))
}

impl World {
    /// Direction of the takeoff of an aircraft on the ground, and the next place on its way to the beginning of the run, or none when it stands there. A direction that has been chosen stays.
    pub(super) fn line_up(&self, craft: &Aircraft, state: &State, chosen: Option<f64>) -> (f64, Option<DVec3>) {
        let position = state.position;
        let nose = state.forward().with_y(0.0).normalize_or(DVec3::NEG_Z);
        let Some(strip) = self.terrain.strips.iter().find(|s| s.outside(position.x, position.z) == 0.0) else { return (heading(nose), None) };
        let lines = [false, true].map(|reversed| Line::of(strip, reversed));
        let suits = |line: &Line| match chosen {
            Some(h) => along(h).dot(line.ahead),
            None => line.length - line.local(position).0,
        };
        let line = lines.into_iter().max_by(|a, b| suits(a).total_cmp(&suits(b))).unwrap();
        let (way, right) = line.local(position);
        let (left, run) = (line.length - way, takeoff_run(craft, state).min(line.length - ENDS));
        let points = nose.dot(line.ahead);
        let back = left < run || (points < -0.5 && left < run + BEYOND);
        let next = if back {
            Some(line.place(way - 60.0, 0.0))
        } else if points > 0.99 && right.abs() < ASIDE {
            None
        } else {
            Some(line.place(way + 50.0, 0.0))
        };
        (heading(line.ahead), next)
    }

    /// Nearest free place beside a runway for an aircraft that stands on it.
    pub(super) fn stand(&self, unit: &Unit, craft: &Aircraft, strip: &Strip, line: &Line, way: f64) -> Option<DVec3> {
        const STRIDE: f64 = 20.0;
        let room = craft.spec.wing.span.max(*craft.spec.length) / 2.0 + ROOM;
        let aside = strip.half_width + room;
        let suits = |p: &DVec3| {
            let free = self.units.iter().filter(|u| u.alive() && u.id != unit.id).all(|u| (u.position - *p).with_y(0.0).length() > 2.0 * room);
            free && self.statics.near(flat(*p), room).is_empty() && self.terrain.trees_near(p.x, p.z, room).next().is_none()
        };
        let ahead = (2..40).map(|i| way + i as f64 * STRIDE).filter(|w| *w < line.length);
        let back = (2..40).map(|i| way - i as f64 * STRIDE).filter(|w| *w > 0.0);
        ahead.chain(back).flat_map(|w| [aside, -aside].map(|right| line.place(w, right))).find(suits)
    }
}
