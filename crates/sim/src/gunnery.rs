//! What guns and weapons with a turret are laid on: marks, the line of sight of a human, and what lies in the way.

use crate::ballistics::{Flight, Path, Shell, solve};
use crate::damage::first;
use crate::event::Refusal;
use crate::kind::Hull;
use crate::lob::lob;
use crate::picture::{Contact, ContactId};
use crate::unit::{EquipmentState, MotionState, Unit, UnitId};
use crate::vehicle::block::{Block, flat};
use crate::weapons::{Drop, GUN_ERROR, LAUNCHER_ERROR, points_at, turret};
use crate::world::World;
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::unit::component::{Lob, Turret};
use kazakiri_data::unit::{Class, Component};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::line::distance_to_segment;

/// Largest error of direction with which a cannon fires. The shell itself leaves exactly along the solution.
const CANNON_ERROR: f64 = 0.01;
/// Time for which a weapon stays with the human who has used it.
const CLAIM: f64 = 5.0;
/// Distance of the point on a line of sight that meets nothing.
const FAR: f64 = 30_000.0;
/// Distance on a line of sight from which it counts as meeting nothing, which is a little less because the unit moves on between two looks.
const SKY: f64 = 0.99 * FAR;
/// Shortest distance of a mark from the pivot of a turret, as a multiple of the largest offset of its barrel. Weapons are laid on nearer ones as if they were there.
const NEAREST: f64 = 3.0;
/// Time of flight for which the path of a shell counts as straight.
const SAMPLE: f64 = 0.1;
/// Height above the highest land of the map that nothing on the ground reaches.
const TALLEST: f64 = 400.0;
/// Lowest height above the surface at which weapons aim at a contact.
const LOWEST: f64 = 0.8;
/// Depth in metres at which land in the way of a torpedo is looked for.
const RUNNING: f64 = 5.0;
/// Distance before a contact at which its hull begins.
const BESIDE: f64 = 3.0;
/// Way of a missile after which it has sunk the most, and how far.
const SINK: [f64; 2] = [20.0, 0.3];
/// Distance before a point on the ground, in metres and as a share of the way, from which a shell counts as short of it.
const SHORT: [f64; 2] = [10.0, 0.03];
/// Way behind the target in which automatic fire still spares others, as a share of the distance.
const BEHIND: f64 = 0.2;
/// Angle around the line of fire in which automatic fire spares others, as a multiple of the spread and of the laying error of the gun.
const SPARED: [f64; 2] = [3.0, 0.5];

/// Place that a weapon is laid on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    /// The contact there, or `None` for a point on the line of sight.
    pub contact: Option<ContactId>,
    pub at: DVec3,
    pub velocity: DVec3,
}

impl Mark {
    /// A place without a contact.
    pub fn place(at: DVec3) -> Mark {
        Mark { contact: None, at, velocity: DVec3::ZERO }
    }
}

/// How a weapon has to point to hit a mark.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bearing {
    pub azimuth: f64,
    pub elevation: f64,
    /// Place in the world on the line of the barrel at its pivot, which does not depend on where the barrel points now.
    pub from: DVec3,
    /// The same as a direction in world axes.
    pub direction: DVec3,
    /// Time of flight of a shell or round.
    pub time: f64,
    /// Share of its speed with which a shell leaves in a high arc, or `None` on a flat path.
    pub charge: Option<f64>,
}

/// Where a gun or launcher points, for the display.
#[derive(Clone, Copy, Debug)]
pub struct Lay {
    /// Place and direction of the barrel now, in world axes. Several barrels count as one in their middle.
    pub from: DVec3,
    pub direction: DVec3,
    /// Contact that the weapon follows; `None` while it is laid on a point of the line of sight or at rest, and for fixed guns.
    pub target: Option<ContactId>,
    /// Expected place of the target now, or the point; `None` at rest and for fixed guns.
    pub at: Option<DVec3>,
    /// Where a shell or round that leaves the barrel now would strike: at the distance of the target, or at land or water before it. Without a target it is `None` if the flight ends in the air. Other launchers have none.
    pub impact: Option<DVec3>,
    /// Land, water or a building stops the shell, the rounds or a missile that flies straight before the target, which lies within their reach.
    pub blocked: bool,
    /// The target or the point lies farther away than the shell or the rounds get. A line of sight that meets nothing has no such point.
    pub beyond: bool,
    /// The weapon works, is loaded, and the time since the last shot is over.
    pub ready: bool,
    /// The barrel has reached the direction in which it hits. Fixed guns always have.
    pub settled: bool,
    /// The turret cannot turn or rise as far as that direction.
    pub outside: bool,
    /// Expected time of flight and precision of a shell in a high arc.
    pub arc: Option<Arc>,
    /// Fall of a bomb or flight of a rocket that would leave now.
    pub drop: Option<Drop>,
}

