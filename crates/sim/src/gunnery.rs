//! What weapons with a turret are laid on: the flight of shells, the line of sight of a human, and guns fired by hand.

use crate::air::{self, GRAVITY};
use crate::damage::first;
use crate::event::Refusal;
use crate::flight::STEP;
use crate::kind::Hull;
use crate::picture::ContactId;
use crate::unit::{EquipmentState, MotionState, Unit, UnitId};
use crate::weapons::{GUN_ERROR, LAUNCHER_ERROR, hit_chance, points_at, turret};
use crate::world::World;
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::unit::component::Gun;
use kazakiri_data::unit::{Component, Motion};
use kazakiri_terrain::Terrain;

/// Largest error of direction with which a cannon fires. The shell itself leaves exactly along the solution.
const CANNON_ERROR: f64 = 0.01;
/// Time for which a weapon stays with the human who has used it.
const CLAIM: f64 = 5.0;
/// Distance of the point on a line of sight that meets nothing.
const FAR: f64 = 30_000.0;
/// Steps in which the flight of a shell to its target is calculated, as long as it keeps its speed.
const STRIDES: f64 = 20.0;
/// Way of a shell between two looks at the ground below it.
const SAMPLE: f64 = 20.0;
/// Largest angle between the barrel and the line to the target.
const STEEPEST: f64 = 0.8;
/// Chance to hit below which a unit counts as out of the line of fire.
const NEGLIGIBLE: f64 = 1e-4;

/// Place that a weapon is laid on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    /// The contact there, or `None` for a point on the line of sight.
    pub contact: Option<ContactId>,
    pub at: DVec3,
    pub velocity: DVec3,
}

/// How a weapon has to point to hit a mark.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bearing {
    pub azimuth: f64,
    pub elevation: f64,
    /// The same as a direction in world axes.
    pub direction: DVec3,
    /// Time of flight of a shell.
    pub time: f64,
}

/// Properties of a shell that decide about its flight.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shell {
    /// Speed that the cannon gives to it.
    speed: f64,
    drag: f64,
    lifetime: f64,
}

/// Where a gun or launcher points, for the display.
#[derive(Clone, Copy, Debug)]
pub struct Lay {
    /// Place and direction of the barrel now, in world axes.
    pub from: DVec3,
    pub direction: DVec3,
    /// Contact that the weapon follows; `None` while it is laid on a point of the line of sight or at rest.
    pub target: Option<ContactId>,
    /// Expected place of the target now, or the point; `None` at rest.
    pub at: Option<DVec3>,
    /// Where a shell or round that leaves the barrel now would strike: at the distance of the target, or at land or water before it. Other launchers have none.
    pub impact: Option<DVec3>,
    /// The weapon works, is loaded, and the time since the last shot is over.
    pub ready: bool,
    /// The barrel has reached the direction in which it hits.
    pub settled: bool,
}

/// Flight within a vertical plane, along an axis and across it.
#[derive(Clone, Copy)]
struct Path {
    at: DVec2,
    velocity: DVec2,
    time: f64,
}

/// What acts on a shell in the plane of its flight.
struct Fall {
    /// Height above the sea of the origin.
    altitude: f64,
    /// Direction of the sky in the plane.
    up: DVec2,
    drag: f64,
}

impl Fall {
    fn advance(&self, path: &mut Path, time: f64) {
        let density = air::at(self.altitude + (path.at + path.velocity * (time / 2.0)).dot(self.up)).density;
        let pull = |v: DVec2| -v * (0.5 * density * self.drag * v.length()) - self.up * GRAVITY;
        let middle = path.velocity + pull(path.velocity) * (time / 2.0);
        path.at += middle * time;
        path.velocity += pull(middle) * time;
        path.time += time;
    }

    /// Offset across the axis and time at which a shell has gone a way along it, or `None` if it does not get so far.
    fn arrive(&self, velocity: DVec2, way: f64) -> Option<(f64, f64)> {
        let mut path = Path { at: DVec2::ZERO, velocity, time: 0.0 };
        let stride = way / velocity.x / STRIDES;
        for _ in 0..STRIDES as usize * 8 {
            if path.velocity.x < 1.0 {
                return None;
            }
            let left = way - path.at.x;
            if path.velocity.x * stride < left {
                self.advance(&mut path, stride);
                continue;
            }
            let last = left / path.velocity.x;
            self.advance(&mut path, last);
            // The world moves shells in steps that use the speed at the end of each.
            let at = path.at + (path.velocity - velocity) * (STEP / 2.0);
            let rest = (way - at.x) / path.velocity.x;
            return Some((at.y + path.velocity.y * rest, path.time + rest));
        }
        None
    }
}

