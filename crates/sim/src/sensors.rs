//! Radars, optics, jammers, warning receivers and datalinks.
//!
//! A radar sees a target when the echo is stronger than the noise of its receiver and of the jammers, and an optic when it looks large enough. Optics, search radars and fire control radars report to their unit and over its datalinks; each unit keeps its own list of contacts, and the picture of the side collects all of them.

use crate::event::Event;
use crate::flight::facing;
use crate::kind::{Hull, Kind};
use crate::logic::{Signal, Source};
use crate::mission::fights;
use crate::picture::{Contact, ContactId, Estimate, Measurement, Threat, Times, find, flies, merge, merge_all};
use crate::random::Random;
use crate::sight::Relief;
use crate::statics::{Met, Statics};
use crate::unit::{SideId, Unit, UnitId};
use crate::world::{STEPS_PER_TICK, TICK, World};
use glam::{DQuat, DVec3};
use kazakiri_data::quantity::Angle;
use kazakiri_data::unit::component::{Component, Datalink, Jammer, Optic, Radar, RadarRole};
use kazakiri_data::unit::{Class, Motion};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::ThingId;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::f64::consts::PI;
use std::sync::Arc;

/// Distance to the radio horizon in metres for a height of one metre; it grows with the square root of the height.
const HORIZON: f64 = 4120.0;
/// Share of the noise of a jammer that enters from outside the beam.
const SIDE_LOBE: f64 = 0.001;
/// Noise relative to that of the receiver at which the direction of a jammer is known.
const JAM_HEARD: f64 = 3.0;
/// Smallest share of a slow echo that passes the clutter filter.
const CLUTTER_REST: f64 = 1e-6;
/// Error of a direction at the detection threshold as a share of the beam width, and the smallest error of strong echoes.
const DIRECTION_ERROR: [f64; 2] = [0.1, 0.005];
/// Error of the direction of a jammer as a share of the beam width.
const JAM_ERROR: f64 = 0.05;
/// Error of a distance in metres at the detection threshold.
const DISTANCE_ERROR: f64 = 10.0;
/// Error of a measured speed in metres per second.
const SPEED_ERROR: f64 = 0.5;
/// Width in metres that a target shows an optic at the distance named by its range.
const RECOGNIZED: f64 = 3.0;
/// Errors of an optic: of the direction in radians, and of the distance in metres, which a laser measures.
const SIGHT_ERROR: f64 = 0.0003;
const LASER_ERROR: f64 = 5.0;
/// Share of the height of a target at which it is seen over a crest that hides its middle.
const CREST: f64 = 0.9;
/// Movement after which a line of sight to a target is checked again: a share of the distance, the least one in metres, and the most for targets far below a crest.
const SIGHT_SHIFT: [f64; 3] = [0.005, 1.0, 40.0];
/// The same for radars and datalinks, as a share of the distance.
const LINK_SHIFT: f64 = 0.015;
/// Time after which a line of sight that nobody uses is forgotten, and the ticks between two looks for such lines.
const SIGHT_MEMORY: f64 = 5.0;
const TIDYING: u64 = 40;
/// Difference in distance below which a radar does not separate echoes.
const RANGE_GATE: f64 = 150.0;
/// Distance around an assigned target within which a radar looks for its first echo.
const CUE_GATE: f64 = 3000.0;
/// How many times stronger another echo must be to draw a radar away from the followed target.
const DISTRACTION: f64 = 4.0;
/// Shortest time for which a followed target is expected to reappear.
const COAST: f64 = 1.0;
/// Shortest time after which a contact without a measurement is given up.
const FADE: f64 = 6.0;
/// Shortest time after which the movement of a contact without a measurement is no longer trusted. Targets disappear for shorter times behind trees and houses.
const TRUST: f64 = 3.0;
/// Distance in metres from which the crew of a unit sees by itself that another one burns, sinks or falls.
const SMOKE: f64 = 4000.0;
/// Time between two reports over a datalink about a target that stands still.
const RESTING: f64 = 3.0;
/// Ticks between two times at which a member of a net gets its reports.
const HEARING: u64 = 4;
/// Radars that may all look in the same ticks. The looks of more than these are spread over their periods.
const CROWD: usize = 64;
/// Ticks between two runs of a warning receiver.
const LISTENING: u64 = 5;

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
    /// State of the radars by the index of the component.
    radars: Vec<Watch>,
    /// Newest report about the target of a launched unit.
    assigned: Option<(DVec3, DVec3, f64)>,
}

impl Senses {
    /// Drops the contacts of units whose end is known, but keeps those of missiles aside.
    fn forget_lost(&mut self) {
        let Senses { known, lost, fallen, .. } = self;
        for contact in known.extract_if(.., |c| lost.contains(&c.unit)).filter(|c| c.class == Class::Missile) {
            // A late report brings a contact back that is already here.
            if !fallen.iter().any(|f| f.unit == contact.unit) {
                fallen.push(contact);
            }
        }
    }
}

/// What a radar follows.
#[derive(Clone, Debug, Default)]
struct Watch {
    track: Option<Estimate>,
    /// The last look found the followed target.
    found: bool,
    jam: Option<DVec3>,
    /// Contact to which the antenna turns without an assignment.
    guarded: Option<ContactId>,
}