/// What is expected of a shot in a high arc.
#[derive(Clone, Copy, Debug)]
pub struct Arc {
    /// Time of flight in seconds.
    pub time: f64,
    /// Radius around the target within which about two thirds of the shots fall, as far as they miss in one direction.
    pub radius: f64,
}

/// Where a gun or a cannon has to be aimed at a moving contact.
#[derive(Clone, Copy, Debug)]
pub struct Lead {
    /// Expected place of the contact when what is fired now arrives there.
    pub at: DVec3,
    /// Place at the same distance at which a human has to look, so that a weapon with a turret hits the contact. It lies higher than the contact before the sky, where no distance is measured for which the barrel would be raised.
    pub look: DVec3,
    /// Direction in world axes in which the barrel has to point, to be compared with `Lay::direction`.
    pub direction: DVec3,
    /// Time of its flight in seconds.
    pub time: f64,
}

/// Buildings that can stop what a unit fires at a contact.
#[derive(Default)]
struct Walls {
    /// Those that do not belong to the own side, whose buildings let shells pass.
    foreign: Vec<Block>,
    /// The same and those of the own side, which rounds of guns hit as well.
    all: Vec<Block>,
}

impl Walls {
    fn against(&self, weapon: &Component) -> &[Block] {
        if matches!(weapon, Component::Gun(_)) { &self.all } else { &self.foreign }
    }
}

/// How a calculated flight ends.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum End {
    /// It has gone the whole way.
    Arrived,
    /// The surface or a building is in the way.
    Stopped,
    /// The lifetime is over before.
    Spent,
}

/// Place and time in seconds at which a calculated flight ends.
pub(crate) struct Strike {
    pub at: DVec3,
    pub time: f64,
    pub end: End,
}

/// Height above the center of a class at which weapons aim when land covers the center.
fn upper_part(class: Class) -> f64 {
    match class {
        Class::Vehicle => 0.8,
        Class::Structure => 1.2,
        Class::Ship => 4.0,
        Class::Submarine => 2.0,
        Class::Aircraft | Class::Missile | Class::Torpedo | Class::Mine | Class::Shell | Class::Decoy => 0.0,
    }
}