/// Direction in which a cannon has to fire so that the falling shell meets a moving mark, and the time of its flight. `None` if it cannot get there on a flat path.
fn solve(shell: &Shell, from: DVec3, carrier: DVec3, mark: &Mark) -> Option<(DVec3, f64)> {
    let start = from.distance(mark.at).max(1.0);
    let slowing = 0.5 * air::at(from.y).density * shell.drag * start;
    let mut time = start / shell.speed * if slowing > 1e-6 { (slowing.min(3.0).exp() - 1.0) / slowing } else { 1.0 };
    let mut lift = (0.5 * GRAVITY * time * time / start).min(STEEPEST / 2.0);
    let mut last: Option<(f64, f64)> = None;
    for _ in 0..12 {
        let line = mark.at + mark.velocity * time - from;
        let way = line.length().max(1.0);
        let ahead = line / way;
        let level = ahead.x.hypot(ahead.z);
        let across = DVec3::Y * level - ahead.with_y(0.0).normalize_or_zero() * ahead.y;
        let out = ahead * lift.cos() + across * lift.sin();
        // The shell keeps the velocity of the unit that fires it.
        let along = carrier.dot(out);
        let square = shell.speed.powi(2) - carrier.length_squared() + along * along;
        if square <= 0.0 {
            return None;
        }
        let total = along + square.sqrt();
        let fall = Fall { altitude: from.y, up: DVec2::new(ahead.y, level), drag: shell.drag };
        let (miss, arrival) = fall.arrive(DVec2::from_angle(lift) * total, way)?;
        let late = (arrival - time) * mark.velocity.length();
        time = arrival;
        if miss.abs().max(late.abs()) < 0.1 + 5e-5 * way {
            return (time <= shell.lifetime).then(|| ((out * total - carrier) / shell.speed, time));
        }
        // Raising the barrel helps less and less toward the longest range.
        let gain = last.filter(|(l, _)| (lift - l).abs() > 1e-7).map_or(way, |(l, m)| (miss - m) / (lift - l));
        if gain < way * 0.1 {
            return None;
        }
        last = Some((lift, miss));
        lift -= miss / gain;
        if lift.abs() > STEEPEST {
            return None;
        }
    }
    None
}

/// Way along a line at which it enters a box, or `None` if it passes beside or behind.
fn enters(hull: &Hull, from: DVec3, direction: DVec3) -> Option<f64> {
    let (a, b) = ((hull.low - from) / direction, (hull.high - from) / direction);
    let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
    (near <= far && far > 0.0).then_some(near.max(0.0))
}

/// Way along a line, up to a limit, at which it meets land.
fn meets_land(terrain: &Terrain, from: DVec3, direction: DVec3, limit: f64) -> Option<f64> {
    /// Slope of ordinary mountains.
    const STEEP: f64 = 4.0;
    let below = |way: f64| {
        let p = from + direction * way;
        p.y - terrain.ground(p.x, p.z)
    };
    let (mut before, mut way) = (0.0, 0.0);
    while way < limit && (direction.y < 0.0 || from.y + direction.y * way <= terrain.top) {
        let free = below(way);
        if free <= 0.0 {
            return Some(before + first(way - before, |w| below(before + w) <= 0.0));
        }
        before = way;
        way += (free / STEEP).max(1.0 + way * 0.004);
    }
    None
}

impl Unit {
    /// Place relative to the center and attitude relative to the hull of a mount of a component, as its turret has turned it.
    ///
    /// A turret turns sideways about the pivot of the turret that carries it, or about its own, and up about its own.
    pub(crate) fn pose(&self, component: usize, mount: usize) -> (DVec3, DQuat) {
        let (e, state) = (&self.kind.equipment[component], &self.equipment[component]);
        let mount = &e.mounts[mount];
        let rest = mount.turned(0.0, 0.0).inverse();
        let axis = e.base.map_or(e.pivot, |b| self.kind.equipment[b].pivot);
        let raised = e.pivot + mount.turned(0.0, state.elevation) * rest * (mount.at - e.pivot);
        (axis + mount.turned(state.azimuth, 0.0) * rest * (raised - axis), mount.turned(state.azimuth, state.elevation))
    }

