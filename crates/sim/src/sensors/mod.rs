//! Radars, optics, sonars, jammers, warning receivers and datalinks.
//!
//! A radar sees a target when the echo is stronger than the noise of its receiver and of the jammers, and an optic when it looks large or warm enough. Seekers follow one target for their own unit. Other optics, search radars and fire control radars report to their unit and over its datalinks; each unit keeps its own list of contacts, and the picture of the side collects all of them.

mod emerged;
mod homing;
mod hush;
mod link;
mod observe;
mod optic;
mod radar;
pub mod sonar;
mod trace;
mod warning;

pub(crate) use homing::Homing;
pub(crate) use radar::cross_section;
pub use sonar::Sound;

use crate::event::Event;
use crate::flight::facing;
use crate::kind::{Hull, Kind};
use crate::logic::{Signal, Source};
use crate::picture::{Contact, ContactId, Estimate, Measurement, Threat, Times, find, flies, memory, merge};
use crate::sight::Relief;
use crate::statics::Statics;
use crate::unit::{SideId, Unit, UnitId};
use crate::world::{STEPS_PER_TICK, TICK, World};
use emerged::Emerged;
use glam::{DQuat, DVec3};
use kazakiri_data::quantity::Angle;
use kazakiri_data::unit::component::{Component, Datalink, Jammer, Optic, Radar, RadarRole};
use kazakiri_data::unit::{Class, Motion};
use kazakiri_terrain::Terrain;
use link::{Arrival, Report};
use optic::View;
use radar::Watch;
use sonar::Water;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use trace::Origin;

/// Distance to the radio horizon in metres for a height of one metre; it grows with the square root of the height.
const HORIZON: f64 = 4120.0;
/// Error of a measured speed in metres per second.
const SPEED_ERROR: f64 = 0.5;
/// Movement after which the line of a radar or a datalink to a target is checked again, as a share of the distance.
const LINK_SHIFT: f64 = 0.015;
/// Time after which a line of sight that nobody uses is forgotten, and the ticks between two looks for such lines.
const SIGHT_MEMORY: f64 = 5.0;
const TIDYING: u64 = 40;
/// Shortest time after which the movement of a contact without a measurement is no longer trusted. Targets disappear for shorter times behind trees and houses.
const TRUST: f64 = 3.0;
/// Shortest time for which a measurement of a fire radar lets others fire at the target.
const LIT: f64 = 1.5;
/// Time between two reports over a datalink about a target that stands still.
const RESTING: f64 = 3.0;

/// What a unit perceives and has been told.
#[derive(Clone, Debug, Default)]
pub struct Senses {
    /// Sorted by id.
    pub(crate) known: Vec<Contact>,
    /// Units whose end was seen or reported.
    pub(crate) lost: BTreeSet<UnitId>,
    /// Missiles among them as they were last known, for as long as the contact would have lasted. Others may follow on the same way.
    pub(crate) fallen: Vec<Contact>,
    pub(crate) threats: Vec<Threat>,
    /// What radars and seekers follow, by the index of the component.
    watches: Vec<Watch>,
    /// Time at which a target was last so near that the quiet radars of the unit are needed.
    needed: Option<f64>,
    /// Time since when a missile comes toward the unit, and the time until which its radars hide from one.
    menaced: Option<f64>,
    ducks: Option<(ContactId, f64)>,
    /// What the sonars hear, sorted by id.
    pub(crate) sounds: Vec<Sound>,
    /// Time of the last ping of the unit.
    pub(crate) pinged: Option<f64>,
    /// Newest report about the target of a launched unit.
    assigned: Option<(DVec3, DVec3, f64)>,
}

impl Senses {
    /// Drops the contacts of units whose end is known, but keeps those of missiles aside.
    fn forget_lost(&mut self) {
        let Senses { known, lost, fallen, sounds, .. } = self;
        sounds.retain(|s| !lost.contains(&s.unit));
        for contact in known.extract_if(.., |c| lost.contains(&c.unit)).filter(|c| c.class == Class::Missile) {
            // A late report brings a contact back that is already here.
            if !fallen.iter().any(|f| f.unit == contact.unit) {
                fallen.push(contact);
            }
        }
    }
}

/// Lines of sight that were checked recently, and reports on their way.
#[derive(Default)]
pub(crate) struct Airwaves {
    /// Lines between pairs of units, the older one first.
    sights: HashMap<(UnitId, UnitId), Sight>,
    /// What optics, given by their unit and component, see of a target.
    views: HashMap<(UnitId, usize, UnitId), View>,
    /// What lies in the water between pairs of units, the older one first.
    waters: HashMap<(UnitId, UnitId), Water>,
    relief: Relief,
    reports: Vec<Report>,
    /// What has arrived in the last ticks.
    arrivals: VecDeque<Arrival>,
}

