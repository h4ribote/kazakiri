//! Fuses, explosions, damage and the end of units.

use crate::air::GRAVITY;
use crate::event::Event;
use crate::flight::{Crash, STEP, State};
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::unit::component::Warhead;
use kazakiri_data::unit::{Component, Motion};
use kazakiri_terrain::Terrain;

/// Local damage at which a component is lost for certain. The chance falls in proportion below it.
const COMPONENT_TOUGHNESS: f64 = 60.0;
/// Time for which the wreck of an aircraft lies on land.
const WRECK_STAYS: f64 = 20.0;
/// Radius of the fireball of an aircraft that hits the ground.
const CRASH_RADIUS: f64 = 15.0;
/// Highest speed of a falling wreck near the sea.
const WRECK_SPEED: f64 = 130.0;

/// Way in which the flight of a missile ends within a step.
struct Impact {
    missile: UnitId,
    at: DVec3,
    /// The missile hit the surface of the sea.
    on_water: bool,
}

/// Finds the smallest value of a function that falls and then rises between 0 and 1.
fn lowest(f: impl Fn(f64) -> f64) -> f64 {
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..40 {
        let (a, b) = (low + (high - low) / 3.0, high - (high - low) / 3.0);
        if f(a) <= f(b) { high = b } else { low = a }
    }
    (low + high) / 2.0
}

/// Finds where a condition that is false at 0 and true at `end` becomes true.
fn first(end: f64, met: impl Fn(f64) -> bool) -> f64 {
    let (mut low, mut high) = (0.0, end);
    for _ in 0..30 {
        let middle = (low + high) / 2.0;
        if met(middle) { high = middle } else { low = middle }
    }
    high
}

fn warhead(unit: &Unit) -> Option<(usize, &Warhead)> {
    unit.kind.equipment.iter().enumerate().find_map(|(i, e)| if let Component::Warhead(w) = &e.spec { Some((i, w)) } else { None })
}

/// Share of the last step after which a missile goes off near a unit, if it does.
///
/// Outside of the hull it goes off at the closest point of the pass, and a missile that is still coming closer waits.
fn fuse(missile: &Unit, target: &Unit, distance: f64) -> Option<f64> {
    let relative = (missile.velocity - target.velocity) * STEP;
    let end = missile.position;
    if end.distance(target.position) > target.kind.hull.reach() + distance + relative.length() {
        return None;
    }
    let gap = |t: f64| target.distance(end - relative * (1.0 - t));
    if gap(0.0) <= 0.0 {
        return Some(0.0);
    }
    let closest = lowest(gap);
    if gap(closest) <= 1e-6 {
        return Some(first(closest, |t| gap(t) <= 1e-6));
    }
    (gap(closest) <= distance && closest < 1.0 - 1e-6).then_some(closest)
}

/// Lets a destroyed aircraft fall. Returns true when it hits the surface.
fn fall(state: &mut State, terrain: &Terrain) -> bool {
    if state.crash.is_some() {
        return false;
    }
    (state.power, state.reheat, state.on_wheels) = (0.0, 0.0, false);
    let drag = state.velocity * state.velocity.length() * GRAVITY / WRECK_SPEED.powi(2);
    state.velocity += (DVec3::NEG_Y * GRAVITY - drag) * STEP;
    state.position += state.velocity * STEP;
    state.attitude = (state.attitude * DQuat::from_scaled_axis(state.spin * STEP)).normalize();
    let ground = terrain.ground(state.position.x, state.position.z);
    if state.position.y > ground.max(0.0) + 1.0 {
        return false;
    }
    state.position.y = ground.max(0.0);
    state.velocity = DVec3::ZERO;
    state.crash = Some(if ground < 0.0 { Crash::Water } else { Crash::Ground });
    true
}