    /// Place and direction in the world of a component now: of the mount that a launcher uses next, of the barrel of a gun, or of an antenna.
    pub fn muzzle(&self, component: usize) -> (DVec3, DVec3) {
        let mount = self.kind.equipment[component].next_mount(self.equipment[component].count).unwrap_or(0);
        let (place, turn) = self.pose(component, mount);
        (self.place(place), self.attitude * turn * DVec3::NEG_Z)
    }

    /// Place in the world from which a component aims: the middle of all its mounts.
    fn aims_from(&self, component: usize) -> DVec3 {
        let mounts = self.kind.equipment[component].mounts.len();
        self.place((0..mounts).map(|m| self.pose(component, m).0).sum::<DVec3>() / mounts as f64)
    }

    /// Bearing of a component along a direction in the world.
    fn bearing_along(&self, component: usize, direction: DVec3, time: f64) -> Bearing {
        let mount = &self.kind.equipment[component].mounts[0];
        let (azimuth, elevation) = mount.angles(mount.at + self.attitude.inverse() * direction);
        Bearing { azimuth, elevation, direction, time }
    }
}

impl EquipmentState {
    /// Whether a human uses the weapon, so that the fire control leaves it alone.
    pub(crate) fn held(&self, now: f64) -> bool {
        self.trigger || now < self.claimed
    }
}

impl World {
    /// What a launcher fires if it is a cannon: it has a turret and a speed, and its missile has no engine.
    pub(crate) fn shell(&self, spec: &Component) -> Option<Shell> {
        let Component::Launcher(l) = spec else { return None };
        if l.turret.is_none() || *l.speed <= 0.0 {
            return None;
        }
        match &self.kinds.get(&l.unit).ok()?.def.motion {
            Motion::Missile(m) if m.stages.is_empty() => Some(Shell { speed: *l.speed, drag: m.drag, lifetime: *m.lifetime }),
            _ => None,
        }
    }

    /// Place of a contact as a unit knows it, or else the place that the human in the unit looks at.
    pub(crate) fn mark(&self, unit: &Unit, target: Option<ContactId>) -> Option<Mark> {
        let contact = target.and_then(|t| self.contact(unit, t)).map(|c| Mark { contact: Some(c.id), at: c.at(self.time()), velocity: c.velocity });
        contact.or_else(|| unit.focus.filter(|_| unit.manned).map(|at| Mark { contact: None, at, velocity: DVec3::ZERO }))
    }

    /// How a component has to point at a mark, or `None` if its shells do not reach it.
    pub(crate) fn bearing(&self, unit: &Unit, component: usize, mark: &Mark) -> Option<Bearing> {
        let Some(shell) = self.shell(&unit.kind.equipment[component].spec) else { return Some(self.straight(unit, component, mark)) };
        let (direction, time) = solve(&shell, unit.aims_from(component), unit.velocity, mark)?;
        Some(unit.bearing_along(component, direction, time))
    }

    /// Bearing of the straight line to a mark.
    pub(crate) fn straight(&self, unit: &Unit, component: usize, mark: &Mark) -> Bearing {
        unit.bearing_along(component, (mark.at - unit.aims_from(component)).normalize_or(unit.forward()), 0.0)
    }

    /// Whether a weapon with a turret can point along a bearing and has turned far enough to fire.
    pub(crate) fn settled(&self, unit: &Unit, component: usize, bearing: &Bearing) -> bool {
        let spec = &unit.kind.equipment[component].spec;
        let error = match spec {
            Component::Gun(_) => GUN_ERROR,
            _ if self.shell(spec).is_some() => CANNON_ERROR,
            _ => LAUNCHER_ERROR,
        };
        self.allows(unit, component, bearing) && points_at(unit, component, bearing, error)
    }

    /// Whether nothing solid lies on the way of a shell to its mark.
    pub(crate) fn flies_clear(&self, unit: &Unit, component: usize, mark: &Mark) -> bool {
        let e = &unit.kind.equipment[component];
        let Some((shell, b)) = self.shell(&e.spec).zip(self.bearing(unit, component, mark)) else { return true };
        let from = unit.aims_from(component);
        // The last metres are over the ground on which the target stands.
        let way = (mark.at + mark.velocity * b.time - from).with_y(0.0).length() - SAMPLE;
        self.strike(from, unit.velocity + b.direction * shell.speed, &shell, way).1
    }