/// Line between two units that a radar or a datalink looks along.
struct Sight {
    ends: (DVec3, DVec3),
    /// No land lies between them, and no large building that a radar does not see through.
    clear: bool,
    open: bool,
    /// Number of `Statics::opened` at the last check.
    opened: usize,
    /// Movement of both ends after which it is checked again.
    holds: f64,
    used: f64,
}

/// Unit as the sensors of others meet it.
struct Body {
    id: UnitId,
    side: Option<SideId>,
    class: Class,
    position: DVec3,
    velocity: DVec3,
    forward: DVec3,
    /// Turns world axes into those of the body.
    into: DQuat,
    hull: Hull,
    /// Highest point, which appears first above the horizon.
    top: DVec3,
    /// Radar cross section from the front, the side and the rear.
    echo: [f64; 3],
    /// It is only what a submarine raises above the water.
    under: bool,
    /// Heat from the front, the side and the rear.
    heat: [f64; 3],
    /// Unit that this one was launched at.
    prey: Option<UnitId>,
    /// Class of the unit that has released a decoy.
    imitates: Option<Class>,
    origin: Option<Origin>,
}

impl Body {
    fn moves(&self) -> bool {
        self.velocity.length() > 0.1
    }

    /// Whether it is a building of the map, which belongs to nobody and is no news for anybody.
    fn is_scenery(&self) -> bool {
        self.side.is_none() && self.class == Class::Structure
    }
}

/// The little about a body that rules it out for most sensors.
struct Blip {
    position: DVec3,
    side: Option<SideId>,
    /// Largest radar cross section.
    loudest: f64,
    /// Index of the body.
    body: usize,
}

/// Component that works, with the place and direction of its antenna.
struct Antenna<'a, T> {
    body: usize,
    component: usize,
    spec: &'a T,
    place: DVec3,
    /// Turns world axes into those of the antenna.
    into: DQuat,
}

struct Scene<'a> {
    bodies: Vec<Body>,
    /// The bodies of every class.
    classes: Vec<(Class, Vec<Blip>)>,
    radars: Vec<Antenna<'a, Radar>>,
    optics: Vec<Antenna<'a, Optic>>,
    jammers: Vec<Antenna<'a, Jammer>>,
    links: Vec<Antenna<'a, Datalink>>,
    sides: usize,
    /// Hostility of every pair of sides.
    enemies: Vec<bool>,
}

/// Target that a sensor reports.
struct Sighting {
    unit: UnitId,
    moves: bool,
    /// Only what a submarine raises above the water was seen.
    under: bool,
    /// Only what it has fired was seen.
    traced: bool,
    hostile: bool,
    class: Class,
    measurement: Measurement,
}

/// Azimuth to the right and elevation of a direction in the axes of an antenna.
fn angles(direction: DVec3) -> (f64, f64) {
    (direction.x.atan2(-direction.z), direction.y.clamp(-1.0, 1.0).asin())
}

/// Whether a direction lies in a sector with a half width and limits of the elevation.
fn within(half: Angle, limits: [Angle; 2], local: DVec3) -> bool {
    let (azimuth, elevation) = angles(local);
    azimuth.abs() <= *half && elevation >= *limits[0] && elevation <= *limits[1]
}

fn above_horizon(a: DVec3, b: DVec3) -> bool {
    let reach = HORIZON * (a.y.max(0.0).sqrt() + b.y.max(0.0).sqrt());
    a.distance_squared(b) < reach * reach
}

/// Part of a line within the space that may contain land.
fn over_land(a: DVec3, b: DVec3, terrain: &Terrain) -> Option<(DVec3, DVec3)> {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    let (d, half) = (b - a, terrain.half_size);
    for (start, change, low, high) in [(a.x, d.x, -half, half), (a.z, d.z, -half, half), (a.y, d.y, f64::NEG_INFINITY, terrain.top)] {
        if change.abs() < 1e-9 {
            if start < low || start > high {
                return None;
            }
            continue;
        }
        let (s, t) = ((low - start) / change, (high - start) / change);
        from = from.max(s.min(t));
        to = to.min(s.max(t));
    }
    (from < to).then(|| (a + d * from, a + d * to))
}