impl World {
    /// Sets off warheads, applies damage and removes what is gone.
    pub(crate) fn settle(&mut self) {
        let impacts: Vec<Impact> = self.units.iter().filter(|u| u.alive() && matches!(u.kind.def.motion, Motion::Missile(_))).filter_map(|u| self.impact(u)).collect();
        for impact in &impacts {
            let missile = self.get_mut(impact.missile).unwrap();
            missile.position = impact.at;
            self.end(impact.missile);
        }
        for impact in impacts {
            let missile = self.get(impact.missile).unwrap();
            let by = missile.launch.map(|l| l.by);
            let armed = warhead(missile).filter(|(_, w)| self.time() - missile.born >= *w.arming).map(|(_, w)| w.clone());
            if let Some(w) = armed {
                self.explode(&w, impact.at, by, impact.on_water);
            }
        }
        self.crash();
        self.leave();
    }

    /// Decides whether and where a missile ended its flight during the last step.
    fn impact(&self, missile: &Unit) -> Option<Impact> {
        let Motion::Missile(motion) = &missile.kind.def.motion else { return None };
        let end = missile.position;
        let at = |t: f64| end - missile.velocity * STEP * (1.0 - t);
        let age = self.time() - missile.born;
        let head = warhead(missile);
        let armed = head.is_some_and(|(_, w)| age >= *w.arming);
        let below = |p: DVec3| p.y <= self.terrain.surface(p.x, p.z);

        let mut when: Option<(f64, bool)> = None;
        let mut consider = |t: f64, water: bool| {
            if when.is_none_or(|(old, _)| t < old) {
                when = Some((t, water));
            }
        };
        if below(end) {
            let t = if below(at(0.0)) { 0.0 } else { first(1.0, |t| below(at(t))) };
            consider(t, self.terrain.ground(at(t).x, at(t).z) < 0.0);
        }
        let reach = |target: &Unit| head.filter(|(_, w)| armed && (w.against.is_empty() || w.against.contains(&target.class()))).map_or(0.0, |(_, w)| *w.fuse);
        for target in self.units.iter().filter(|u| u.alive() && !matches!(u.motion, MotionState::Cloud) && self.hostile(missile.side, u.side)) {
            if let Some(t) = fuse(missile, target, reach(target)) {
                consider(t, false);
            }
        }
        if age >= *motion.lifetime || (armed && head.is_some_and(|(i, _)| missile.detonates(i))) {
            consider(1.0, false);
        }
        when.map(|(t, on_water)| Impact { missile: missile.id, at: at(t), on_water })
    }

    /// Damages everything around a point.
    pub(crate) fn explode(&mut self, warhead: &Warhead, at: DVec3, by: Option<UnitId>, on_water: bool) {
        self.events.push(Event::Exploded { at, radius: *warhead.radius, on_water });
        let strength = |distance: f64| warhead.damage * (1.0 - distance / *warhead.radius).max(0.0);
        let hit: Vec<(UnitId, f64)> = self.units.iter().filter(|u| u.alive() && !matches!(u.motion, MotionState::Cloud)).map(|u| (u.id, strength(u.distance(at)))).filter(|(_, d)| *d > 0.0).collect();
        for (id, damage) in hit {
            self.hurt(id, damage, by);
            self.break_components(id, at, strength);
        }
    }

    /// Destroys components close to an explosion. A launcher with several mounts suffers the average of them.
    fn break_components(&mut self, id: UnitId, at: DVec3, strength: impl Fn(f64) -> f64) {
        let unit = self.get(id).unwrap();
        if !unit.alive() {
            return;
        }
        let kind = unit.kind.clone();
        let local = unit.local(at);
        for (i, e) in kind.equipment.iter().enumerate().filter(|(_, e)| e.spec.mount().is_some()) {
            let damage = e.mounts.iter().map(|m| strength(m.at.distance(local))).sum::<f64>() / e.mounts.len() as f64;
            if damage > 0.0 && self.get(id).unwrap().equipment[i].working && self.random.roll() < damage / COMPONENT_TOUGHNESS {
                self.get_mut(id).unwrap().equipment[i].working = false;
                self.events.push(Event::ComponentLost { unit: id, component: i });
            }
        }
    }