    /// Follows a shell until it has gone a horizontal way or meets the surface before. The second value tells whether it got so far.
    fn strike(&self, from: DVec3, velocity: DVec3, shell: &Shell, way: f64) -> (DVec3, bool) {
        let ahead = velocity.with_y(0.0).normalize_or(DVec3::NEG_Z);
        let place = |p: &Path| from + ahead * p.at.x + DVec3::Y * p.at.y;
        let free = |p: DVec3| p.y - self.terrain.surface(p.x, p.z);
        let fall = Fall { altitude: from.y, up: DVec2::Y, drag: shell.drag };
        let mut path = Path { at: DVec2::ZERO, velocity: DVec2::new(velocity.dot(ahead), velocity.y), time: 0.0 };
        while path.time < shell.lifetime && path.at.x < way {
            let before = path;
            let time = SAMPLE / path.velocity.length().max(1.0);
            fall.advance(&mut path, time);
            let (a, b) = (place(&before), place(&path));
            let end = if path.at.x > way { (way - before.at.x) / (path.at.x - before.at.x) } else { 1.0 };
            if free(a.lerp(b, end)) <= 0.0 {
                return (a.lerp(b, first(end, |t| free(a.lerp(b, t)) <= 0.0)), false);
            }
            if end < 1.0 {
                return (a.lerp(b, end), true);
            }
        }
        (place(&path), path.at.x >= way)
    }

    /// Place that a line of sight from a unit meets on land, water or a hull, or a point far away on it.
    ///
    /// It works like a rangefinder and uses the true positions. The line begins at the mount "sight" of the model, else at the mount "eye", else at the top of the body.
    fn sighted(&self, unit: &Unit, direction: DVec3) -> DVec3 {
        let mounts = unit.kind.model.as_ref().map(|m| &m.mounts);
        let eye = mounts.and_then(|m| m.get("sight").or_else(|| m.get("eye"))).map_or(DVec3::Y * unit.kind.hull.high.y, |m| m.at - unit.kind.center);
        let from = unit.place(eye);
        let sea = if direction.y < 0.0 { (-from.y / direction.y).max(0.0) } else { FAR };
        let mut way = sea.min(FAR);
        way = meets_land(&self.terrain, from, direction, way).unwrap_or(way);
        for other in self.units.iter().filter(|o| o.alive() && o.id != unit.id && !matches!(o.motion, MotionState::Cloud)) {
            let entry = enters(&other.kind.hull, other.local(from), other.attitude.inverse() * direction);
            way = way.min(entry.unwrap_or(FAR));
        }
        from + direction * way
    }

    /// Looks again along the line of sight of a human, because the unit and the world have moved.
    pub(crate) fn refocus(&mut self, id: UnitId) {
        let unit = self.get(id).unwrap();
        let focus = unit.sight.filter(|_| unit.manned).map(|d| self.sighted(unit, d));
        self.get_mut(id).unwrap().focus = focus;
    }

    /// Sets the line of sight of a human. The weapon that was used last stays with the human as long as such orders arrive.
    pub(crate) fn look_along(&mut self, id: UnitId, direction: Option<DVec3>) {
        let now = self.time();
        let unit = self.get_mut(id).unwrap();
        unit.sight = direction.and_then(|d| d.try_normalize());
        let used = unit.equipment.iter_mut().filter(|e| e.claimed > now).max_by(|a, b| a.claimed.total_cmp(&b.claimed));
        if let Some(e) = used.filter(|_| unit.sight.is_some()) {
            e.claimed = now + CLAIM;
        }
        self.refocus(id);
    }

    /// Takes a weapon from the fire control for a while.
    pub(crate) fn claim(&mut self, id: UnitId, component: usize) {
        let now = self.time();
        if let Some(unit) = self.get_mut(id).filter(|u| u.manned) {
            unit.equipment[component].claimed = now + CLAIM;
        }
    }

    /// Pulls or releases the trigger of a gun, and tells why it stays silent. Only a human in the unit has a trigger.
    pub(crate) fn pull(&mut self, id: UnitId, component: usize, pulled: bool) -> Result<(), Refusal> {
        self.claim(id, component);
        let unit = self.get_mut(id).unwrap();
        let before = std::mem::replace(&mut unit.equipment[component].trigger, pulled && unit.manned);
        if !pulled || before {
            return Ok(());
        }
        let unit = self.get(id).unwrap();
        match self.can_fire(unit, component) {
            // The gun fires as soon as it has turned.
            Err(Refusal::NotReady) => Ok(()),
            other => other,
        }
    }