impl Airwaves {
    /// Whether no land lies between two units, and whether also no large building does. The answer is kept until both together have moved by a share of their distance.
    fn line(&mut self, terrain: &Terrain, statics: &Statics, a: (UnitId, DVec3), b: (UnitId, DVec3), now: f64) -> (bool, bool) {
        let land = over_land(a.1, b.1, terrain);
        if land.is_none() && !statics.rises_to(a.1.y.min(b.1.y)) {
            return (true, true);
        }
        let key = (a.0.min(b.0), a.0.max(b.0));
        let (first, second) = if a.0 < b.0 { (a.1, b.1) } else { (b.1, a.1) };
        if let Some(s) = self.sights.get_mut(&key)
            && s.ends.0.distance(first) + s.ends.1.distance(second) < s.holds
            && s.opened == statics.opened()
        {
            s.used = now;
            return (s.clear, s.open);
        }
        let clear = !land.is_some_and(|(from, to)| terrain.blocks(from, to));
        let open = clear && !statics.shadows(first, second);
        // Pairs that appear together are checked again at different times.
        let spread = 1.0 + (key.0.0 * 7 + key.1.0 * 13).rem_euclid(16) as f64 / 16.0;
        let holds = (LINK_SHIFT * first.distance(second)).max(1.0) * spread;
        self.sights.insert(key, Sight { ends: (first, second), clear, open, opened: statics.opened(), holds, used: now });
        (clear, open)
    }
}

impl<'a> Scene<'a> {
    fn new(units: &[Unit], kinds: &'a [Arc<Kind>], sides: usize, hostile: impl Fn(SideId, SideId) -> bool, now: f64) -> Scene<'a> {
        let enemies = (0..sides * sides).map(|i| hostile(SideId(i / sides), SideId(i % sides))).collect();
        let mut scene = Scene { bodies: Vec::with_capacity(units.len()), classes: vec![], radars: vec![], optics: vec![], jammers: vec![], links: vec![], sides, enemies };
        for (unit, kind) in units.iter().zip(kinds) {
            // A submarine without anything above the water has no antenna that works either.
            let Some(shown) = Emerged::of(unit, now).filter(|_| unit.alive()) else { continue };
            let body = scene.bodies.len();
            let blip = Blip { position: shown.position, side: unit.side, loudest: shown.echo.into_iter().fold(0.0, f64::max), body };
            match scene.classes.iter_mut().find(|(class, _)| *class == kind.def.class) {
                Some((_, list)) => list.push(blip),
                None => scene.classes.push((kind.def.class, vec![blip])),
            }
            scene.bodies.push(Body {
                id: unit.id,
                side: unit.side,
                class: kind.def.class,
                position: shown.position,
                velocity: unit.velocity,
                forward: unit.forward(),
                into: unit.attitude.inverse(),
                hull: shown.hull,
                top: shown.top,
                echo: shown.echo,
                under: shown.under,
                heat: kind.def.heat.map_or([0.0; 3], |h| [h.front, h.side, h.rear].map(|v| v * optic::warmth(unit, now))),
                prey: unit.prey(),
                imitates: unit.launch.map(|l| l.carrier).filter(|_| kind.def.class == Class::Decoy),
                origin: Origin::of(unit),
            });
            for (i, (e, state)) in kind.equipment.iter().zip(&unit.equipment).enumerate() {
                if !unit.works(i) {
                    continue;
                }
                let mount = unit.mount(i, 0);
                let place = unit.muzzle(i).0;
                let into = || (unit.attitude * facing(mount.direction) * turn(state.azimuth, state.elevation)).inverse();
                match &e.spec {
                    Component::Radar(spec) => scene.radars.push(Antenna { body, component: i, spec, place, into: into() }),
                    Component::Optic(spec) => scene.optics.push(Antenna { body, component: i, spec, place, into: into() }),
                    Component::Jammer(spec) => scene.jammers.push(Antenna { body, component: i, spec, place, into: into() }),
                    Component::Datalink(spec) => scene.links.push(Antenna { body, component: i, spec, place, into: DQuat::IDENTITY }),
                    _ => {}
                }
            }
        }
        scene
    }

    /// Bodies that do not belong to a side, of the classes that a sensor looks for.
    fn sought(&self, side: Option<SideId>, wanted: impl Fn(Class) -> bool) -> impl Iterator<Item = &Blip> {
        self.classes.iter().filter(move |(class, _)| wanted(*class)).flat_map(|(_, list)| list).filter(move |b| b.side != side)
    }

    fn hostile(&self, a: Option<SideId>, b: Option<SideId>) -> bool {
        matches!((a, b), (Some(a), Some(b)) if self.enemies[a.0 * self.sides + b.0])
    }
}

/// Rotation of an antenna from its rest position.
fn turn(azimuth: f64, elevation: f64) -> DQuat {
    DQuat::from_rotation_y(-azimuth) * DQuat::from_rotation_x(elevation)
}

/// Share of the full radar cross section that a unit shows; clouds grow and fade.
fn reflecting(unit: &Unit, now: f64) -> f64 {
    let Motion::Cloud(cloud) = &unit.kind.def.motion else { return 1.0 };
    let age = now - unit.born;
    let grown = (age / cloud.bloom.max(TICK)).clamp(0.0, 1.0);
    let left = (2.0 * (1.0 - age / *cloud.lifetime)).clamp(0.0, 1.0);
    grown * left
}

impl World {
    /// Looks with every radar and optic whose turn it is, updates what the units and the sides know, and listens for hostile radars.
    pub(crate) fn sense(&mut self) {
        let now = self.time();
        self.hush(now);
        self.turn_antennas(now);
        let kinds: Vec<Arc<Kind>> = self.units.iter().map(|u| u.kind.clone()).collect();
        let scene = Scene::new(&self.units, &kinds, self.pictures.len(), |a, b| self.hostile(Some(a), Some(b)), now);
        for unit in &mut self.units {
            unit.senses.known.retain(|c| c.times.fades > now);
            unit.senses.fallen.retain(|c| c.times.fades > now);
        }
        for picture in &mut self.pictures {
            picture.fade(now);
        }
        for radar in &scene.radars {
            self.look(&scene, radar, now);
        }
        for optic in &scene.optics {
            self.watch(&scene, optic, now);
        }
        self.listen_in_water(now);
        self.deliver(&scene, now);
        for unit in &mut self.units {
            if let Some(target) = unit.launch.and_then(|l| l.target?.contact)
                && let Some(c) = find(&unit.senses.known, target)
                && unit.senses.assigned.is_none_or(|(.., time)| c.seen > time)
            {
                unit.senses.assigned = Some((c.position, c.velocity, c.seen));
            }
        }
        self.listen(&scene, now);
        if (self.steps / STEPS_PER_TICK).is_multiple_of(TIDYING) {
            self.airwaves.sights.retain(|_, s| now - s.used < SIGHT_MEMORY);
            self.airwaves.views.retain(|_, v| now - v.used < SIGHT_MEMORY);
            self.airwaves.waters.retain(|_, w| now - w.used < SIGHT_MEMORY);
        }
    }

