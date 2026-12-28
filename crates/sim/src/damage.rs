//! Fuses, explosions, damage and the end of units.

use crate::air::GRAVITY;
use crate::deck::{Deck, Lashing, Tied};
use crate::event::Event;
use crate::flight::{Crash, STEP, State};
use crate::kind::Hull;
use crate::mines::is_met;
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::World;
use glam::{DQuat, DVec3};
use kazakiri_data::unit::component::{Gun, Warhead};
use kazakiri_data::unit::{Armor, Component, Motion};
use kazakiri_terrain::Terrain;

/// Local damage at which a component is lost for certain. The chance falls in proportion below it.
const COMPONENT_TOUGHNESS: f64 = 60.0;
/// Time for which the wreck of an aircraft lies on land.
const WRECK_STAYS: f64 = 20.0;
/// Height in metres above the ground from which a wreck falls instead of lying there.
const HANGING: f64 = 6.0;
/// Distance from an explosion within which the crew of a vehicle takes it for fire at its position.
const SHELLED: f64 = 300.0;
/// Radius of the fireball of an aircraft that hits the ground.
const CRASH_RADIUS: f64 = 15.0;
/// Highest speed of a falling wreck near the sea.
const WRECK_SPEED: f64 = 130.0;
/// Share of the damage that passes the thickest armor.
const LEAST_DAMAGE: f64 = 0.03;
/// How steeply the damage falls when the penetration does not suffice.
const RESISTANCE: i32 = 6;
/// Share of the penetration of a warhead that explodes beside a unit.
pub(crate) const BLAST_PENETRATION: f64 = 0.1;
/// Depth of water in metres that shields a hull from explosions above it.
const SHIELD: f64 = 2.0;
/// Depth in metres from which an explosion counts as one in the water, and the share of its damage that reaches what is above the water.
const IMMERSED: f64 = 0.5;
const MUFFLED: f64 = 0.1;
/// Largest gain of armor by a slanting hit.
const SLANT: f64 = 1.5;

/// Way in which the flight of a missile ends within a step.
struct Impact {
    missile: UnitId,
    at: DVec3,
    /// The missile hit the surface of the sea.
    on_water: bool,
    /// Unit that the missile touched, with the direction in which it did.
    touched: Option<(UnitId, DVec3)>,
    /// Warhead that goes off.
    warhead: Option<Warhead>,
}

/// Armor that something meets on its way into a body, with the gain by slanting. Position and direction are relative to the body.
fn met(armor: &Armor, hull: &Hull, at: DVec3, way: DVec3) -> f64 {
    let way = way.normalize_or(DVec3::Z);
    // The plane that the line crosses last before it is inside belongs to the face that it enters.
    let enters = |axis: usize| if way[axis] == 0.0 { f64::NEG_INFINITY } else { (if way[axis] > 0.0 { hull.low[axis] } else { hull.high[axis] } - at[axis]) / way[axis] };
    let axis = (0..3).fold(0, |best, axis| if enters(axis) > enters(best) { axis } else { best });
    let plate = face(armor, axis, -way[axis]);
    plate * (1.0 / way[axis].abs().max(1e-3)).sqrt().min(SLANT)
}

/// Armor on the face toward an explosion beside a body.
fn facing_blast(armor: &Armor, hull: &Hull, at: DVec3) -> f64 {
    let out = at - at.clamp(hull.low, hull.high);
    if out == DVec3::ZERO {
        return met(armor, hull, at, -at);
    }
    let axis = out.abs().max_position();
    face(armor, axis, out[axis])
}

/// Armor of the face that looks along an axis of the body. The bottom counts like the top.
fn face(armor: &Armor, axis: usize, side: f64) -> f64 {
    match axis {
        0 => armor.side,
        1 => armor.top,
        _ if side < 0.0 => armor.front,
        _ => armor.rear,
    }
}