    /// Whether a gun would fire now if a human pulled its trigger.
    pub(crate) fn can_fire(&self, unit: &Unit, component: usize) -> Result<(), Refusal> {
        let Some(Component::Gun(gun)) = unit.kind.equipment.get(component).map(|e| &e.spec) else { return Err(Refusal::Unknown) };
        let state = &unit.equipment[component];
        if !unit.alive() || !state.active() {
            return Err(Refusal::Broken);
        }
        if state.count == 0 {
            return Err(Refusal::Empty);
        }
        let mark = self.mark(unit, unit.target).ok_or(Refusal::NoTarget)?;
        if mark.contact.is_some() && unit.position.distance(mark.at) > *gun.range {
            return Err(Refusal::TooFar);
        }
        let settled = self.bearing(unit, component, &mark).is_some_and(|b| self.settled(unit, component, &b));
        if self.time() < state.ready || !settled { Err(Refusal::NotReady) } else { Ok(()) }
    }

    /// Fires the guns whose triggers are held. The rounds hit whatever is in the line of fire.
    pub(crate) fn fire_by_hand(&mut self, id: UnitId) {
        let unit = self.get(id).unwrap();
        let kind = unit.kind.clone();
        let Some(mark) = self.mark(unit, unit.target) else { return };
        for (i, e) in kind.equipment.iter().enumerate() {
            let Component::Gun(gun) = &e.spec else { continue };
            let unit = self.get(id).unwrap();
            if !unit.equipment[i].trigger || self.can_fire(unit, i).is_err() {
                continue;
            }
            let muzzle = unit.muzzle(i).0;
            let targets = self.in_line(unit, gun, muzzle, mark.at);
            let rounds = self.spend(id, i, gun, mark.at);
            let mut hits = vec![0; targets.len()];
            for _ in 0..rounds {
                // What is nearer catches a round before the others.
                if let Some(n) = (0..targets.len()).find(|n| self.random.roll() < targets[*n].1) {
                    hits[n] += 1;
                }
            }
            for ((target, _), hits) in targets.into_iter().zip(hits).filter(|(_, hits)| *hits > 0) {
                self.hit(target, hits, gun, muzzle, id);
            }
        }
    }