/// Way along a line at which it enters a box, or `None` if it passes beside or behind.
fn enters(hull: &Hull, from: DVec3, direction: DVec3) -> Option<f64> {
    hull.passage(from, direction).filter(|[_, leaves]| *leaves > 0.0).map(|[enters, _]| enters.max(0.0))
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
        let (mount, pivot) = (self.mount(component, mount), self.pivot(component));
        let rest = mount.turned(0.0, 0.0).inverse();
        let axis = e.base.map_or(pivot, |b| self.pivot(b));
        let raised = pivot + mount.turned(0.0, state.elevation) * rest * (mount.at - pivot);
        (axis + mount.turned(state.azimuth, 0.0) * rest * (raised - axis), mount.turned(state.azimuth, state.elevation))
    }

    /// Place that is chosen without a contact, for a launcher that releases at places.
    pub(crate) fn spot_for(&self, component: usize) -> Option<DVec3> {
        self.spot.filter(|_| matches!(&self.kind.equipment[component].spec, Component::Launcher(l) if l.releases_at_places()))
    }

    /// Place and direction in the world of a component now: of the mount that a launcher uses next, of the middle between the barrels of a gun, or of an antenna.
    pub fn muzzle(&self, component: usize) -> (DVec3, DVec3) {
        let e = &self.kind.equipment[component];
        let mounts = if matches!(e.spec, Component::Gun(_)) { 0..e.mounts.len() } else { e.next_mount(self.equipment[component].count).map_or(0..1, |m| m..m + 1) };
        let (count, turn) = (mounts.len() as f64, self.pose(component, mounts.start).1);
        let place = mounts.map(|m| self.pose(component, m).0).sum::<DVec3>() / count;
        (self.place(place), self.attitude * turn * DVec3::NEG_Z)
    }

    /// Place in the world from which a component aims at a point, and the point itself, moved out of the reach of the barrel.
    ///
    /// The line of the barrel begins beside the pivot, as far aside as the middle of the mounts lies, because the length of the barrel does not change its direction. How that place turns with the component is solved together with the direction.
    fn aims_from(&self, component: usize, at: DVec3) -> (DVec3, DVec3) {
        let e = &self.kind.equipment[component];
        let (mount, pivot) = (self.mount(component, 0), self.pivot(component));
        let rest = mount.turned(0.0, 0.0).inverse();
        let middle = (0..e.mounts.len()).map(|m| self.mount(component, m).at).sum::<DVec3>() / e.mounts.len() as f64;
        let aside = (rest * (middle - pivot)).with_z(0.0);
        let axis = e.base.map_or(pivot, |b| self.pivot(b));
        let origin = self.place(axis);
        let reach = aside.length() + (pivot - axis).length();
        if reach < 1e-6 {
            return (origin, at);
        }
        let line = at - origin;
        let at = if line.length() < NEAREST * reach { origin + line.normalize_or(self.forward()) * NEAREST * reach } else { at };
        let into = self.attitude.inverse();
        let mut from = origin;
        for _ in 0..8 {
            let (azimuth, elevation) = mount.angles(mount.at + into * (at - from));
            let raised = pivot + mount.turned(0.0, elevation) * aside;
            let before = std::mem::replace(&mut from, self.place(axis + mount.turned(azimuth, 0.0) * rest * (raised - axis)));
            if before.distance_squared(from) < 1e-8 {
                break;
            }
        }
        (from, at)
    }

    /// Height above the expected place of a noticed contact at which a component can hit it, or `None` if it cannot.
    fn exposure(&self, component: usize, contact: ContactId) -> Option<f64> {
        let i = self.noticed.binary_search_by_key(&contact, |n| n.contact).ok()?;
        self.noticed[i].exposed.iter().find(|(i, _)| *i == component).map(|(_, lift)| *lift)
    }

    /// Bearing of a tube on deck that has swung out as far as it can to the side of a mark, so that a torpedo falls into the water beside the ship. It turns toward its target there.
    fn swung_out(&self, component: usize, turret: &Turret, toward: &Bearing) -> Bearing {
        let [left, right] = [*turret.azimuth[0], *turret.azimuth[1]];
        let azimuth = if right <= 0.0 || (left < 0.0 && toward.azimuth < 0.0) { left } else { right };
        let direction = self.attitude * self.mount(component, 0).turned(azimuth, 0.0) * DVec3::NEG_Z;
        Bearing { azimuth, elevation: 0.0, direction, ..*toward }
    }

    /// Bearing of a component along a direction in the world.
    fn bearing_along(&self, component: usize, from: DVec3, direction: DVec3, time: f64) -> Bearing {
        let mount = self.mount(component, 0);
        let (azimuth, elevation) = mount.angles(mount.at + self.attitude.inverse() * direction);
        Bearing { azimuth, elevation, from, direction, time, charge: None }
    }
}

/// High arc of a component, if it has one.
fn arc(spec: &Component) -> Option<&Lob> {
    if let Component::Launcher(l) = spec { l.lob.as_ref() } else { None }
}

impl EquipmentState {
    /// Whether a human uses the weapon, so that the fire control leaves it alone.
    pub(crate) fn held(&self, now: f64) -> bool {
        self.trigger || now < self.claimed
    }

    /// Whether automatic fire has to wait for a human who uses the weapon or for a supplier who fills it.
    pub(crate) fn is_occupied(&self, now: f64) -> bool {
        self.held(now) || now < self.filling
    }
}