/// Lines of sight that were checked recently, and reports on their way.
#[derive(Default)]
pub(crate) struct Airwaves {
    /// Lines between pairs of units, the older one first.
    sights: HashMap<(UnitId, UnitId), Sight>,
    /// What optics, given by their unit and component, see of a target.
    views: HashMap<(UnitId, usize, UnitId), View>,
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

/// Line of sight of an optic to a target.
struct View {
    eye: DVec3,
    target: DVec3,
    /// Share of the target that land, things of the map and plants leave open.
    share: f64,
    /// Thing that hides a part of it, and the number of losses at the last look at whether it still stands.
    behind: Option<ThingId>,
    losses: usize,
    /// Movement of both ends after which it is checked again.
    holds: f64,
    used: f64,
}

/// Contacts of one look, or the end of a unit, that a datalink sends.
struct Report {
    due: f64,
    from: UnitId,
    component: usize,
    /// Sorted by id.
    contacts: Vec<Contact>,
    lost: Option<UnitId>,
}

/// Reports put together: the best contacts, sorted by id, and units that have come to their end.
#[derive(Default)]
struct News {
    contacts: Vec<Contact>,
    lost: BTreeSet<UnitId>,
}

impl News {
    fn add(&mut self, contacts: &[Contact], lost: impl IntoIterator<Item = UnitId>, now: f64) {
        merge_all(&mut self.contacts, contacts, now);
        self.lost.extend(lost);
    }
}

/// Everything that arrives in one tick.
struct Arrival {
    /// What each antenna has sent, given by its unit and component.
    news: Vec<((UnitId, usize), News)>,
    /// The same put together for members of a net that hear the senders with the given indices.
    bundles: Vec<(Vec<usize>, News)>,
}

impl Arrival {
    fn new(reports: Vec<Report>, now: f64) -> Arrival {
        let mut news: Vec<((UnitId, usize), News)> = vec![];
        for report in reports {
            let from = (report.from, report.component);
            let i = news.iter().position(|(f, _)| *f == from).unwrap_or_else(|| {
                news.push((from, News::default()));
                news.len() - 1
            });
            news[i].1.add(&report.contacts, report.lost, now);
        }
        Arrival { news, bundles: vec![] }
    }