    /// Reduces the health of a unit and destroys it when nothing is left.
    pub(crate) fn hurt(&mut self, id: UnitId, damage: f64, by: Option<UnitId>) {
        let Some(unit) = self.get_mut(id).filter(|u| u.alive()) else { return };
        unit.health -= damage;
        let dead = unit.health <= 0.0;
        self.events.push(Event::Damaged { unit: id, by, damage });
        if dead {
            self.destroy(id, by);
        }
    }

    fn destroy(&mut self, id: UnitId, by: Option<UnitId>) {
        let now = self.time();
        let mut roll = || self.random.roll() * 2.0 - 1.0;
        let (a, b, c) = (roll(), roll(), roll());
        // Wrecks always lean and tumble noticeably.
        let strong = |v: f64| v + v.signum() * (1.0 - v.abs()) * 0.4;
        let unit = self.get_mut(id).unwrap();
        unit.health = 0.0;
        let leaves = match (&mut unit.motion, &unit.kind.def.motion) {
            (MotionState::Ship(s), Motion::Ship(spec)) => {
                s.list = [strong(a), strong(b)];
                Some(now + *spec.sinks_in)
            }
            (MotionState::Aircraft(s), _) => {
                s.spin = DVec3::new(0.6 * b, 0.4 * c, 3.0 * strong(a));
                None
            }
            _ => Some(now),
        };
        unit.leaves = leaves;
        self.end(id);
        self.events.push(Event::Destroyed { unit: id, by });
    }

    /// Stops everything that a unit does.
    fn end(&mut self, id: UnitId) {
        let now = self.time();
        let unit = self.get_mut(id).unwrap();
        unit.destroyed = Some(now);
        unit.engagements.clear();
        unit.target = None;
        for e in &mut unit.equipment {
            (e.working, e.on, e.aim) = (false, false, None);
        }
        if matches!(unit.motion, MotionState::Missile(_)) {
            unit.leaves = Some(now);
        }
    }

    /// Destroys aircraft that have crashed.
    fn crash(&mut self) {
        let crashed: Vec<UnitId> = self.units.iter().filter(|u| u.alive() && u.flight().is_some_and(|s| s.crash.is_some())).map(|u| u.id).collect();
        for id in crashed {
            self.destroy(id, None);
            self.wreck(id);
        }
    }

    /// Moves a destroyed aircraft by one step.
    pub(crate) fn drop_wrecks(&mut self) {
        let mut down = vec![];
        for unit in self.units.iter_mut().filter(|u| u.destroyed.is_some()) {
            if let MotionState::Aircraft(state) = &mut unit.motion {
                if fall(state, &self.terrain) {
                    down.push(unit.id);
                }
                (unit.position, unit.velocity, unit.attitude) = (state.position, state.velocity, state.attitude);
            }
        }
        for id in down {
            self.wreck(id);
        }
    }

    /// Ends the fall of an aircraft: it burns on land for a while, or vanishes in the water.
    fn wreck(&mut self, id: UnitId) {
        let now = self.time();
        let unit = self.get_mut(id).unwrap();
        let MotionState::Aircraft(state) = &mut unit.motion else { return };
        (state.velocity, state.spin, unit.velocity) = (DVec3::ZERO, DVec3::ZERO, DVec3::ZERO);
        let on_water = state.crash == Some(Crash::Water);
        unit.leaves = Some(if on_water { now } else { now + WRECK_STAYS });
        let at = unit.position;
        self.events.push(Event::Exploded { at, radius: CRASH_RADIUS, on_water });
    }

    /// Removes units whose time is over.
    fn leave(&mut self) {
        let now = self.time();
        let events = &mut self.events;
        self.units.retain(|u| {
            let faded = matches!(&u.kind.def.motion, Motion::Cloud(c) if now - u.born >= *c.lifetime);
            let gone = faded || u.leaves.is_some_and(|t| now >= t);
            if gone {
                events.push(Event::Gone { unit: u.id, at: u.position });
            }
            !gone
        });
    }
}