    /// Starts a look of a sensor if its turn has come. The next one follows after the period. If the looks of units that appear together are spread over it, the second one comes earlier.
    fn begins(&mut self, unit: usize, component: usize, period: f64, spread: bool, now: f64) -> bool {
        let phase = self.units[unit].id.phase();
        let state = &mut self.units[unit].equipment[component];
        // Half a tick of tolerance keeps the rhythm independent of rounding.
        if now + TICK / 2.0 < state.ready {
            return false;
        }
        state.ready = now + period * if state.ready == 0.0 && spread { 1.0 - phase } else { 1.0 };
        true
    }

    /// Adds what a sensor of a unit has found to the knowledge of the unit and of its side, and sends it over the datalinks.
    fn report(&mut self, me: &Body, i: usize, component: usize, found: Vec<Sighting>, now: f64) {
        let Some(side) = me.side else { return };
        let unit = &mut self.units[i];
        let picture = &mut self.pictures[side.0];
        let (period, optical, guides) = match &unit.kind.equipment[component].spec {
            Component::Optic(o) => (*o.period, true, false),
            Component::Radar(r) => (*r.period, false, r.role == RadarRole::Fire),
            Component::Warning(_) => (warning::LOCATED, false, false),
            _ => unreachable!("only radars, optics and warning receivers report"),
        };
        let watched = now + period + TICK;
        let only = |applies: bool, time: f64| if applies { time } else { f64::NEG_INFINITY };
        let times = |class: Class| Times { steady: now + TRUST.max(2.0 * period), fades: now + memory(class).max(3.0 * period), watched, viewed: only(optical, watched), lit: only(guides, now + LIT.max(2.0 * period)) };
        let mut contacts = vec![];
        for Sighting { unit: target, moves, under, traced, hostile, class, measurement: m } in found {
            let mut times = times(class);
            if traced {
                (times.watched, times.viewed, times.lit) = (f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            }
            let (id, new) = picture.number(target);
            // Others hear rarely about what stands still, but at once about what comes into sight, also when the unit remembers it.
            let turn = |time: f64| (time / RESTING + target.phase()).floor();
            let mut tells = moves || traced || turn(now) > turn(now - period);
            let estimate = match find(&unit.senses.known, id) {
                Some(c) if traced => match c.estimate.traced(&m) {
                    Some(e) => e,
                    None => continue,
                },
                None if traced => Estimate::at_rest(&m),
                Some(c) if c.estimate.is_look() => {
                    tells |= now - c.seen > RESTING;
                    let mut e = c.estimate;
                    e.measure(&m);
                    e
                }
                _ => {
                    tells = true;
                    // What stands or creeps while it transmits is found the better the longer a receiver listens.
                    let calm = matches!(unit.kind.equipment[component].spec, Component::Warning(_)) && !flies(class);
                    Estimate::new(&m, if calm { Class::Ship } else { class })
                }
            };
            let first = find(&picture.contacts, id).map_or(now, |c| c.first);
            let mut contact = Contact { id, position: DVec3::ZERO, velocity: DVec3::ZERO, seen: now, error: 0.0, class, hostile, under, unit: target, estimate, times, first };
            contact.update(estimate, &times);
            match unit.senses.known.binary_search_by_key(&id, |c| c.id) {
                Ok(k) => {
                    unit.senses.known[k].under = under;
                    unit.senses.known[k].update(estimate, &times);
                }
                Err(k) => unit.senses.known.insert(k, contact.clone()),
            }
            merge(&mut picture.contacts, &contact, now);
            if new && hostile {
                self.events.push(Event::Detected { side, contact: id });
            }
            if tells {
                contacts.push(contact);
            }
        }
        if contacts.is_empty() {
            return;
        }
        contacts.sort_by_key(|c| c.id);
        for (component, e) in unit.kind.equipment.iter().enumerate() {
            if let Component::Datalink(link) = &e.spec
                && link.mode.tells()
            {
                // Reports count as fresh from their arrival.
                let contacts = contacts.iter().map(|c| Contact { times: c.times.reported(*link.delay), ..c.clone() }).collect();
                self.airwaves.reports.push(Report { due: now + *link.delay, from: unit.id, component, relayed: false, contacts, bearings: vec![], lost: BTreeSet::new() });
            }
        }
    }

    /// Contacts that a unit may use: those of its own radars and optics and those that it has received over its datalinks, sorted by id.
    pub fn known(&self, unit: UnitId) -> &[Contact] {
        self.get(unit).map_or(&[], |u| &u.senses.known)
    }
}

impl Unit {
    /// Current value of a signal that the unit offers to its logic.
    pub(crate) fn sense(&self, source: Source, now: f64, terrain: &Terrain) -> Signal {
        let track = |position: DVec3, velocity: DVec3, time: f64| Signal::Track { position: position + velocity * (now - time), velocity };
        match source {
            Source::Time => Signal::Number(now - self.born),
            Source::Altitude => Signal::Number(self.position.y),
            Source::Height => Signal::Number(self.position.y - terrain.surface(self.position.x, self.position.z)),
            Source::Speed => Signal::Number(self.velocity.length()),
            Source::Launch => {
                let start = self.launch.and_then(|l| l.target.map(|goal| (goal.at, goal.velocity, l.time)));
                self.senses.assigned.or(start).map_or(Signal::Empty, |(position, velocity, time)| track(position, velocity, time))
            }
            Source::Track(i) => match &self.kind.equipment[i].spec {
                Component::Radar(_) | Component::Optic(_) => {
                    let watch = &self.senses.watches[i];
                    watch.track.filter(|_| watch.found).map_or(Signal::Empty, |t| track(t.position, t.velocity, t.time))
                }
                _ => {
                    let contact = self.target.filter(|_| self.works(i)).and_then(|t| find(&self.senses.known, t));
                    contact.map_or(Signal::Empty, |c| Signal::Track { position: c.at(now), velocity: c.velocity_at(now) })
                }
            },
            Source::Jam(i) => self.senses.watches[i].jam.map_or(Signal::Empty, Signal::Bearing),
            Source::Homing => self.homes(now),
            Source::Wire => self.torpedo().and_then(|s| s.told).map_or(Signal::Empty, |(position, velocity)| Signal::Track { position, velocity }),
            Source::Threat => self.senses.threats.first().map_or(Signal::Empty, |t| Signal::Bearing(t.direction)),
        }
    }
}