    /// Index of the bundle for a unit, or `None` if it hears nobody else. Its own reports may be among the others, because they tell it nothing new.
    fn heard_by(&mut self, unit: UnitId, mut hears: impl FnMut((UnitId, usize)) -> bool, now: f64) -> Option<usize> {
        let heard: Vec<usize> = (0..self.news.len()).filter(|i| hears(self.news[*i].0)).collect();
        if heard.iter().all(|i| self.news[*i].0.0 == unit) {
            return None;
        }
        Some(self.bundles.iter().position(|(from, _)| *from == heard).unwrap_or_else(|| {
            let mut bundle = News::default();
            heard.iter().map(|i| &self.news[*i].1).for_each(|n| bundle.add(&n.contacts, n.lost.iter().copied(), now));
            self.bundles.push((heard, bundle));
            self.bundles.len() - 1
        }))
    }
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
    /// Unit that this one was launched at.
    prey: Option<UnitId>,
    /// Class of the unit that has released a decoy.
    imitates: Option<Class>,
}

impl Body {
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

/// Component that is switched on, with the place and direction of its antenna.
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

/// Target that stands out of the noise during a look.
struct Echo {
    body: usize,
    /// What the radar takes it for.
    class: Class,
    hostile: bool,
    /// The radar may follow the target, because it is hostile or the one that the unit was launched at.
    wanted: bool,
    /// Strength relative to the detection threshold.
    strength: f64,
    direction: DVec3,
    distance: f64,
}

/// Target that a sensor reports.
struct Sighting {
    body: usize,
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

fn covers(radar: &Radar, local: DVec3) -> bool {
    within(radar.azimuth, radar.elevation, local)
}

fn above_horizon(a: DVec3, b: DVec3) -> bool {
    let reach = HORIZON * (a.y.max(0.0).sqrt() + b.y.max(0.0).sqrt());
    a.distance_squared(b) < reach * reach
}

/// Class that a radar takes a target for, or `None` for a decoy that it does not mind.
///
/// Decoys look like the unit that has released them. A radar that does not look for such units still sees something in the air, if it looks for that at all. A decoy that nobody has released looks like what the radar searches first, or like an aircraft if it searches for everything.
fn apparent(radar: &Radar, body: &Body) -> Option<Class> {
    match body.imitates {
        _ if body.class != Class::Decoy => Some(body.class),
        None => Some(radar.detects.first().copied().unwrap_or(Class::Aircraft)),
        Some(class) if class.sought(&radar.detects) => Some(class),
        Some(_) => radar.detects.iter().copied().find(|c| flies(*c)),
    }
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

    /// Share of the front of a target that land, things of the map and plants leave to an optic. The answer is kept until one of both has moved noticeably, or until what hides the target has fallen.
    fn shown(&mut self, terrain: &Terrain, statics: &Statics, optic: &Antenna<Optic>, me: UnitId, target: &Body, now: f64) -> f64 {
        let key = (me, optic.component, target.id);
        let (eye, losses) = (optic.place, statics.losses().len());
        if let Some(v) = self.views.get_mut(&key)
            && v.eye.distance(eye) + v.target.distance(target.position) < v.holds
            && !v.behind.is_some_and(|thing| statics.changed(thing, v.losses))
        {
            (v.used, v.losses) = (now, losses);
            return v.share;
        }
        let (low, high) = (target.hull.low, target.hull.high);
        // Share of the sight to a height that is left, or how deep it lies behind land.
        let mut behind = None;
        let mut seen = |height: f64| -> Result<f64, f64> {
            let point = (low + high) / 2.0;
            let point = target.position + target.into.inverse() * point.with_y(low.y + (high.y - low.y) * height);
            let land = over_land(eye, point, terrain);
            if let Some(depth) = land.and_then(|(from, to)| self.relief.hides(terrain, from, to)) {
                return Err(depth);
            }
            if let Some(Met { thing, .. }) = statics.hides(eye, point) {
                behind = Some(thing);
                return Ok(0.0);
            }
            Ok(self.relief.through_plants(terrain, eye, point))
        };
        let (share, depth) = match seen(CREST) {
            Ok(top) => ((top + seen(0.5).unwrap_or(0.0)) / 2.0, 0.0),
            Err(depth) => (0.0, depth),
        };
        // A target far below the crest needs some way to come into view.
        let holds = (SIGHT_SHIFT[0] * eye.distance(target.position)).max(SIGHT_SHIFT[1]).max(depth.min(SIGHT_SHIFT[2]));
        self.views.insert(key, View { eye, target: target.position, share, behind, losses, holds, used: now });
        share
    }
}

impl<'a> Scene<'a> {
    fn new(units: &[Unit], kinds: &'a [Arc<Kind>], sides: usize, hostile: impl Fn(SideId, SideId) -> bool, now: f64) -> Scene<'a> {
        let enemies = (0..sides * sides).map(|i| hostile(SideId(i / sides), SideId(i % sides))).collect();
        let mut scene = Scene { bodies: Vec::with_capacity(units.len()), classes: vec![], radars: vec![], optics: vec![], jammers: vec![], links: vec![], sides, enemies };
        for (unit, kind) in units.iter().zip(kinds) {
            if !unit.alive() {
                continue;
            }
            let body = scene.bodies.len();
            let highest = kind.equipment.iter().flat_map(|e| &e.mounts).map(|m| m.at.y).fold(0.0, f64::max);
            let s = &kind.def.signature;
            let size = reflecting(unit, now);
            let blip = Blip { position: unit.position, side: unit.side, loudest: s.front.max(*s.side).max(*s.rear) * size, body };
            match scene.classes.iter_mut().find(|(class, _)| *class == kind.def.class) {
                Some((_, list)) => list.push(blip),
                None => scene.classes.push((kind.def.class, vec![blip])),
            }
            scene.bodies.push(Body {
                id: unit.id,
                side: unit.side,
                class: kind.def.class,
                position: unit.position,
                velocity: unit.velocity,
                forward: unit.forward(),
                into: unit.attitude.inverse(),
                hull: kind.hull,
                top: unit.position + DVec3::Y * highest,
                echo: [*s.front * size, *s.side * size, *s.rear * size],
                prey: unit.prey(),
                imitates: unit.launch.map(|l| l.carrier).filter(|_| kind.def.class == Class::Decoy),
            });
            for (i, (e, state)) in kind.equipment.iter().zip(&unit.equipment).enumerate() {
                if !state.active() {
                    continue;
                }
                let mount = e.mounts[0];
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

    /// Hostile jammers that a radar receives: direction, and noise relative to that of the receiver when the beam points at them.
    fn noise(&self, radar: &Antenna<Radar>, air: &mut Airwaves, terrain: &Terrain, statics: &Statics, now: f64) -> Vec<(DVec3, f64)> {
        let me = &self.bodies[radar.body];
        let mut all = vec![];
        for j in &self.jammers {
            let from = &self.bodies[j.body];
            if j.spec.band != radar.spec.band || !self.hostile(me.side, from.side) || !above_horizon(j.place, radar.place) {
                continue;
            }
            let offset = j.place - radar.place;
            let distance = offset.length().max(1.0);
            let direction = offset / distance;
            if angles(j.into * -direction).0.abs() <= *j.spec.azimuth && air.line(terrain, statics, (me.id, radar.place), (from.id, j.place), now).0 {
                all.push((direction, (j.spec.range / distance).powi(2)));
            }
        }
        all
    }

    /// Everything that a radar would see now if no land lay between, from the strongest echo to the weakest.
    fn look(&self, radar: &Antenna<Radar>, noise: &[(DVec3, f64)]) -> Vec<Echo> {
        let me = &self.bodies[radar.body];
        let spec = radar.spec;
        let reach = spec.range.powi(4);
        let mut echoes = vec![];
        // Most targets are outside of the cone around a narrow sector, which is the cheapest to find out.
        let widest = spec.elevation[0].abs().max(spec.elevation[1].abs());
        let (axis, least) = (radar.into.inverse() * DVec3::NEG_Z, if *spec.azimuth < PI / 2.0 { spec.azimuth.cos() * widest.cos() - 1e-9 } else { -1.0 });
        for blip in self.sought(me.side, |class| class == Class::Decoy || class.sought(&spec.detects)) {
            let offset = blip.position - radar.place;
            let far = offset.length_squared().max(1.0);
            let along = offset.dot(axis);
            if least > 0.0 && (along < 0.0 || along * along < least * least * far) {
                continue;
            }
            let ratio = reach / (far * far);
            if ratio * blip.loudest < 1.0 {
                continue;
            }
            let (body, target) = (blip.body, &self.bodies[blip.body]);
            let Some(class) = apparent(spec, target) else { continue };
            if !above_horizon(radar.place, target.top) {
                continue;
            }
            let distance = far.sqrt();
            let direction = offset / distance;
            if !covers(spec, radar.into * direction) {
                continue;
            }
            let mut strength = ratio * cross_section(&target.echo, target.forward, direction);
            if let Some(limit) = spec.minimum_speed.filter(|v| **v > 0.0) {
                strength *= (target.velocity.dot(direction) / *limit).powi(2).clamp(CLUTTER_REST, 1.0);
            }
            if strength < 1.0 {
                continue;
            }
            strength /= 1.0 + noise.iter().map(|(from, level)| level * reception(from.dot(direction), *spec.beam)).sum::<f64>();
            if strength >= 1.0 {
                let hostile = self.hostile(me.side, target.side);
                echoes.push(Echo { body, class, hostile, wanted: hostile || me.prey == Some(target.id), strength, direction, distance });
            }
        }
        echoes.sort_by(|a, b| b.strength.total_cmp(&a.strength));
        echoes
    }

    /// Everything that an optic sees now, up to the distance at which haze hides it.
    fn watch(&self, optic: &Antenna<Optic>, visibility: f64, air: &mut Airwaves, terrain: &Terrain, statics: &Statics, random: &mut Random, now: f64) -> Vec<Sighting> {
        let me = &self.bodies[optic.body];
        let spec = optic.spec;
        let mut found = vec![];
        for blip in self.sought(me.side, |class| class.sought(&spec.detects) && !(spec.detects.is_empty() && class == Class::Decoy)) {
            let offset = blip.position - optic.place;
            if offset.length_squared() > visibility * visibility || self.bodies[blip.body].is_scenery() {
                continue;
            }
            let distance = offset.length().max(1.0);
            let direction = offset / distance;
            if !within(spec.azimuth, spec.elevation, optic.into * direction) {
                continue;
            }
            let (body, target) = (blip.body, &self.bodies[blip.body]);
            // The area that is seen has to grow with the square of the distance.
            let needed = (RECOGNIZED * distance / *spec.range).powi(2);
            let area = target.hull.shadow(target.into * direction);
            if area < needed || !above_horizon(optic.place, target.top.max(target.position)) || area * air.shown(terrain, statics, optic, me.id, target, now) < needed {
                continue;
            }
            let (right, up) = direction.any_orthonormal_pair();
            let across = SIGHT_ERROR * distance;
            let position = target.position + (right * random.normal() + up * random.normal()) * across + direction * LASER_ERROR * random.normal();
            let receding = target.velocity.dot(direction) + SPEED_ERROR * random.normal();
            let measurement = Measurement { time: now, position, sight: direction, receding, error: across.hypot(LASER_ERROR) };
            found.push(Sighting { body, hostile: self.hostile(me.side, target.side), class: target.class, measurement });
        }
        found
    }

    /// Echoes from the same place appear as one between them, weighted by their strength.
    fn measure(&self, radar: &Antenna<Radar>, echoes: &[&Echo], random: &mut Random, now: f64) -> Measurement {
        let total: f64 = echoes.iter().map(|e| e.strength).sum();
        let mean = |value: &dyn Fn(&Body) -> DVec3| echoes.iter().map(|e| value(&self.bodies[e.body]) * e.strength).sum::<DVec3>() / total;
        let (position, velocity) = (mean(&|b| b.position), mean(&|b| b.velocity));
        let offset = position - radar.place;
        let distance = offset.length().max(1.0);
        let sight = offset / distance;
        let clarity = total.max(1.0).sqrt();
        let error = distance * radar.spec.beam * (DIRECTION_ERROR[0] / clarity).max(DIRECTION_ERROR[1]);
        let (right, up) = sight.any_orthonormal_pair();
        let mut noisy = position + (right * random.normal() + up * random.normal()) * error + sight * (DISTANCE_ERROR / clarity * random.normal());
        noisy.y = noisy.y.max(0.0);
        Measurement { time: now, position: noisy, sight, receding: velocity.dot(sight) + SPEED_ERROR * random.normal(), error: error.max(1.0) }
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

/// Radar cross section in the direction from which a radar looks, blending smoothly between front, side and rear.
pub(crate) fn cross_section([front, side, rear]: &[f64; 3], forward: DVec3, direction: DVec3) -> f64 {
    let along = -forward.dot(direction);
    let end = if along > 0.0 { front } else { rear };
    side + (end - side) * along * along
}

/// Share of noise that enters an antenna that looks at an angle, given by its cosine, past the source.
fn reception(cosine: f64, beam: f64) -> f64 {
    let angle = cosine.clamp(-1.0, 1.0).acos();
    // Half of the noise enters at the edge of the beam.
    (-4.0 * std::f64::consts::LN_2 * (angle / beam).powi(2)).exp().max(SIDE_LOBE)
}

/// Whether the antenna of a radar points at single targets instead of covering its whole sector at rest.
fn turns(kind: &Kind, spec: &Radar) -> bool {
    let part = || kind.model.as_ref()?.mounts.get(spec.mount.as_ref()?)?.part.as_ref();
    !rotates(spec) && part().is_some()
}

fn rotates(spec: &Radar) -> bool {
    *spec.azimuth >= PI - 1e-6
}

impl Watch {
    /// Follows one target through the echoes of a look, given from the strongest to the weakest: the one near the expected place, or else a new one. Only echoes count that nothing hides.
    fn follow(&mut self, scene: &Scene, radar: &Antenna<Radar>, echoes: &[Echo], mut open: impl FnMut(&Echo) -> bool, cue: Signal, random: &mut Random, now: f64) {
        let patience = COAST.max(2.5 * *radar.spec.period);
        self.track.take_if(|t| now - t.time > patience);
        self.found = false;
        let mut strongest = |near: &dyn Fn(&Echo) -> bool| echoes.iter().find(|e| e.wanted && near(e) && open(e));
        let gate = |at: DVec3, slack: f64| {
            let offset = at - radar.place;
            let distance = offset.length().max(1.0);
            let direction = offset / distance;
            let width = radar.spec.beam / 2.0 + 3.0 * slack / distance;
            move |e: &Echo| (e.distance - distance).abs() < RANGE_GATE + 3.0 * slack && e.direction.angle_between(direction) < width
        };
        if let Some(t) = &self.track
            && let Some(followed) = strongest(&gate(t.at(now), t.error(now)))
            && strongest(&|e| e.strength > DISTRACTION * followed.strength).is_some()
        {
            self.track = None;
        }
        let center = match &self.track {
            Some(t) => Some((t.at(now), t.error(now))),
            None => {
                let near = |e: &Echo| matches!(cue, Signal::Track { position, .. } if scene.bodies[e.body].position.distance(position) < CUE_GATE);
                let near = strongest(&near);
                near.or_else(|| strongest(&|_| true)).map(|e| (scene.bodies[e.body].position, 0.0))
            }
        };
        let Some((at, slack)) = center else { return };
        let inside = gate(at, slack);
        let merged: Vec<&Echo> = echoes.iter().filter(|e| e.wanted && inside(e) && open(e)).collect();
        let Some(first) = merged.first() else { return };
        let m = scene.measure(radar, &merged, random, now);
        self.found = true;
        match &mut self.track {
            Some(t) => t.measure(&m),
            None => self.track = Some(Estimate::new(&m, first.class)),
        }
    }
}

impl World {
    /// Looks with every radar and optic whose turn it is, updates what the units and the sides know, and listens for hostile radars.
    pub(crate) fn sense(&mut self) {
        let now = self.time();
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
        self.deliver(&scene, now);
        for unit in &mut self.units {
            if let Some((target, ..)) = unit.launch.and_then(|l| l.target)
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

    fn watch(&mut self, scene: &Scene, optic: &Antenna<Optic>, now: f64) {
        let me = &scene.bodies[optic.body];
        let i = self.units.binary_search_by_key(&me.id, |u| u.id).unwrap();
        let period = *optic.spec.period;
        if me.side.is_some() && self.begins(i, optic.component, period, true, now) {
            let found = scene.watch(optic, self.visibility, &mut self.airwaves, &self.terrain, &self.statics, &mut self.random, now);
            self.report(scene, me, i, optic.component, found, now);
        }
    }

    fn look(&mut self, scene: &Scene, radar: &Antenna<Radar>, now: f64) {
        let me = &scene.bodies[radar.body];
        let i = self.units.binary_search_by_key(&me.id, |u| u.id).unwrap();
        if !self.begins(i, radar.component, *radar.spec.period, scene.radars.len() > CROWD, now) {
            return;
        }
        let noise = scene.noise(radar, &mut self.airwaves, &self.terrain, &self.statics, now);
        let mut echoes = scene.look(radar, &noise);
        let reports = radar.spec.role != RadarRole::Seeker && me.side.is_some();
        let mut open = |e: &Echo| self.airwaves.line(&self.terrain, &self.statics, (me.id, radar.place), (scene.bodies[e.body].id, scene.bodies[e.body].top), now).1;
        if reports {
            echoes.retain(&mut open);
        }

        let unit = &mut self.units[i];
        let cue = unit.cue(radar.component);
        let watch = &mut unit.senses.radars[radar.component];
        let loudest = noise.iter().filter(|(d, level)| *level > JAM_HEARD && covers(radar.spec, radar.into * *d)).max_by(|a, b| a.1.total_cmp(&b.1));
        watch.jam = loudest.map(|(direction, _)| {
            let (right, up) = direction.any_orthonormal_pair();
            (*direction + (right * self.random.normal() + up * self.random.normal()) * JAM_ERROR * *radar.spec.beam).normalize()
        });
        watch.follow(scene, radar, &echoes, |e| reports || open(e), cue, &mut self.random, now);
        if reports {
            let sighting = |e: &Echo| Sighting { body: e.body, hostile: e.hostile, class: e.class, measurement: scene.measure(radar, &[e], &mut self.random, now) };
            let matters = |e: &&Echo| !scene.bodies[e.body].is_scenery() || e.wanted;
            let found = echoes.iter().filter(matters).map(sighting).collect();
            self.report(scene, me, i, radar.component, found, now);
        }
    }

    /// Adds what a sensor of a unit has found to the knowledge of the unit and of its side, and sends it over the datalinks.
    fn report(&mut self, scene: &Scene, me: &Body, i: usize, component: usize, found: Vec<Sighting>, now: f64) {
        let Some(side) = me.side else { return };
        let unit = &mut self.units[i];
        let picture = &mut self.pictures[side.0];
        let (period, optical) = match &unit.kind.equipment[component].spec {
            Component::Optic(o) => (*o.period, true),
            Component::Radar(r) => (*r.period, false),
            _ => unreachable!("only radars and optics report"),
        };
        let watched = now + period + TICK;
        let times = Times { steady: now + TRUST.max(2.0 * period), fades: now + FADE.max(3.0 * period), watched, viewed: if optical { watched } else { f64::NEG_INFINITY } };
        let mut contacts = vec![];
        for Sighting { body, hostile, class, measurement: m } in found {
            let target = &scene.bodies[body];
            let (id, new) = picture.number(target.id);
            // Others hear rarely about what stands still.
            let turn = |time: f64| (time / RESTING + target.id.phase()).floor();
            let mut tells = target.velocity.length() > 0.1 || turn(now) > turn(now - period);
            let estimate = match find(&unit.senses.known, id) {
                Some(c) => {
                    let mut e = c.estimate;
                    e.measure(&m);
                    e
                }
                None => {
                    tells = true;
                    Estimate::new(&m, class)
                }
            };
            let mut contact = Contact { id, position: DVec3::ZERO, velocity: DVec3::ZERO, seen: now, error: 0.0, class, hostile, unit: target.id, estimate, times };
            contact.update(estimate, &times);
            match unit.senses.known.binary_search_by_key(&id, |c| c.id) {
                Ok(k) => unit.senses.known[k].update(estimate, &times),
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
            if let Component::Datalink(link) = &e.spec {
                // Reports count as fresh from their arrival, and their receivers do not watch the target themselves.
                let times = Times { steady: times.steady + *link.delay, fades: times.fades + *link.delay, watched: f64::NEG_INFINITY, viewed: f64::NEG_INFINITY };
                let contacts = contacts.iter().map(|c| Contact { times, ..c.clone() }).collect();
                self.airwaves.reports.push(Report { due: now + *link.delay, from: unit.id, component, contacts, lost: None });
            }
        }
    }

    /// Tells the units that notice it that a unit has come to its end, which ends its contact. They report it over their datalinks.
    ///
    /// The one whose hit has ended it notices it, an optic that watches it, and a crew that is near and has a free view. A radar only sees that flying targets fall or break up. The echo of others is lost to it, and it learns no more.
    pub(crate) fn witness(&mut self, gone: UnitId, by: Option<UnitId>) {
        let now = self.time();
        let World { units, airwaves, terrain, statics, pictures, .. } = self;
        let body = &units[units.binary_search_by_key(&gone, |u| u.id).expect("the unit still exists")];
        let (class, top) = (body.class(), body.position + DVec3::Y * body.kind.hull.high.y);
        let far = SMOKE.min(self.visibility);
        for unit in units.iter_mut().filter(|u| u.alive() && u.id != gone) {
            let Some(times) = unit.senses.known.iter().find(|c| c.unit == gone).map(|c| c.times) else { continue };
            let eye = unit.position + DVec3::Y * unit.kind.hull.high.y;
            let watches = now <= times.viewed || (flies(class) && now <= times.watched);
            let mut sees = || class != Class::Decoy && fights(unit.class()) && eye.distance(top) < far && airwaves.line(terrain, statics, (unit.id, eye), (gone, top), now).1;
            if by != Some(unit.id) && !watches && !sees() {
                continue;
            }
            unit.senses.lost.insert(gone);
            unit.senses.forget_lost();
            if let Some(side) = unit.side {
                pictures[side.0].strike_out(gone);
            }
            for (component, e) in unit.kind.equipment.iter().enumerate() {
                if let Component::Datalink(link) = &e.spec {
                    airwaves.reports.push(Report { due: now + *link.delay, from: unit.id, component, contacts: vec![], lost: Some(gone) });
                }
            }
        }
    }

    /// Hands the reports that have arrived to the members of the net that hear the sender. Every member listens in some ticks only, and then gets everything since the last time at once.
    fn deliver(&mut self, scene: &Scene, now: f64) {
        let tick = self.steps / STEPS_PER_TICK;
        let (due, waiting): (Vec<Report>, Vec<Report>) = std::mem::take(&mut self.airwaves.reports).into_iter().partition(|r| r.due <= now + TICK / 2.0);
        self.airwaves.reports = waiting;
        let mut arrivals = std::mem::take(&mut self.airwaves.arrivals);
        arrivals.push_back(Arrival::new(due, now));
        if arrivals.len() > HEARING as usize {
            arrivals.pop_front();
        }
        // Most members of a net hear the same senders, so that what these have sent is put together only once.
        let mut bundles: Vec<(Vec<Option<usize>>, News)> = vec![];
        // Number of the net of every antenna, because names take longer to compare.
        let mut names: Vec<(Option<SideId>, &str)> = vec![];
        let nets: Vec<usize> = scene
            .links
            .iter()
            .map(|l| (scene.bodies[l.body].side, l.spec.net.as_str()))
            .map(|name| {
                names.iter().position(|n| *n == name).unwrap_or_else(|| {
                    names.push(name);
                    names.len() - 1
                })
            })
            .collect();
        for (link, net) in scene.links.iter().zip(&nets) {
            let to = &scene.bodies[link.body];
            if !(tick + to.id.0 as u64).is_multiple_of(HEARING) {
                continue;
            }
            let mut hears = |(from, component): (UnitId, usize)| {
                // The antennas are in the order of the units and their components.
                let Ok(i) = scene.links.binary_search_by_key(&(from, component), |l| (scene.bodies[l.body].id, l.component)) else { return false };
                let sender = &scene.links[i];
                let range = link.spec.range.min(*sender.spec.range);
                let connected = nets[i] == *net && sender.place.distance_squared(link.place) <= range * range;
                connected && above_horizon(sender.place, link.place) && self.airwaves.line(&self.terrain, &self.statics, (from, sender.place), (to.id, link.place), now).0
            };
            let receiver = self.units.binary_search_by_key(&to.id, |u| u.id).unwrap();
            if let Some(target) = self.units[receiver].quarry() {
                // A missile in flight listens for news about its target only.
                let news = arrivals.iter().flat_map(|a| &a.news).filter_map(|(from, n)| Some((*from, find(&n.contacts, target)?)));
                let heard: Vec<&Contact> = news.filter(|(from, _)| hears(*from)).map(|(_, c)| c).collect();
                heard.into_iter().for_each(|c| merge(&mut self.units[receiver].senses.known, c, now));
                continue;
            }
            let heard: Vec<Option<usize>> = arrivals.iter_mut().map(|a| a.heard_by(to.id, &mut hears, now)).collect();
            if heard.iter().all(|h| h.is_none()) {
                continue;
            }
            let i = bundles.iter().position(|(from, _)| *from == heard).unwrap_or_else(|| {
                let mut bundle = News::default();
                arrivals.iter().zip(&heard).filter_map(|(a, h)| Some(&a.bundles[(*h)?].1)).for_each(|n| bundle.add(&n.contacts, n.lost.iter().copied(), now));
                bundles.push((heard, bundle));
                bundles.len() - 1
            });
            let senses = &mut self.units[receiver].senses;
            merge_all(&mut senses.known, &bundles[i].1.contacts, now);
            senses.lost.extend(&bundles[i].1.lost);
            // Some reports about them may still have been on their way.
            senses.forget_lost();
        }
        self.airwaves.arrivals = arrivals;
    }

    /// Turns every antenna toward its target, or rotates it if it covers all directions.
    fn turn_antennas(&mut self, now: f64) {
        for unit in &mut self.units {
            unit.senses.radars.resize_with(unit.equipment.len(), Watch::default);
            let kind = unit.kind.clone();
            for (i, e) in kind.equipment.iter().enumerate() {
                let Component::Radar(spec) = &e.spec else { continue };
                if !unit.equipment[i].active() || !unit.alive() {
                    unit.senses.radars[i] = Watch::default();
                    continue;
                }
                if rotates(spec) {
                    unit.equipment[i].scan += TICK / spec.period.max(TICK);
                    continue;
                }
                // Fire control points its directors itself.
                if !turns(&kind, spec) || crate::weapons::turret(&kind, i).is_some() {
                    continue;
                }
                let place = unit.place(e.mounts[0].at);
                let toward = match unit.cue(i) {
                    Signal::Track { position, .. } => Some(position - place),
                    Signal::Bearing(direction) => Some(direction),
                    _ => unit.guard(i, spec, now).map(|p| p - place),
                };
                let (azimuth, elevation) = toward.map_or((0.0, 0.0), |d| angles((unit.attitude * facing(e.mounts[0].direction)).inverse() * d.normalize_or(DVec3::NEG_Z)));
                let state = &mut unit.equipment[i];
                let most = *spec.turn_rate * TICK;
                let wrap = |a: f64| (a + PI).rem_euclid(2.0 * PI) - PI;
                state.azimuth = wrap(state.azimuth + wrap(azimuth - state.azimuth).clamp(-most, most));
                state.elevation += (elevation - state.elevation).clamp(-most, most);
            }
        }
    }

    /// Finds the hostile radars that every warning receiver hears.
    fn listen(&mut self, scene: &Scene, now: f64) {
        let tick = self.steps / STEPS_PER_TICK;
        for unit in &mut self.units {
            if !(tick + unit.id.0 as u64).is_multiple_of(LISTENING) {
                continue;
            }
            unit.senses.threats.clear();
            if !unit.alive() {
                continue;
            }
            for (e, state) in unit.kind.equipment.iter().zip(&unit.equipment) {
                let Component::Warning(spec) = &e.spec else { continue };
                if !state.active() {
                    continue;
                }
                let place = unit.position + unit.attitude * e.mounts[0].at;
                for radar in &scene.radars {
                    let from = &scene.bodies[radar.body];
                    let offset = radar.place - place;
                    let strength = (spec.reach * *radar.spec.range).powi(2) / offset.length_squared().max(1.0);
                    if strength < 1.0 || !scene.hostile(unit.side, from.side) || !spec.bands.contains(&radar.spec.band) || !above_horizon(radar.place, place) {
                        continue;
                    }
                    let direction = offset.normalize_or(DVec3::Y);
                    if covers(radar.spec, radar.into * -direction) && self.airwaves.line(&self.terrain, &self.statics, (unit.id, place), (from.id, radar.place), now).0 {
                        unit.senses.threats.push(Threat { direction, role: radar.spec.role, band: radar.spec.band.clone(), strength });
                    }
                }
            }
            unit.senses.threats.sort_by(|a, b| b.role.cmp(&a.role).then(b.strength.total_cmp(&a.strength)));
        }
    }

    /// Radars that the warning receivers of a unit hear now, the most dangerous one first.
    pub fn threats(&self, unit: UnitId) -> Vec<Threat> {
        self.get(unit).map_or(vec![], |u| u.senses.threats.clone())
    }

    /// Contacts that a unit may use: those of its own radars and optics and those that it has received over its datalinks, sorted by id.
    pub fn known(&self, unit: UnitId) -> &[Contact] {
        self.get(unit).map_or(&[], |u| &u.senses.known)
    }
}

impl Unit {
    /// Place to which a turning antenna points: the chosen target, or the nearest hostile contact that no other antenna of the unit has taken.
    fn guard(&mut self, component: usize, spec: &Radar, now: f64) -> Option<DVec3> {
        let suits = |c: &&Contact| c.class.sought(&spec.detects);
        let known = &self.senses.known;
        if let Some(c) = self.target.and_then(|t| find(known, t)).filter(suits) {
            return Some(c.at(now));
        }
        let current = self.senses.radars[component].guarded.and_then(|id| find(known, id));
        let taken = |c: &Contact| self.senses.radars.iter().enumerate().any(|(i, w)| i != component && w.guarded == Some(c.id));
        let distance = |c: &Contact| c.at(now).distance_squared(self.position);
        let chosen = current.or_else(|| known.iter().filter(|c| c.hostile && !taken(c)).filter(suits).min_by(|a, b| distance(a).total_cmp(&distance(b))));
        let (id, place) = (chosen.map(|c| c.id), chosen.map(|c| c.at(now)));
        self.senses.radars[component].guarded = id;
        place
    }

    /// Current value of a signal that the unit offers to its logic.
    pub(crate) fn sense(&self, source: Source, now: f64, terrain: &Terrain) -> Signal {
        let track = |position: DVec3, velocity: DVec3, time: f64| Signal::Track { position: position + velocity * (now - time), velocity };
        match source {
            Source::Time => Signal::Number(now - self.born),
            Source::Altitude => Signal::Number(self.position.y),
            Source::Height => Signal::Number(self.position.y - terrain.surface(self.position.x, self.position.z)),
            Source::Speed => Signal::Number(self.velocity.length()),
            Source::Launch => {
                let start = self.launch.and_then(|l| l.target.map(|(_, position, velocity)| (position, velocity, l.time)));
                self.senses.assigned.or(start).map_or(Signal::Empty, |(position, velocity, time)| track(position, velocity, time))
            }
            Source::Track(i) => match &self.kind.equipment[i].spec {
                Component::Radar(_) => {
                    let watch = &self.senses.radars[i];
                    watch.track.filter(|_| watch.found).map_or(Signal::Empty, |t| track(t.position, t.velocity, t.time))
                }
                _ => {
                    let contact = self.target.filter(|_| self.equipment[i].active()).and_then(|t| find(&self.senses.known, t));
                    contact.map_or(Signal::Empty, |c| Signal::Track { position: c.at(now), velocity: c.velocity_at(now) })
                }
            },
            Source::Jam(i) => self.senses.radars[i].jam.map_or(Signal::Empty, Signal::Bearing),
            Source::Threat => self.senses.threats.first().map_or(Signal::Empty, |t| Signal::Bearing(t.direction)),
        }
    }
}