    /// Units that rounds along a line can hit, the nearest first, with the chance of every round.
    fn in_line(&self, unit: &Unit, gun: &Gun, muzzle: DVec3, toward: DVec3) -> Vec<(UnitId, f64)> {
        let line = (toward - muzzle).normalize_or(unit.forward());
        let mut all: Vec<(f64, UnitId, f64)> = vec![];
        for other in self.units.iter().filter(|o| o.alive() && o.id != unit.id && !matches!(o.motion, MotionState::Cloud) && o.launch.is_none_or(|l| l.by != unit.id)) {
            let way = (other.position - muzzle).dot(line);
            if way <= 0.0 || other.distance(muzzle) > *gun.range {
                continue;
            }
            let chance = hit_chance(gun, muzzle, muzzle + line * way, other);
            if chance > NEGLIGIBLE && !self.terrain.blocks(muzzle, other.position.with_y(other.position.y.max(self.terrain.surface(other.position.x, other.position.z) + 1.0))) {
                all.push((way, other.id, chance));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        all.into_iter().map(|(_, id, chance)| (id, chance)).collect()
    }

    /// Where a gun or a launcher with a turret points and what it is laid on; `None` for everything else.
    pub fn lay(&self, unit: UnitId, component: usize) -> Option<Lay> {
        let unit = self.get(unit)?;
        let e = unit.kind.equipment.get(component).filter(|e| matches!(e.spec, Component::Gun(_) | Component::Launcher(_)))?;
        turret(&unit.kind, component)?;
        let state = &unit.equipment[component];
        let (from, direction) = unit.muzzle(component);
        let mark = self.mark(unit, state.aim.or(unit.target.filter(|_| unit.manned)));
        let bearing = mark.and_then(|m| self.bearing(unit, component, &m));
        let way = |m: Mark| (m.at + m.velocity * bearing.map_or(0.0, |b| b.time) - from).with_y(0.0).length();
        let impact = match (&e.spec, self.shell(&e.spec)) {
            (_, Some(shell)) => Some(self.strike(from, unit.velocity + direction * shell.speed, &shell, mark.map_or(f64::INFINITY, way)).0),
            (Component::Gun(g), None) => {
                let mut limit = mark.map_or(*g.range, |m| m.at.distance(from));
                if direction.y < 0.0 {
                    limit = limit.min((-from.y / direction.y).max(0.0));
                }
                Some(from + direction * meets_land(&self.terrain, from, direction, limit).unwrap_or(limit))
            }
            _ => None,
        };
        Some(Lay {
            from,
            direction,
            target: mark.and_then(|m| m.contact),
            at: mark.map(|m| m.at),
            impact,
            ready: unit.alive() && state.active() && state.count > 0 && self.time() >= state.ready,
            settled: bearing.is_some_and(|b| self.settled(unit, component, &b)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Moves a shell like the world does and returns its closest distance to a moving mark.
    fn miss(shell: &Shell, from: DVec3, carrier: DVec3, mark: &Mark) -> f64 {
        let (direction, time) = solve(shell, from, carrier, mark).expect("a solution");
        let (mut p, mut v, mut closest) = (from, carrier + direction * shell.speed, f64::MAX);
        for i in 1..=(time / STEP) as usize + 5 {
            v -= (v * (0.5 * air::at(p.y).density * shell.drag * v.length()) + DVec3::Y * GRAVITY) * STEP;
            // Both move during the step, so that their distance is measured in the frame of the mark.
            let before = p - mark.at - mark.velocity * ((i - 1) as f64 * STEP);
            p += v * STEP;
            let after = p - mark.at - mark.velocity * (i as f64 * STEP);
            let along = (-before.dot(after - before) / (after - before).length_squared()).clamp(0.0, 1.0);
            closest = closest.min(before.lerp(after, along).length());
        }
        closest
    }

    #[test]
    fn shells_meet_marks_at_rest_and_in_motion() {
        let naval = Shell { speed: 800.0, drag: 1.2e-4, lifetime: 90.0 };
        let tank = Shell { speed: 1500.0, drag: 0.5e-4, lifetime: 20.0 };
        let mark = |at: [f64; 3], velocity: [f64; 3]| Mark { contact: None, at: at.into(), velocity: velocity.into() };
        for (shell, m) in [
            (naval, mark([0.0, 4.0, -10_000.0], [0.0; 3])),
            (naval, mark([6000.0, 4.0, 0.0], [0.0, 0.0, 12.9])),
            (naval, mark([-3000.0, 2500.0, -4000.0], [200.0, 0.0, 30.0])),
            (tank, mark([0.0, 1.0, -2000.0], [15.0, 0.0, 0.0])),
            (tank, mark([300.0, 250.0, -900.0], [0.0; 3])),
            (tank, mark([5.0, 1.0, -40.0], [0.0; 3])),
        ] {
            let way = m.at.length();
            let miss = miss(&shell, DVec3::new(0.0, 10.0, 0.0), DVec3::new(9.0, 0.0, -9.0), &m);
            assert!(miss < 0.3 + 1e-4 * way, "misses {m:?} by {miss:.2} m");
        }
    }

    #[test]
    fn marks_beyond_the_reach_have_no_solution() {
        let mortar = Shell { speed: 200.0, drag: 0.0, lifetime: 90.0 };
        // A shell flies 4079 m at most without drag, and needs 45 degrees for it.
        let at = |way: f64| solve(&mortar, DVec3::ZERO, DVec3::ZERO, &Mark { contact: None, at: DVec3::NEG_Z * way, velocity: DVec3::ZERO });
        assert!(at(3500.0).is_some() && at(4300.0).is_none() && at(20_000.0).is_none());
        let short = Shell { lifetime: 5.0, ..mortar };
        assert!(solve(&short, DVec3::ZERO, DVec3::ZERO, &Mark { contact: None, at: DVec3::NEG_Z * 2000.0, velocity: DVec3::ZERO }).is_none(), "it destroys itself on the way");
    }

    #[test]
    fn lines_enter_boxes_from_any_side() {
        let hull = Hull { low: DVec3::new(-1.0, 0.0, -5.0), high: DVec3::new(1.0, 2.0, 5.0) };
        assert_eq!(enters(&hull, DVec3::new(10.0, 1.0, 0.0), DVec3::NEG_X), Some(9.0));
        assert_eq!(enters(&hull, DVec3::new(0.0, 1.0, 0.0), DVec3::NEG_X), Some(0.0));
        assert_eq!(enters(&hull, DVec3::new(10.0, 3.0, 0.0), DVec3::NEG_X), None);
        assert_eq!(enters(&hull, DVec3::new(-10.0, 1.0, 0.0), DVec3::NEG_X), None);
    }
}