/// Share of the damage that gets through armor.
pub(crate) fn passes(penetration: f64, armor: f64) -> f64 {
    if penetration >= armor { 1.0 } else { (penetration / armor).powi(RESISTANCE).max(LEAST_DAMAGE) }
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
pub(crate) fn first(end: f64, met: impl Fn(f64) -> bool) -> f64 {
    let (mut low, mut high) = (0.0, end);
    for _ in 0..30 {
        let middle = (low + high) / 2.0;
        if met(middle) { high = middle } else { low = middle }
    }
    high
}

/// First warhead of a unit, with its index among the components, unless it is switched off.
fn warhead(unit: &Unit) -> Option<(usize, &Warhead)> {
    let (i, head) = unit.kind.equipment.iter().enumerate().find_map(|(i, e)| if let Component::Warhead(w) = &e.spec { Some((i, w)) } else { None })?;
    unit.equipment[i].active().then_some((i, head))
}

/// Smallest distance from the hull of a unit to a point that moves along a line relative to it, and the share of the way at which it occurs.
pub fn closest_approach(target: &Unit, from: DVec3, way: DVec3) -> (f64, f64) {
    let gap = |t: f64| target.distance(from + way * t);
    let closest = lowest(gap);
    (gap(closest), closest)
}

/// Share of the last step after which a missile goes off near a unit, if it does, and whether it touches the unit.
///
/// Outside of the hull it goes off at the closest point of the pass, and a missile that is still coming closer waits.
fn fuse(missile: &Unit, target: &Unit, distance: f64) -> Option<(f64, bool)> {
    let way = (missile.velocity - target.velocity) * STEP;
    let from = missile.position - way;
    if from.distance(target.position) > target.kind.hull.reach() + distance + way.length() {
        return None;
    }
    let touches = |t: f64| target.distance(from + way * t) <= 1e-6;
    if touches(0.0) {
        return Some((0.0, true));
    }
    let (gap, closest) = closest_approach(target, from, way);
    if touches(closest) {
        return Some((first(closest, touches), true));
    }
    (gap <= distance && closest < 1.0 - 1e-6).then_some((closest, false))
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

/// Units from the west to the east, so that those near a place are found without a look at all others.
struct Row<'a> {
    /// With the way to the east of every one.
    units: Vec<(f64, &'a Unit)>,
    /// Largest distance from the center of a unit up to which it can be met during a step.
    reach: f64,
}

impl<'a> Row<'a> {
    fn new(units: &[&'a Unit]) -> Row<'a> {
        let mut units: Vec<(f64, &Unit)> = units.iter().map(|u| (u.position.x, *u)).collect();
        // Equal places leave the order of the ids.
        units.sort_by(|a, b| a.0.total_cmp(&b.0));
        let reach = units.iter().map(|(_, u)| u.kind.hull.reach() + u.velocity.length() * STEP).fold(0.0, f64::max);
        Row { units, reach }
    }

    /// Units that may come closer than a distance to a place given by its way to the east.
    fn around(&self, x: f64, distance: f64) -> impl Iterator<Item = &'a Unit> {
        let first = self.units.partition_point(|u| u.0 < x - distance - self.reach);
        self.units[first..].iter().take_while(move |u| u.0 <= x + distance + self.reach).map(|u| u.1)
    }
}

impl World {
    /// Sets off warheads, applies damage and removes what is gone.
    pub(crate) fn settle(&mut self) {
        let shell = |u: &Unit| u.launch.is_some_and(|l| l.shell);
        let bodies: Vec<&Unit> = self.units.iter().filter(|u| u.alive() && !matches!(u.motion, MotionState::Cloud)).collect();
        // Shells are too small to meet each other.
        let all = Row::new(&bodies);
        let large = Row { units: all.units.iter().copied().filter(|(_, u)| !shell(u)).collect(), ..all };
        let missiles = bodies.iter().filter(|u| matches!(u.kind.def.motion, Motion::Missile(_) | Motion::Torpedo(_) | Motion::Buoy(_)));
        let impacts: Vec<Impact> = missiles.filter_map(|u| self.impact(u, if shell(u) { &large } else { &all })).collect();
        for impact in &impacts {
            let missile = self.get_mut(impact.missile).unwrap();
            missile.position = impact.at;
            self.end(impact.missile, None);
        }
        for impact in impacts {
            let launch = self.get(impact.missile).unwrap().launch;
            if let Some(w) = impact.warhead {
                self.explode(&w, impact.at, launch.map(|l| l.by), impact.on_water, impact.touched);
            }
            if let Some(launch) = launch {
                self.learn(&launch, impact.at);
            }
        }
        self.crash();
        self.leave();
    }

    /// Decides whether and where a missile ended its flight during the last step, on one of the given bodies or on the surface, or a torpedo its run, which the surface of the water does not end, and neither the way of what sinks.
    fn impact(&self, missile: &Unit, bodies: &Row) -> Option<Impact> {
        if matches!(missile.motion, MotionState::Buoy) {
            return self.trip(missile, bodies);
        }
        let runs = missile.torpedo().is_some();
        let dives = runs || matches!(&missile.kind.def.motion, Motion::Missile(m) if m.sinks.is_some());
        if missile.run_left().is_some_and(|left| left <= 0.0) {
            // Without an engine it sinks, and its warhead stays silent.
            return Some(Impact { missile: missile.id, at: missile.position, on_water: false, touched: None, warhead: None });
        }
        let end = missile.position;
        let at = |t: f64| end - missile.velocity * STEP * (1.0 - t);
        let age = self.time() - missile.born;
        let armed = warhead(missile).filter(|(_, w)| age >= *w.arming);
        let below = |p: DVec3| (p.y <= 0.0 && !dives) || (p.y <= self.terrain.ceiling(p.x, p.z) && p.y <= self.terrain.ground(p.x, p.z));

        let mut when: Option<(f64, bool, Option<(UnitId, DVec3)>)> = None;
        let mut consider = |t: f64, water: bool, touched: Option<(UnitId, DVec3)>| {
            if when.is_none_or(|(old, ..)| t < old) {
                when = Some((t, water, touched));
            }
        };
        if below(end) {
            let t = if below(at(0.0)) { 0.0 } else { first(1.0, |t| below(at(t))) };
            consider(t, self.terrain.ground(at(t).x, at(t).z) < 0.0, None);
        }
        if let Some(met) = self.statics.meet(at(0.0), missile.velocity * STEP, [0.0, 1.0]) {
            consider(met.share, false, None);
        }
        let reach = |target: &Unit| armed.filter(|(_, w)| target.class().sought(&w.against)).map_or(0.0, |(_, w)| *w.fuse);
        // A torpedo cannot tell a neutral ship from a hostile one.
        let sought = |u: &Unit| self.hostile(missile.side, u.side) || missile.prey() == Some(u.id) || (runs && u.side != missile.side);
        // Shells also break on neutral units and buildings, which no fuse looks for.
        let shell = missile.launch.is_some_and(|l| l.shell);
        let blocks = |u: &Unit| shell && u.side != missile.side && matches!(u.kind.def.motion, Motion::Ship(_) | Motion::Vehicle(_) | Motion::Aircraft(_) | Motion::Helicopter(_) | Motion::Fixed(_));
        // Most units are far away, which is cheaper to find out than whom they belong to.
        let widest = armed.map_or(0.0, |(_, w)| *w.fuse) + missile.velocity.length() * STEP;
        let near = |u: &Unit| missile.position.distance(u.position) <= widest + u.velocity.length() * STEP + u.kind.hull.reach();
        for target in bodies.around(missile.position.x, widest).filter(|u| near(u)) {
            let distance = if sought(target) {
                reach(target)
            } else if blocks(target) {
                0.0
            } else {
                continue;
            };
            if let Some((t, touches)) = fuse(missile, target, distance) {
                consider(t, false, touches.then_some((target.id, missile.velocity - target.velocity)));
            }
        }
        let spent = matches!(&missile.kind.def.motion, Motion::Missile(m) if age >= *m.lifetime);
        if spent || armed.is_some_and(|(i, _)| missile.detonates(i)) {
            consider(1.0, false, None);
        }
        when.map(|(t, water, touched)| Impact { missile: missile.id, at: at(t), on_water: water || (dives && at(t).y < 0.0), touched, warhead: armed.map(|(_, w)| w.clone()) })
    }

    /// Decides whether a mine goes off at a ship of any side that passes it, breaks because it has fallen onto land, or sinks at the end of its time.
    fn trip(&self, mine: &Unit, bodies: &Row) -> Option<Impact> {
        let at = mine.position;
        let spent = matches!(&mine.kind.def.motion, Motion::Buoy(b) if b.lifetime.is_some_and(|t| self.time() - mine.born >= *t));
        if at.y >= 0.0 || spent {
            return (spent || at.y <= self.terrain.ground(at.x, at.z)).then_some(Impact { missile: mine.id, at, on_water: false, touched: None, warhead: None });
        }
        let (_, w) = warhead(mine).filter(|(_, w)| self.time() - mine.born >= *w.arming)?;
        let ships = bodies.around(at.x, *w.fuse).filter(|u| is_met(u) && u.class().sought(&w.against));
        let near = |u: &&Unit| u.position.distance(at) <= *w.fuse + u.velocity.length() * STEP + u.kind.hull.reach();
        let met = ships.filter(near).filter_map(|u| Some((fuse(mine, u, *w.fuse)?, u))).min_by(|a, b| a.0.0.total_cmp(&b.0.0))?;
        let ((_, touches), ship) = met;
        Some(Impact { missile: mine.id, at, on_water: true, touched: touches.then_some((ship.id, mine.velocity - ship.velocity)), warhead: Some(w.clone()) })
    }

    /// Damages everything around a point, as far as armor and the things in between let it. A unit that the warhead touches meets its full penetration.
    pub(crate) fn explode(&mut self, warhead: &Warhead, at: DVec3, by: Option<UnitId>, on_water: bool, touched: Option<(UnitId, DVec3)>) {
        self.events.push(Event::Exploded { at, radius: *warhead.radius, on_water });
        let (now, side) = (self.time(), by.and_then(|b| self.get(b)).and_then(|u| u.side));
        for u in self.units.iter_mut().filter(|u| matches!(u.motion, MotionState::Vehicle(_)) && u.side != side && u.position.distance(at) < SHELLED) {
            u.shelled = now;
        }
        let strength =|distance: f64| warhead.damage * (1.0 - distance / *warhead.radius).max(0.0);
        let share = |u: &Unit| {
            let (armor, hull, local) = (&u.kind.def.armor, &u.kind.hull, u.local(at));
            match touched.filter(|(id, _)| *id == u.id) {
                Some((_, way)) => passes(warhead.penetration, met(armor, hull, local, u.attitude.inverse() * way)),
                None => passes(BLAST_PENETRATION * warhead.penetration, facing_blast(armor, hull, local)) * self.statics.exposure(at, u.place(local.clamp(hull.low, hull.high)), None),
            }
        };
        // The water keeps an explosion in the air away from what is below it.
        let sunk = |u: &Unit| u.covered().or(matches!(u.motion, MotionState::Torpedo(_) | MotionState::Buoy).then_some(-u.position.y));
        let shielded = |u: &Unit| at.y > -SHIELD && sunk(u).is_some_and(|c| c > SHIELD);
        // An explosion in the water hardly reaches what is not in it.
        let muffled = |u: &Unit| if at.y <= -IMMERSED && !matches!(u.motion, MotionState::Ship(_) | MotionState::Torpedo(_) | MotionState::Buoy) { MUFFLED } else { 1.0 };
        let within = |u: &&Unit| u.position.distance(at) < *warhead.radius + u.kind.hull.reach() && !shielded(u);
        let near = self.units.iter().filter(|u| u.alive() && !matches!(u.motion, MotionState::Cloud)).filter(within).map(|u| (u, strength(u.distance(at)))).filter(|(_, d)| *d > 0.0);
        let hit: Vec<(UnitId, f64, f64)> = near.map(|(u, damage)| (u.id, damage, share(u) * muffled(u))).collect();
        for (id, damage, share) in hit {
            let from = match touched.filter(|(t, _)| *t == id) {
                Some((_, way)) => -way,
                None => self.get(id).map_or(DVec3::ZERO, |u| at - u.position),
            };
            self.hurt(id, damage * share, by, from.try_normalize());
            let unit = self.get(id).unwrap();
            self.breach(id, unit.local(at), damage * share / unit.kind.def.health, by);
            self.break_components(id, at, |distance| strength(distance) * share);
        }
        self.blast_things(warhead, at);
    }

    /// Damages a unit by a round that meets it at a place on a way, both relative to the unit. Returns the share of the damage that its armor lets through.
    pub(crate) fn pierce(&mut self, id: UnitId, gun: &Gun, at: DVec3, way: DVec3, by: UnitId) -> f64 {
        let Some(unit) = self.get(id) else { return 0.0 };
        let share = passes(gun.penetration, met(&unit.kind.def.armor, &unit.kind.hull, at, way));
        let from = (unit.attitude * -way).try_normalize();
        self.hurt(id, gun.damage * share, Some(by), from);
        share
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
            let unit = self.get(id).unwrap();
            let damage = (0..e.mounts.len()).map(|m| strength(unit.pose(i, m).0.distance(local))).sum::<f64>() / e.mounts.len() as f64;
            if damage > 0.0 && unit.equipment[i].working && self.random.roll() < damage / COMPONENT_TOUGHNESS {
                self.get_mut(id).unwrap().equipment[i].working = false;
                self.events.push(Event::ComponentLost { unit: id, component: i });
            }
        }
    }

    /// Reduces the health of a unit and destroys it when nothing is left. A shot also has a direction from which it came.
    pub(crate) fn hurt(&mut self, id: UnitId, damage: f64, by: Option<UnitId>, from: Option<DVec3>) {
        let Some(unit) = self.get_mut(id).filter(|u| u.alive()) else { return };
        unit.health -= damage;
        crate::rotor::weaken(unit);
        let dead = unit.health <= 0.0;
        self.events.push(Event::Damaged { unit: id, by, damage, from });
        if dead {
            self.destroy(id, by);
        }
    }

    pub(crate) fn destroy(&mut self, id: UnitId, by: Option<UnitId>) {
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
                s.go_down(spec);
                Some(now + *spec.sinks_in)
            }
            (_, Motion::Vehicle(spec)) => Some(now + *spec.wreck_stays),
            (MotionState::Aircraft(s), _) => {
                s.spin = DVec3::new(0.6 * b, 0.4 * c, 3.0 * strong(a));
                None
            }
            (MotionState::Helicopter(s), _) => {
                // Without the tail rotor the wreck turns about its mast.
                s.spin = DVec3::new(0.4 * b, 3.5 * strong(a), 0.4 * c);
                None
            }
            _ => Some(now),
        };
        unit.leaves = leaves;
        let cargo = std::mem::take(&mut unit.cargo);
        self.end(id, by);
        self.events.push(Event::Destroyed { unit: id, by });
        // What it carries is lost with it.
        self.events.extend(cargo.into_iter().map(|c| Event::Destroyed { unit: c.unit.id, by }));
    }

    /// Stops everything that a unit does, which another one may have caused.
    fn end(&mut self, id: UnitId, by: Option<UnitId>) {
        self.witness(id, by);
        let now = self.time();
        let unit = self.get_mut(id).unwrap();
        unit.destroyed = Some(now);
        unit.engagements.clear();
        (unit.target, unit.transfer) = (None, None);
        for e in &mut unit.equipment {
            (e.working, e.on, e.aim) = (false, false, None);
        }
        if matches!(unit.motion, MotionState::Missile(_) | MotionState::Torpedo(_) | MotionState::Buoy) {
            unit.leaves = Some(now);
        }
    }

    /// Destroys aircraft and helicopters that have crashed.
    fn crash(&mut self) {
        let crashed: Vec<UnitId> = self.units.iter().filter(|u| u.alive() && u.crash().is_some()).map(|u| u.id).collect();
        for id in crashed {
            self.destroy(id, None);
            self.wreck(id);
        }
    }

    /// Moves destroyed aircraft and helicopters by one step. Those that are tied to a deck go along with the ship.
    pub(crate) fn drop_wrecks(&mut self) {
        let mut down = vec![];
        let tied: Vec<(UnitId, Lashing)> = self.units.iter().filter(|u| u.destroyed.is_some()).filter_map(|u| Some((u.id, u.lashed()?))).collect();
        for (id, lash) in tied {
            let pose = self.get(lash.ship).and_then(Deck::of).map(|d| d.pose(&lash));
            let unit = self.get_mut(id).unwrap();
            let state = match &mut unit.motion {
                MotionState::Aircraft(s) => {
                    s.tied = s.tied.filter(|_| pose.is_some());
                    (&mut s.position, &mut s.attitude, &mut s.velocity, &mut s.crash)
                }
                MotionState::Helicopter(s) => {
                    s.lashed = s.lashed.filter(|_| pose.is_some());
                    (&mut s.position, &mut s.attitude, &mut s.velocity, &mut s.crash)
                }
                _ => continue,
            };
            match pose {
                Some(pose) => (*state.0, *state.1, *state.2) = pose,
                // Without the ship it falls into the sea.
                None => *state.3 = None,
            }
            (unit.position, unit.attitude, unit.velocity) = (*state.0, *state.1, *state.2);
        }
        for unit in self.units.iter_mut().filter(|u| u.destroyed.is_some() && u.lashed().is_none()) {
            let hit = match &mut unit.motion {
                MotionState::Aircraft(state) => {
                    let hit = fall(state, &self.terrain);
                    (unit.position, unit.velocity, unit.attitude) = (state.position, state.velocity, state.attitude);
                    hit
                }
                MotionState::Helicopter(state) => {
                    let hit = state.fall(&self.terrain);
                    (unit.position, unit.velocity, unit.attitude) = (state.position, state.velocity, state.attitude);
                    hit
                }
                _ => false,
            };
            if hit {
                down.push(unit.id);
            }
        }
        // The fall ends on a deck as well, and the wreck stays there.
        let decks = self.decks();
        let caught = |u: &Unit| {
            let low = u.position - DVec3::Y * u.kind.center.y;
            let falls = u.destroyed.is_some() && u.leaves.is_none() && matches!(u.motion, MotionState::Aircraft(_) | MotionState::Helicopter(_));
            falls && (u.lashed().is_some() || decks.iter().any(|d| d.is_touched(low)))
        };
        let landed: Vec<UnitId> = self.units.iter().filter(|u| caught(u)).map(|u| u.id).collect();
        for id in landed.into_iter().chain(down) {
            self.wreck(id);
        }
    }

    /// Ends the fall of an aircraft or a helicopter: it burns on land or on a deck for a while, or vanishes in the water.
    fn wreck(&mut self, id: UnitId) {
        let now = self.time();
        let u = self.get(id).unwrap();
        let low = u.position - DVec3::Y * u.kind.center.y;
        let lash = u.lashed().or_else(|| self.decks().iter().find(|d| d.is_touched(low)).map(|d| d.tie(u.position, u.attitude)));
        // What has met the side or the island of a ship falls on from there.
        let hangs = lash.is_none() && low.y > self.terrain.surface(low.x, low.z) + HANGING;
        let unit = self.get_mut(id).unwrap();
        let crash = if hangs { None } else { lash.map(|_| Crash::Ground).or(unit.crash()) };
        match &mut unit.motion {
            MotionState::Aircraft(s) => (s.velocity, s.spin, s.tied, s.crash) = (DVec3::ZERO, DVec3::ZERO, lash.map(Tied::new), crash),
            MotionState::Helicopter(s) => (s.velocity, s.spin, s.rotor, s.lashed, s.crash) = (DVec3::ZERO, DVec3::ZERO, 0.0, lash, crash),
            _ => return,
        }
        unit.velocity = DVec3::ZERO;
        let on_water = crash == Some(Crash::Water);
        unit.leaves = (!hangs).then_some(if on_water { now } else { now + WRECK_STAYS });
        let at = unit.position;
        self.events.push(Event::Exploded { at, radius: CRASH_RADIUS, on_water });
    }

    /// Removes units whose time is over.
    fn leave(&mut self) {
        let now = self.time();
        let faded = |u: &Unit| matches!(&u.kind.def.motion, Motion::Cloud(c) if now - u.born >= *c.lifetime);
        let clouds: Vec<UnitId> = self.units.iter().filter(|u| faded(u)).map(|u| u.id).collect();
        clouds.into_iter().for_each(|c| self.witness(c, None));
        let mines: Vec<(UnitId, DVec3)> = self.units.iter().filter(|u| matches!(u.motion, MotionState::Buoy) && u.destroyed.is_some()).map(|u| (u.id, u.position)).collect();
        self.strike_mines(&mines);
        let events = &mut self.events;
        self.units.retain(|u| {
            let gone = faded(u) || u.leaves.is_some_and(|t| now >= t);
            if gone {
                events.push(Event::Gone { unit: u.id, at: u.position });
            }
            !gone
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::Controls;
    use crate::kind::Kinds;
    use crate::rotor::Wish;
    use crate::{Command, Order};
    use kazakiri_data::Mission;

    #[test]
    fn wrecks_lie_on_a_deck_until_the_ship_sinks() {
        let text = "name = 'Test'\nmap = 'test:sea'\nplayer = 'bird'\n[sides.blue]\nname = 'Blue'\ncolor = '#0000ff'\n[units.carrier]\nunit = 'std:carrier'\nside = 'blue'\nstart = { at = [0, 0], speed = '28kt' }\norders = { route = 'way' }\n[routes.way]\npoints = [[0, 60000]]\nspeed = '28kt'\n";
        let stand = |name: &str, kind: &str, place: &str| format!("[units.{name}]\nunit = 'std:{kind}'\nside = 'blue'\nstart = {{ deck = {{ ship = 'carrier', place = '{place}' }} }}\n");
        let text = [text.into(), stand("bird", "helicopter", "pad_1"), stand("high", "helicopter", "pad_3"), stand("jet", "interceptor", "park_7")].concat();
        let mut library = kazakiri_testing::library();
        library.maps.insert("test:sea".into(), kazakiri_testing::entry("name = 'Sea'\nsize = '200km'"));
        library.missions.insert("test:deck".into(), kazakiri_testing::entry::<Mission>(&text));
        let mut w = World::new(&library, &Kinds::new(&library).unwrap(), &"test:deck".into(), 1).unwrap();
        let run = |w: &mut World, seconds: f64| (0..(seconds / STEP) as usize).for_each(|_| w.step(&[]));
        let [ship, bird, high, jet] = ["carrier", "bird", "high", "jet"].map(|n| w.find(n).unwrap().id);
        let place = |w: &World, id: UnitId| Deck::of(w.get(ship).unwrap()).unwrap().local(w.get(id).unwrap().position);

        w.step(&[Command { unit: high, order: Order::Fly(Controls { wish: Wish { climb: 1.0, ..Wish::HOVER }, ..Controls::default() }) }]);
        run(&mut w, 8.0);
        assert!(w.get(high).unwrap().flies());
        let before = [bird, jet].map(|id| place(&w, id));
        [bird, high, jet].into_iter().for_each(|id| w.destroy(id, None));
        run(&mut w, 20.0);
        for (id, before) in [bird, jet].into_iter().zip(before) {
            assert!(place(&w, id).distance(before) < 0.3, "from {before:.1} to {:.1}", place(&w, id));
        }
        let fallen = place(&w, high);
        assert!((17.0..23.0).contains(&fallen.y) && w.get(high).unwrap().lashed().is_some(), "it lies at {fallen:.1}");
        // One that has met the island falls down beside it.
        let above = Deck::of(w.get(ship).unwrap()).unwrap().world(DVec3::new(37.0, 40.0, 160.0));
        w.put(high, above, DVec3::ZERO);
        w.get_mut(high).unwrap().leaves = None;
        w.wreck(high);
        run(&mut w, 1.0);
        assert!((5.0..39.0).contains(&w.get(high).unwrap().position.y), "at {:.1}", w.get(high).unwrap().position);
        w.destroy(ship, None);
        run(&mut w, 8.0);
        assert!([bird, high, jet].iter().all(|id| w.get(*id).is_none_or(|u| u.lashed().is_none() && u.position.y < 5.0)));
    }
}