impl World {
    /// What a launcher fires if it is a cannon.
    pub(crate) fn shell(&self, spec: &Component) -> Option<Shell<'_>> {
        let Component::Launcher(l) = spec else { return None };
        let m = l.fires(&self.kinds.get(&l.unit).ok()?.def)?;
        Some(Shell { speed: *l.speed, drag: m.drag, lifetime: *m.lifetime, stages: &m.stages })
    }

    /// Flight of what a gun or a cannon fires.
    fn projectile(&self, spec: &Component) -> Option<Shell<'_>> {
        if let Component::Gun(g) = spec { Some(Shell { speed: *g.speed, drag: g.drag, lifetime: *g.lifetime, stages: &[] }) } else { self.shell(spec) }
    }

    /// Place of a contact as a unit knows it, or else the chosen place for components that use it, or else the place that the human in the unit looks at.
    fn mark(&self, unit: &Unit, component: usize, target: Option<ContactId>) -> Option<Mark> {
        let now = self.time();
        let contact = target.and_then(|t| self.contact(unit, t)).map(|c| Mark { contact: Some(c.id), at: c.at(now), velocity: c.velocity_at(now) });
        // What gets under water is also released at where a sound without a known place seems to come from.
        let heard = || target.filter(|_| self.gets_below(&unit.kind.equipment[component].spec)).and_then(|t| Some((t, self.expected(unit, t)?)));
        let contact = contact.or_else(|| heard().map(|(t, e)| Mark { contact: Some(t), at: e.at, velocity: e.velocity }));
        // Nobody looks at what a torpedo runs to.
        let place = || unit.spot_for(component).or(unit.focus.filter(|_| unit.manned && !self.runs(&unit.kind.equipment[component].spec)));
        contact.or_else(|| place().map(Mark::place))
    }

    /// The same with the part of the contact that a component can hit. What sinks is laid on the surface above the place at which a contact under water will be after the time of sinking.
    pub(crate) fn aim(&self, unit: &Unit, component: usize, target: Option<ContactId>) -> Option<Mark> {
        let mark = self.mark(unit, component, target)?;
        if let Some(speed) = self.sinks(&unit.kind.equipment[component].spec).filter(|_| mark.at.y < 0.0) {
            let later = mark.at + mark.velocity * (-mark.at.y / speed);
            return Some(Mark { at: later.with_y(0.0), velocity: mark.velocity.with_y(0.0), ..mark });
        }
        let lift = mark.contact.and_then(|c| unit.exposure(component, c)).unwrap_or(0.0);
        Some(Mark { at: mark.at + DVec3::Y * lift, ..mark })
    }

    /// Whether land and buildings leave a component a free way to a contact, as far as it needs one.
    pub(crate) fn open(&self, unit: &Unit, component: usize, contact: ContactId) -> bool {
        let spec = &unit.kind.equipment[component].spec;
        if self.runs(spec) {
            return self.expected(unit, contact).is_none_or(|e| self.has_water(unit, e.at));
        }
        !self.needs_free_way(spec) || unit.exposure(component, contact).is_some()
    }

    /// Whether a torpedo that a component releases now would run into land before its target or the chosen place.
    pub fn runs_aground(&self, unit: UnitId, component: usize) -> bool {
        let Some(unit) = self.get(unit).filter(|u| self.runs(&u.kind.equipment[component].spec)) else { return false };
        self.aim(unit, component, unit.target).is_some_and(|m| !self.has_water(unit, m.at))
    }

    /// Whether no land lies in the water between a unit and a place, which a torpedo would run into.
    pub(crate) fn has_water(&self, unit: &Unit, at: DVec3) -> bool {
        !self.terrain.blocks(unit.position.with_y(-RUNNING), at.with_y(-RUNNING))
    }

    /// How a component has to point at a mark, or `None` if its shells or rounds do not reach it. A cannon with a high arc uses it wherever its smallest charge allows, and fires flat at what is nearer. A human may fire a gun at a place that they do not reach, such as the sky.
    pub(crate) fn bearing(&self, unit: &Unit, component: usize, mark: &Mark) -> Option<Bearing> {
        let spec = &unit.kind.equipment[component].spec;
        let Some(shell) = self.projectile(spec) else {
            let straight = self.straight(unit, component, mark);
            let tube = turret(&unit.kind, component).filter(|_| self.runs(spec));
            return Some(tube.map_or(straight, |t| unit.swung_out(component, t, &straight)));
        };
        let (from, at) = unit.aims_from(component, mark.at);
        let throw = arc(spec).zip(turret(&unit.kind, component)).and_then(|(a, t)| lob(&shell, a, *t.elevation[1], from, unit.velocity, &Mark { at, ..*mark }));
        if let Some(throw) = throw {
            return Some(Bearing { charge: Some(throw.charge), ..unit.bearing_along(component, from, throw.direction, throw.time) });
        }
        match solve(&shell, from, unit.velocity, &Mark { at, ..*mark }) {
            Some((direction, time)) => Some(unit.bearing_along(component, from, direction, time)),
            None => (matches!(spec, Component::Gun(_)) && mark.contact.is_none()).then(|| self.straight(unit, component, mark)),
        }
    }

    /// Bearing of the straight line to a mark.
    pub(crate) fn straight(&self, unit: &Unit, component: usize, mark: &Mark) -> Bearing {
        let (from, at) = unit.aims_from(component, mark.at);
        unit.bearing_along(component, from, (at - from).normalize_or(unit.forward()), 0.0)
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

    /// Whether land and buildings stop what a component fires, so that it needs a free way to its target.
    pub(crate) fn needs_free_way(&self, spec: &Component) -> bool {
        match spec {
            Component::Gun(_) => true,
            Component::Launcher(l) => l.direct || self.shell(spec).is_some(),
            _ => false,
        }
    }

    /// Those of the given components for which land, buildings and things of the map leave a part of a contact open, each with the height of that part above the expected place.
    pub(crate) fn exposed(&self, unit: &Unit, components: &[usize], contact: &Contact) -> Vec<(usize, f64)> {
        let (at, velocity) = (contact.at(self.time()), contact.velocity_at(self.time()));
        // Errors of the measurement do not move the target below the surface.
        let raise = (self.terrain.surface(at.x, at.z) + LOWEST - at.y).max(0.0);
        let walls = self.walls(unit, contact);
        // Without land between both, only buildings and things can lie in the way.
        let bare = || components.iter().all(|i| !self.statics.flank(unit.muzzle(*i).0, at));
        if walls.all.is_empty() && unit.position.y > 0.0 && bare() && !self.terrain.blocks(unit.position.with_y(0.0), at.with_y(0.0)) {
            return components.iter().map(|i| (*i, raise)).collect();
        }
        let lifts = [0.0, upper_part(contact.class)].map(|part| part + raise);
        let mark = |lift: f64| Mark { contact: Some(contact.id), at: at + DVec3::Y * lift, velocity };
        components.iter().filter_map(|i| Some((*i, lifts.into_iter().find(|lift| self.has_free_way(unit, *i, &mark(*lift), &walls))?))).collect()
    }

    /// Buildings near the line from a unit to a contact. Shells and rounds pass through wrecks. Things of the map are not among them, because the statics find those on a line by themselves.
    fn walls(&self, unit: &Unit, contact: &Contact) -> Walls {
        let (from, to) = (flat(unit.position), flat(contact.at(self.time())));
        let near = |o: &Unit| distance_to_segment(flat(o.position), from, to).0 < o.kind.hull.reach() + unit.kind.hull.reach();
        let stops = |o: &&Unit| matches!(o.motion, MotionState::Fixed) && o.alive() && o.id != contact.unit && o.id != unit.id;
        let mut walls = Walls::default();
        for building in self.units.iter().filter(stops).filter(|o| near(o)) {
            let Some(block) = Block::of(building) else { continue };
            walls.all.push(block);
            if building.side.is_none() || building.side != unit.side {
                walls.foreign.push(block);
            }
        }
        walls
    }

    /// Whether automatic fire of a gun along the line to a place would endanger a unit that is not hostile and can move. The own side is seen where it is, and all others where the unit knows them.
    pub(crate) fn endangers(&self, unit: &Unit, component: usize, to: DVec3, target: ContactId) -> bool {
        let Component::Gun(gun) = &unit.kind.equipment[component].spec else { return false };
        let from = unit.muzzle(component).0;
        let (line, way) = ((to - from).normalize_or(unit.forward()), from.distance(to) * (1.0 + BEHIND));
        let angle = SPARED[0] * gun.spread + SPARED[1] * gun.error;
        let near = |at: DVec3, reach: f64| {
            let along = (at - from).dot(line);
            along > -reach && along < way + reach && at.distance_squared(from + line * along) < (reach + angle * along.max(0.0)).powi(2)
        };
        let moves = |o: &Unit| !matches!(o.motion, MotionState::Fixed | MotionState::Missile(_) | MotionState::Torpedo(_) | MotionState::Buoy | MotionState::Cloud);
        let own = |o: &Unit| {
            let frame = angle * o.position.distance(from);
            let grown = Hull { low: o.kind.hull.low - frame, high: o.kind.hull.high + frame };
            near(o.position, o.kind.hull.reach()) && enters(&grown, o.local(from), o.attitude.inverse() * line).is_some_and(|w| w < way)
        };
        let comrades = self.units.iter().filter(|o| o.side == unit.side && o.side.is_some() && o.id != unit.id && o.alive() && moves(o));
        let others = self.known(unit.id).iter().filter(|c| !c.hostile && c.id != target);
        comrades.into_iter().any(own) || others.into_iter().any(|c| self.get(c.unit).is_some_and(|o| moves(o) && near(c.at(self.time()), o.kind.hull.reach())))
    }

    /// Whether what a component fires gets to a place past land and the things of the map.
    pub(crate) fn clears(&self, unit: &Unit, component: usize, place: DVec3) -> bool {
        self.has_free_way(unit, component, &Mark::place(place), &Walls::default())
    }

    /// Distance before a contact from which the flight counts as arrived: at its hull, or a little farther for what flies flat into the water above it.
    fn beside(&self, spec: &Component) -> f64 {
        if self.sinks(spec).is_some() { SHORT[0] } else { BESIDE }
    }

    /// Whether nothing solid lies between a component and a mark, on the path of a shell or round or on the straight line.
    fn has_free_way(&self, unit: &Unit, component: usize, mark: &Mark, walls: &Walls) -> bool {
        let Some(b) = self.bearing(unit, component, mark) else { return false };
        let (from, spec) = (b.from, &unit.kind.equipment[component].spec);
        let walls = walls.against(spec);
        let free = |a: DVec3, b: DVec3| !self.terrain.blocks(a, b) && walls.iter().all(|w| w.entry(a, b).is_none()) && self.statics.meet(a, b - a, [0.0, 1.0]).is_none();
        let Some(shell) = self.projectile(spec) else {
            // A missile sinks a little before its engine carries it.
            let low = from.lerp(mark.at, (SINK[0] / from.distance(mark.at)).min(0.5)) - DVec3::Y * SINK[1];
            return free(from, low) && free(low, mark.at);
        };
        let way = (mark.at + mark.velocity * b.time - from).with_y(0.0).length() - self.beside(spec);
        let charge = b.charge.unwrap_or(1.0);
        self.strike(from, unit.velocity + b.direction * shell.leaves(charge), (&shell.flight(from.y, charge), shell.lifetime), way, walls).end == End::Arrived
    }

    /// Follows what flies without steering until it has gone a horizontal way, or meets the surface, a building or a thing of the map before, or destroys itself.
    pub(crate) fn strike(&self, from: DVec3, velocity: DVec3, (flight, lifetime): (&Flight, f64), way: f64, walls: &[Block]) -> Strike {
        let ahead = velocity.with_y(0.0).normalize_or(DVec3::NEG_Z);
        let place = |p: &Path| from + ahead * p.at.x + DVec3::Y * p.at.y;
        let free = |p: DVec3| p.y - self.terrain.surface(p.x, p.z);
        let mut path = Path::new(DVec2::new(velocity.dot(ahead), velocity.y));
        while path.time < lifetime && path.at.x < way {
            let before = path;
            flight.advance(&mut path, SAMPLE);
            let (a, mut b) = (place(&before), place(&path));
            let arrives = path.at.x >= way;
            if arrives {
                b = a.lerp(b, (way - before.at.x) / (path.at.x - before.at.x));
            }
            if a.y.min(b.y) > self.terrain.top + TALLEST {
                if arrives {
                    return Strike { at: b, time: path.time, end: End::Arrived };
                }
                continue;
            }
            let thing = self.statics.meet(a, b - a, [0.0, 1.0]).map(|m| m.share);
            let wall = walls.iter().filter_map(|w| w.entry(a, b)).chain(thing).min_by(f64::total_cmp);
            if wall.is_some() || free(b) <= 0.0 || self.terrain.blocks(a, b) {
                let (line, length) = ((b - a).normalize_or(DVec3::NEG_Y), a.distance(b));
                let sea = if b.y < 0.0 { length * a.y.max(0.0) / (a.y.max(0.0) - b.y) } else { length };
                let solid = sea.min(wall.map_or(length, |w| w * length));
                let flown = meets_land(&self.terrain, a, line, solid).unwrap_or(solid);
                return Strike { at: a + line * flown, time: before.time + (path.time - before.time) * flown / length.max(1e-9), end: End::Stopped };
            }
            if arrives {
                return Strike { at: b, time: path.time, end: End::Arrived };
            }
        }
        Strike { at: place(&path), time: path.time, end: if path.at.x >= way { End::Arrived } else { End::Spent } }
    }

    /// Place that a line of sight from a unit meets on land, water, a thing of the map or a hull, or a point far away on it.
    ///
    /// It works like a rangefinder and uses the true positions.
    fn sighted(&self, unit: &Unit, direction: DVec3) -> DVec3 {
        let from = unit.place(unit.lookout());
        let sea = if direction.y < 0.0 { (-from.y / direction.y).max(0.0) } else { FAR };
        let mut way = sea.min(FAR);
        way = meets_land(&self.terrain, from, direction, way).unwrap_or(way);
        way *= self.statics.hides(from, from + direction * way).map_or(1.0, |met| met.share);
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

    /// Pulls or releases the trigger of a gun, or of a launcher of bombs or rockets, and tells why it stays silent. Only a human in the unit has a trigger.
    pub(crate) fn pull(&mut self, id: UnitId, component: usize, pulled: bool) -> Result<(), Refusal> {
        self.claim(id, component);
        let unit = self.get_mut(id).unwrap();
        let before = std::mem::replace(&mut unit.equipment[component].trigger, pulled && unit.manned);
        if !pulled || before {
            return Ok(());
        }
        let unit = self.get(id).unwrap();
        let falls = self.falling(&unit.kind.equipment[component].spec).is_some();
        match if falls { self.can_release(unit, component, unit.target) } else { self.can_fire(unit, component) } {
            // The gun fires as soon as it has turned, and a bomb leaves as soon as the doors are open.
            Err(Refusal::NotReady) => Ok(()),
            Err(Refusal::Folded) if falls => Ok(()),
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
        if state.out < 1.0 {
            return Err(Refusal::Folded);
        }
        if unit.is_flooded(component) {
            return Err(Refusal::UnderWater);
        }
        let ready = self.time() >= state.ready;
        if gun.turret.is_none() {
            return if ready { Ok(()) } else { Err(Refusal::NotReady) };
        }
        let mark = self.mark(unit, component, unit.target).ok_or(Refusal::NoTarget)?;
        if mark.contact.and_then(|c| self.contact(unit, c)).is_some_and(|c| c.under) {
            return Err(Refusal::UnderWater);
        }
        if mark.contact.is_some() && unit.position.distance(mark.at) > *gun.range {
            return Err(Refusal::TooFar);
        }
        let settled = self.aim(unit, component, unit.target).and_then(|m| self.bearing(unit, component, &m)).is_some_and(|b| self.settled(unit, component, &b));
        if ready && settled { Ok(()) } else { Err(Refusal::NotReady) }
    }

    /// Fires the guns whose triggers are held. A gun begins as soon as it points at the mark, and then goes on along its barrel while it follows the human.
    pub(crate) fn fire_by_hand(&mut self, id: UnitId) {
        for i in 0..self.get(id).unwrap().equipment.len() {
            let unit = self.get(id).unwrap();
            let state = &unit.equipment[i];
            let fires = || match self.can_fire(unit, i) {
                Ok(()) => true,
                Err(Refusal::NotReady) => state.fire.goes_on(self.time()),
                Err(_) => false,
            };
            if state.trigger && fires() {
                self.open_fire(id, i, None);
            }
        }
    }

    /// Where a gun or a cannon has to be aimed at a contact, or `None` if what it fires does not get there.
    pub fn lead(&self, unit: UnitId, component: usize, contact: &Contact) -> Option<Lead> {
        let unit = self.get(unit)?;
        let shell = self.projectile(&unit.kind.equipment.get(component)?.spec)?;
        let mark = Mark { contact: Some(contact.id), at: contact.at(self.time()), velocity: contact.velocity_at(self.time()) };
        if let Some(b) = self.bearing(unit, component, &mark).filter(|b| b.charge.is_some()) {
            // The barrel points far above the place that a human looks at.
            let at = mark.at + mark.velocity * b.time;
            return Some(Lead { at, look: at, direction: b.direction, time: b.time });
        }
        let (direction, time) = solve(&shell, unit.muzzle(component).0, unit.velocity, &mark)?;
        let at = mark.at + mark.velocity * time;
        let (eye, mut look) = (unit.place(unit.lookout()), at);
        let way = eye.distance(at).max(1.0);
        if unit.kind.equipment[component].turret.is_some() {
            // The barrel is raised for what lies on the line of sight, which can be nearer or farther than the contact.
            for _ in 0..4 {
                let focus = Mark { contact: None, at: self.sighted(unit, (look - eye).normalize_or(unit.forward())), velocity: DVec3::ZERO };
                let Some(laid) = self.bearing(unit, component, &focus) else { break };
                look = eye + ((look - eye) / way + direction - laid.direction).normalize_or(unit.forward()) * way;
            }
        }
        Some(Lead { at, look, direction, time })
    }

    /// Where a gun, a launcher with a turret, or one of bombs or rockets points and what it is laid on; `None` for everything else.
    pub fn lay(&self, unit: UnitId, component: usize) -> Option<Lay> {
        let unit = self.get(unit)?;
        let e = unit.kind.equipment.get(component).filter(|e| matches!(e.spec, Component::Gun(_) | Component::Launcher(_)))?;
        let (gun, fixed) = (matches!(e.spec, Component::Gun(_)), e.turret.is_none());
        let state = &unit.equipment[component];
        let (from, direction) = unit.muzzle(component);
        let ready = unit.alive() && unit.works(component) && state.count > 0 && self.time() >= state.ready;
        if fixed && !gun {
            let drop = self.drop(unit, component)?;
            let goal = self.goal_below(unit, component);
            return Some(Lay { from, direction, target: goal.and_then(|g| g.contact), at: goal.map(|g| g.at), impact: Some(drop.at), blocked: false, beyond: false, ready, settled: true, outside: false, arc: None, drop: Some(drop) });
        }
        let mark = if fixed { None } else { self.aim(unit, component, state.aim.or(unit.target.filter(|_| unit.manned))) };
        let bearing = mark.and_then(|m| self.bearing(unit, component, &m));
        let way = |m: Mark| (m.at + m.velocity * bearing.map_or(0.0, |b| b.time) - from).with_y(0.0).length();
        // The surface around the target belongs to it.
        let around = |way: f64| if mark.is_some_and(|m| m.contact.is_some()) { self.beside(&e.spec) } else { SHORT[0].max(SHORT[1] * way) };
        let short = |flown: f64, whole: f64| mark.is_some() && flown < whole - around(whole);
        // A line of sight without a contact ends at the first building already.
        let walls = mark.and_then(|m| self.contact(unit, m.contact?)).map_or(Walls::default(), |c| self.walls(unit, c));
        let longest = match &e.spec {
            Component::Gun(g) => *g.range,
            Component::Launcher(l) => *l.range[1],
            _ => f64::INFINITY,
        };
        let (impact, blocked, beyond) = match (&e.spec, self.projectile(&e.spec)) {
            (_, Some(shell)) => {
                let whole = mark.map_or(f64::INFINITY, way);
                let charge = bearing.and_then(|b| b.charge).unwrap_or(1.0);
                let Strike { at, end, .. } = self.strike(from, unit.velocity + direction * shell.leaves(charge), (&shell.flight(from.y, charge), shell.lifetime), whole, walls.against(&e.spec));
                let point = mark.filter(|m| m.contact.is_some() || unit.spot_for(component).is_some() || m.at.distance(unit.place(unit.lookout())) < SKY);
                let falls_short = short((at - from).with_y(0.0).length(), whole);
                let beyond = point.is_some_and(|m| unit.position.distance(m.at) > longest || bearing.is_none() || (falls_short && end == End::Spent));
                ((mark.is_some() || end != End::Spent).then_some(at), point.is_some() && falls_short && !beyond, beyond)
            }
            (Component::Launcher(l), None) if l.direct => (None, mark.is_some_and(|m| m.contact.is_some() && !self.has_free_way(unit, component, &m, &walls)), false),
            _ => (None, false, false),
        };
        let expected = bearing.filter(|b| b.charge.is_some()).zip(mark).zip(arc(&e.spec));
        Some(Lay {
            arc: expected.map(|((b, m), lob)| Arc { time: b.time, radius: state.correction.radius(lob, m.at, flat(m.at - from).length()) }),
            from,
            direction,
            target: mark.and_then(|m| m.contact),
            at: mark.map(|m| m.at),
            impact,
            blocked,
            beyond,
            ready,
            drop: None,
            settled: fixed || bearing.is_some_and(|b| self.settled(unit, component, &b)),
            outside: bearing.is_some_and(|b| !self.allows(unit, component, &b)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_enter_boxes_from_any_side() {
        let hull = Hull { low: DVec3::new(-1.0, 0.0, -5.0), high: DVec3::new(1.0, 2.0, 5.0) };
        assert_eq!(enters(&hull, DVec3::new(10.0, 1.0, 0.0), DVec3::NEG_X), Some(9.0));
        assert_eq!(enters(&hull, DVec3::new(0.0, 1.0, 0.0), DVec3::NEG_X), Some(0.0));
        assert_eq!(enters(&hull, DVec3::new(10.0, 3.0, 0.0), DVec3::NEG_X), None);
        assert_eq!(enters(&hull, DVec3::new(-10.0, 1.0, 0.0), DVec3::NEG_X), None);
    }
}
