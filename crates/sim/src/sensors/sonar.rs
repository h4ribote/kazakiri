//! Sonars: what they hear in the water, the pings that betray and find, and what becomes of both.
//!
//! A listener learns directions. They become a contact when they tell the place well enough, or when a ping has measured it.

use super::homing::{Echo, lures};
use super::link::Report;
use super::{Airwaves, TRUST};
use crate::event::{Event, Refusal};
use crate::picture::{Contact, ContactId, Estimate, SILENCE, Times, memory, merge};
use crate::sound::trace::{Expected, Heard, Plot, Trace};
use crate::sound::{self, echo_reach, passage, reach, strength};
use crate::unit::{MotionState, SideId, Unit, UnitId};
use crate::world::{TICK, World};
use glam::{DVec2, DVec3};
use kazakiri_data::unit::component::{Datalink, Sonar};
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_terrain::Terrain;
use std::collections::{BTreeMap, BTreeSet};

/// Name of a ping in events. No component has it.
pub const PING: &str = "ping";
/// Noise that a listener expects of an unknown source, and what is expected of its movement and of the error of that guess.
const USUAL_NOISE: f64 = 20.0;
const EXPECTED: Expected = Expected { speed: 5.0, noise: 0.75 };
/// The same for a torpedo.
const TORPEDO_NOISE: f64 = 60.0;
const TORPEDO: Expected = Expected { speed: 18.0, noise: 0.25 };
/// Standard deviation of the logarithm of the distance by which loudness varies from one moment to the next.
const FLUTTER: f64 = 0.2;
/// The same for a sound whose loudness tells nothing, and the distance that it then stands for.
const NO_HINT: f64 = 3.0;
const ANYWHERE: f64 = 5000.0;
/// Time in seconds of listening after which the crew knows what it hears, and the strength from which every second counts in full.
const RECOGNIZING: f64 = 20.0;
const CLEAR: f64 = 2.0;
/// Errors of an echo: of its distance as a share of it, and of its direction as a share of that of a sound that is just heard.
const ECHO: [f64; 2] = [0.02, 0.5];
/// Distance at which a ping is heard, as a multiple of that at which it finds something.
const PING_HEARD: f64 = 3.0;
/// Time in seconds without a ping of a source after which the next one is news.
const QUIET: f64 = 60.0;
/// Share of the side of a boat on the ground that stands out from it.
const BOTTOMED: f64 = 0.5;
/// Noise of a boat that breaks free from the ground.
const BREAKING_FREE: f64 = 200.0;
/// Noise of a hull that breaks.
const BREAKING_UP: f64 = 400.0;
/// Time in seconds between two reports of a sound over a datalink.
const TELLING: f64 = 5.0;
/// Movement after which the land between two units is looked for again, as a share of their distance and in metres.
const SHIFT: [f64; 2] = [0.015, 5.0];
/// Distance in metres at which a crew without a sonar notices the noise 1, and the error of the direction in radians.
const HULL: f64 = 120.0;
const ROUGHLY: f64 = 0.15;
/// Water in metres between a towed sonar and the ground.
const OFF_GROUND: f64 = 5.0;

/// Something that a unit hears in the water, with everything that it has worked out about it.
#[derive(Clone, Debug)]
pub struct Sound {
    /// Number that the source also has as a contact.
    pub id: ContactId,
    /// What the crew takes the source for, and whether it is hostile, once it has listened long enough.
    pub class: Option<Class>,
    pub hostile: Option<bool>,
    /// Place of the last listener, direction in which it heard the source, and strength of the sound, which is 1 when it is just heard.
    pub from: DVec3,
    pub direction: DVec3,
    pub strength: f64,
    /// Times of the first and of the last sound, and of the last ping of the source.
    pub since: f64,
    pub time: f64,
    pub pinged: Option<f64>,
    /// Depth of the middle of the source, which only an echo tells.
    pub depth: Option<f64>,
    trace: Trace,
    /// What the unit itself has heard last.
    heard: Heard,
    /// Seconds of listening, of which faint ones count less.
    listened: f64,
    /// Time of the last report over the datalinks.
    told: f64,
    /// Times of the last bearings from other listeners, and whether some from buoys have arrived since the place was worked out.
    others: BTreeMap<UnitId, f64>,
    news: bool,
    pub(crate) unit: UnitId,
}

impl Sound {
    /// Where the source is expected at a time, with the ellipse of the standard deviation.
    pub fn plot(&self, time: f64) -> Plot {
        self.trace.plot(time)
    }

    /// Whether the place is known well enough for a contact.
    pub fn is_fixed(&self) -> bool {
        self.trace.is_fixed()
    }
}

/// Direction in which a unit hears something, for the others of its net.
#[derive(Clone, Debug)]
pub(super) struct Bearing {
    id: ContactId,
    unit: UnitId,
    class: Option<Class>,
    hostile: Option<bool>,
    by: UnitId,
    /// It comes from a buoy, whose bearings only others make a place of.
    by_buoy: bool,
    from: DVec3,
    strength: f64,
    heard: Heard,
}

/// Land in the water between two units.
pub(super) struct Water {
    ends: (DVec3, DVec3),
    open: bool,
    /// Movement of both ends after which it is checked again.
    holds: f64,
    pub used: f64,
}

/// Unit in the water as sonars meet it.
pub(super) struct Source {
    pub id: UnitId,
    side: Option<SideId>,
    pub class: Class,
    pub at: DVec3,
    pub noise: f64,
}

/// What a listener catches of a source at one moment.
struct Catch {
    unit: UnitId,
    class: Class,
    from: DVec3,
    /// Direction to the east and to the south, its standard deviation in radians, and the strength.
    toward: DVec2,
    error: f64,
    strength: f64,
    kind: Kind,
}

enum Kind {
    /// Noise that was heard for some seconds, by a sonar with a reach.
    Noise { seconds: f64, reach: f64 },
    /// Ping of the source, whose loudness tells nothing about the distance.
    Ping,
    /// Echo of the own ping with its distance and the depth of the source.
    Echo { distance: f64, depth: f64 },
}

pub(super) fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

impl Airwaves {
    /// Whether no land lies in the water between two units. The answer is kept until both have moved noticeably.
    pub(super) fn is_open(&mut self, terrain: &Terrain, a: (UnitId, DVec3), b: (UnitId, DVec3), now: f64) -> bool {
        let (first, second) = if a.0 < b.0 { (a, b) } else { (b, a) };
        let key = (first.0, second.0);
        if let Some(w) = self.waters.get_mut(&key)
            && w.ends.0.distance(first.1) + w.ends.1.distance(second.1) < w.holds
        {
            w.used = now;
            return w.open;
        }
        let open = !terrain.blocks(first.1, second.1);
        let holds = (SHIFT[0] * first.1.distance(second.1)).max(SHIFT[1]);
        self.waters.insert(key, Water { ends: (first.1, second.1), open, holds, used: now });
        open
    }
}

impl Unit {
    /// Middle of the part of a unit that is under water.
    pub(super) fn keel(&self) -> DVec3 {
        let Motion::Ship(spec) = &self.kind.def.motion else { return self.position };
        self.position.with_y(-*spec.draft / 2.0 - self.dive().map_or(0.0, |(d, _)| d.sunk))
    }

    /// Share of the highest speed of a ship at any depth, or of a torpedo.
    fn haste(&self) -> f64 {
        match &self.kind.def.motion {
            Motion::Ship(spec) => self.velocity.with_y(0.0).length() / spec.dive.as_ref().map_or(*spec.max_speed, |d| d.max_speed.max(*spec.max_speed)),
            Motion::Torpedo(spec) => self.velocity.length() / *spec.speed,
            _ => 0.0,
        }
    }

    /// Whether the unit is in the water, where sonars meet it.
    fn is_afloat(&self) -> bool {
        match &self.motion {
            MotionState::Ship(_) => true,
            MotionState::Torpedo(s) => s.wet,
            MotionState::Buoy => self.position.y <= 0.0,
            MotionState::Cloud => self.position.y < 0.0,
            _ => false,
        }
    }

    /// Noise that the unit makes in the water now. A boat that rests on the ground is silent.
    pub fn noise(&self) -> f64 {
        let Some(noise) = self.kind.def.noise.filter(|_| self.alive() && self.is_afloat()) else { return 0.0 };
        match self.dive() {
            Some((dive, _)) if dive.breaking_free().is_some() => BREAKING_FREE,
            Some((dive, _)) if dive.bottomed => 0.0,
            _ => sound::noise(noise.quiet, noise.full, self.haste()),
        }
    }

    /// Share of its range that a sonar of the unit keeps at the present speed.
    pub fn hearing(&self, sonar: &Sonar) -> f64 {
        reach(1.0, *sonar.deaf_at, self.velocity.with_y(0.0).length())
    }

    /// Time of the last ping of the unit.
    pub fn pinged(&self) -> Option<f64> {
        self.senses.pinged
    }

    /// Whether the cable of a towed sonar hangs as it should at the present speed. Other sonars need none.
    pub fn trails(&self, sonar: &Sonar) -> bool {
        sonar.towed.is_none_or(|t| (*t.speed[0]..=*t.speed[1]).contains(&self.velocity.with_y(0.0).length()))
    }

    /// Whether a sonar hears now, which that of a buoy does not while it falls. One on the cable of a helicopter is out only while it hangs in the water.
    pub fn listens(&self, component: usize) -> bool {
        let Component::Sonar(sonar) = &self.kind.equipment[component].spec else { return false };
        self.works(component) && self.trails(sonar) && (!matches!(self.motion, MotionState::Buoy) || self.is_afloat())
    }

    /// Sonars of the unit with their places among the components.
    pub fn sonars(&self) -> impl Iterator<Item = (usize, &Sonar)> {
        self.kind.equipment.iter().enumerate().filter_map(|(i, e)| if let Component::Sonar(s) = &e.spec { Some((i, s)) } else { None })
    }

    /// Place at which a sonar hears.
    pub(crate) fn ear(&self, component: usize, sonar: &Sonar, terrain: &Terrain) -> DVec3 {
        let keel = if sonar.dipped.is_some() { self.position.with_y(0.0) } else { self.keel() };
        let depth = match (&self.motion, sonar.towed, sonar.dipped) {
            // The hydrophone of a buoy hangs at its mount.
            (MotionState::Buoy, ..) => -self.mount(component, 0).at.y,
            (_, Some(towed), _) => *towed.depth,
            (.., Some(dipped)) => *dipped.depth,
            _ => 0.0,
        };
        keel.with_y((keel.y - depth).max(terrain.ground(keel.x, keel.z) + OFF_GROUND).min(keel.y))
    }

    /// Whether a sonar covers a direction in the plane.
    pub(super) fn hears_toward(&self, sonar: &Sonar, offset: DVec2) -> bool {
        sonar.towed.is_some() || sonar.dipped.is_some() || flat(self.forward()).angle_to(offset).abs() <= *sonar.azimuth
    }

    /// Whether the crew hears with one of its sonars how a hull breaks at a place, if no land lies between them.
    pub(super) fn hears_break(&self, terrain: &Terrain, layer: Option<f64>, at: DVec3) -> bool {
        self.torpedo().is_none()
            && self.sonars().any(|(component, sonar)| {
                let from = self.ear(component, sonar, terrain);
                let offset = flat(at - from);
                let reach = *sonar.range * self.hearing(sonar) * passage(terrain, layer, from, at);
                self.listens(component) && self.hears_toward(sonar, offset) && strength(BREAKING_UP, reach, offset.length()) >= 1.0
            })
    }

    /// Takes in the bearings that other units have reported. Only units with a sonar make something of them.
    pub(super) fn join(&mut self, bearings: &[Bearing]) {
        if self.sonars().next().is_none() {
            return;
        }
        for b in bearings.iter().filter(|b| b.by != self.id && !self.senses.lost.contains(&b.unit)) {
            let i = match self.senses.sounds.iter().position(|s| s.unit == b.unit) {
                Some(i) if self.senses.sounds[i].others.get(&b.by).is_some_and(|t| *t >= b.heard.time) => continue,
                Some(i) => {
                    self.senses.sounds[i].trace.hear(&b.heard);
                    i
                }
                None => {
                    let sound = Sound {
                        id: b.id,
                        class: b.class,
                        hostile: b.hostile,
                        from: b.from,
                        direction: DVec3::new(b.heard.direction.x, 0.0, b.heard.direction.y),
                        strength: b.strength,
                        since: b.heard.time,
                        time: b.heard.time,
                        pinged: None,
                        depth: None,
                        trace: Trace::new(&b.heard, if b.class == Some(Class::Torpedo) { &TORPEDO } else { &EXPECTED }),
                        heard: b.heard,
                        listened: 0.0,
                        told: b.heard.time,
                        others: BTreeMap::new(),
                        news: false,
                        unit: b.unit,
                    };
                    let i = self.senses.sounds.partition_point(|s| s.id < b.id);
                    self.senses.sounds.insert(i, sound);
                    i
                }
            };
            let sound = &mut self.senses.sounds[i];
            sound.time = sound.time.max(b.heard.time);
            (sound.class, sound.hostile) = (sound.class.or(b.class), sound.hostile.or(b.hostile));
            sound.others.insert(b.by, b.heard.time);
            sound.news |= b.by_buoy;
        }
    }
}

impl World {
    /// What a unit hears in the water, sorted by id.
    pub fn sounds(&self, unit: UnitId) -> &[Sound] {
        self.get(unit).map_or(&[], |u| &u.senses.sounds)
    }

    /// Least noise that a ship probably makes, as far as the crew can tell from its loudness once its place is known. It takes into account that a ship lies on the surface, above the layer.
    pub fn loudness(&self, sound: &Sound) -> Option<f64> {
        if !sound.is_fixed() || sound.class != Some(Class::Ship) {
            return None;
        }
        let [quieter, deviation] = sound.trace.misleads();
        let at = sound.plot(self.time()).at;
        let share = passage(&self.terrain, self.layer, sound.from, DVec3::new(at.x, 0.0, at.y));
        Some(USUAL_NOISE * (-2.0 * (quieter + deviation)).exp() / (share * share))
    }

    /// Depth of the border between warm and cold water, if there is one.
    pub fn layer(&self) -> Option<f64> {
        self.layer
    }

    /// Everything in the water that is not of a side.
    pub(super) fn sources(&self, side: Option<SideId>) -> Vec<Source> {
        let afloat = self.units.iter().filter(|u| u.alive() && u.side != side && u.is_afloat());
        afloat.map(|u| Source { id: u.id, side: u.side, class: u.class(), at: u.keel(), noise: u.noise() }).collect()
    }

    /// Listens with every sonar whose turn it is, lets automatic crews ping that have the order, and gives up what has been silent for long.
    pub(super) fn listen_in_water(&mut self, now: f64) {
        let pings: Vec<UnitId> = self.units.iter().filter(|u| u.alive() && !u.manned && u.orders.given.ping).map(|u| u.id).collect();
        // Those that cannot ping yet try again.
        pings.into_iter().for_each(|id| _ = self.ping(id));
        for i in 0..self.units.len() {
            let kind = self.units[i].kind.clone();
            let mut heard = false;
            for (component, e) in kind.equipment.iter().enumerate() {
                let Component::Sonar(sonar) = &e.spec else { continue };
                let Some(side) = self.units[i].side.filter(|_| self.units[i].alive() && self.units[i].listens(component)) else { continue };
                if self.units[i].torpedo().is_some() {
                    if self.units[i].is_running() && self.begins(i, component, *sonar.period, true, now) {
                        self.home(i, component, now);
                    }
                } else if self.begins(i, component, *sonar.period, true, now) {
                    let caught = self.catch(i, (component, sonar), side, now);
                    heard |= !caught.is_empty();
                    caught.into_iter().for_each(|c| _ = self.take_in(i, side, c, now));
                }
            }
            let deaf = (0..kind.equipment.len()).all(|component| !self.units[i].listens(component));
            if let Some(side) = self.units[i].side.filter(|_| deaf && self.units[i].alive()) {
                let caught = self.catch_without_sonar(i, side, now);
                heard |= !caught.is_empty();
                caught.into_iter().for_each(|c| _ = self.take_in(i, side, c, now));
            }
            self.units[i].senses.sounds.retain(|s| now - s.time <= SILENCE);
            if heard || self.units[i].senses.sounds.iter().any(|s| s.news) {
                self.plot(i, now);
            }
        }
    }

    /// Torpedoes so near that the crew of a ship hears their screws through the hull or sees their track, once in every second.
    fn catch_without_sonar(&mut self, i: usize, side: SideId, now: f64) -> Vec<Catch> {
        let me = &self.units[i];
        let turn = |time: f64| (time + me.id.phase()).floor();
        if !matches!(me.motion, MotionState::Ship(_)) || turn(now) == turn(now - TICK) {
            return vec![];
        }
        let (id, from) = (me.id, me.keel());
        let mut all = vec![];
        for s in self.sources(Some(side)).into_iter().filter(|s| s.class == Class::Torpedo) {
            let offset = flat(s.at - from);
            let loud = strength(s.noise, HULL, offset.length());
            if loud >= 1.0 && self.airwaves.is_open(&self.terrain, (id, from), (s.id, s.at), now) {
                let error = sound::error(ROUGHLY, loud);
                all.push(Catch { unit: s.id, class: s.class, from, toward: DVec2::from_angle(offset.to_angle() + error * self.random.normal()), error, strength: loud, kind: Kind::Noise { seconds: 1.0, reach: HULL } });
            }
        }
        all
    }

    /// Everything that a sonar of a unit hears now.
    fn catch(&mut self, i: usize, (component, sonar): (usize, &Sonar), side: SideId, now: f64) -> Vec<Catch> {
        let sources = self.sources(Some(side));
        let me = &self.units[i];
        let (id, from) = (me.id, me.ear(component, sonar, &self.terrain));
        let reach = *sonar.range * me.hearing(sonar);
        let mut all = vec![];
        for s in sources.iter().filter(|s| s.noise > 0.0 && sonar.seeks(s.class)) {
            let offset = flat(s.at - from);
            // Most sources are too faint in any water, which is the cheapest to find out.
            if strength(s.noise, reach, offset.length()) < 1.0 || !me.hears_toward(sonar, offset) {
                continue;
            }
            let loud = strength(s.noise, reach * passage(&self.terrain, self.layer, from, s.at), offset.length());
            if loud >= 1.0 && self.airwaves.is_open(&self.terrain, (id, from), (s.id, s.at), now) {
                let error = sound::error(*sonar.error, loud);
                all.push(Catch { unit: s.id, class: s.class, from, toward: DVec2::from_angle(offset.to_angle() + error * self.random.normal()), error, strength: loud, kind: Kind::Noise { seconds: *sonar.period, reach } });
            }
        }
        all
    }

    /// Adds what a unit has caught of a source to what it knows of it, and gives its number.
    fn take_in(&mut self, i: usize, side: SideId, c: Catch, now: f64) -> ContactId {
        let hostile = self.hostile(Some(side), self.get(c.unit).and_then(|u| u.side));
        let (id, new) = self.pictures[side.0].hear(c.unit, now);
        if new {
            self.events.push(Event::Heard { side, contact: id });
        }
        let unit = &mut self.units[i];
        // What a buoy hears counts for whoever has dropped it as well.
        self.progress.heard.extend([Some(unit.id), unit.launch.map(|l| l.by)].into_iter().flatten().map(|by| (by, c.unit)));
        // The screws of a torpedo are unmistakable, and all torpedoes are about equally loud and fast.
        let runs = c.class == Class::Torpedo;
        let (usual, expected) = if runs { (TORPEDO_NOISE, TORPEDO) } else { (USUAL_NOISE, EXPECTED) };
        let (distance, flutter) = match c.kind {
            Kind::Noise { reach, .. } => (sound::distance(usual, reach, c.strength) * (FLUTTER * self.random.normal()).exp(), FLUTTER),
            _ => (ANYWHERE, NO_HINT),
        };
        let heard = Heard { time: now, from: flat(c.from), velocity: flat(unit.velocity), direction: c.toward, error: c.error, distance, flutter };
        let sounds = &mut unit.senses.sounds;
        let known = sounds.iter().position(|s| s.unit == c.unit);
        // A number that was given up in between is replaced.
        let known = known.filter(|k| sounds[*k].id == id || { sounds.remove(*k); false });
        let direction = DVec3::new(c.toward.x, 0.0, c.toward.y);
        let k = known.unwrap_or_else(|| {
            let sound = Sound { id, class: None, hostile: None, from: c.from, direction, strength: c.strength, since: now, time: now, pinged: None, depth: None, trace: Trace::new(&heard, &expected), heard, listened: 0.0, told: f64::NEG_INFINITY, others: BTreeMap::new(), news: false, unit: c.unit };
            let k = sounds.partition_point(|s| s.id < id);
            sounds.insert(k, sound);
            k
        });
        let sound = &mut sounds[k];
        (sound.from, sound.direction, sound.strength, sound.time, sound.heard) = (c.from, direction, c.strength, now, heard);
        if known.is_some() && !matches!(c.kind, Kind::Echo { .. }) {
            sound.trace.hear(&heard);
        }
        match c.kind {
            Kind::Noise { seconds, .. } => sound.listened += seconds * (c.strength / CLEAR).min(1.0),
            Kind::Ping => sound.pinged = Some(now),
            Kind::Echo { distance, depth } => {
                sound.trace.locate(&Heard { distance, flutter: ECHO[0], ..heard });
                sound.depth = Some(depth);
            }
        }
        // Pings and echoes tell at once what they come from.
        if runs || !matches!(c.kind, Kind::Noise { .. }) || sound.listened >= RECOGNIZING {
            (sound.class, sound.hostile) = (Some(c.class), Some(hostile));
        }
        id
    }

    /// Makes contacts of the sounds of a unit whose place is well enough known, also from bearings of buoys alone, and reports both over its datalinks from time to time.
    fn plot(&mut self, i: usize, now: f64) {
        let unit = &mut self.units[i];
        let Some(side) = unit.side else { return };
        let own = flat(unit.position);
        let (mut contacts, mut bearings) = (vec![], vec![]);
        for sound in unit.senses.sounds.iter_mut().filter(|s| s.time == now || s.news) {
            sound.news = false;
            let hears = sound.time == now;
            let fix = sound.trace.fix(own, now);
            let mut place = None;
            if let Some((plot, class)) = fix.zip(sound.class) {
                let position = DVec3::new(plot.at.x, -sound.depth.unwrap_or(0.0), plot.at.y);
                let velocity = DVec3::new(plot.velocity.x, 0.0, plot.velocity.y);
                let error = plot.ellipse().0[0];
                let estimate = Estimate::heard(position, velocity, error, now, class);
                let times = Times { steady: now + TRUST, fades: now + memory(class), watched: f64::NEG_INFINITY, viewed: f64::NEG_INFINITY, lit: f64::NEG_INFINITY };
                let contact = Contact { id: sound.id, position, velocity, seen: sound.time, error, class, hostile: sound.hostile == Some(true), under: matches!(class, Class::Submarine | Class::Mine), unit: sound.unit, estimate, times, first: now };
                let known = &mut unit.senses.known;
                match known.binary_search_by_key(&sound.id, |c| c.id) {
                    Ok(k) if known[k].yields_to_sound(now) => {
                        (known[k].under, known[k].class) = (contact.under, class);
                        known[k].update(estimate, &times);
                    }
                    Ok(_) => {}
                    Err(k) => known.insert(k, contact.clone()),
                }
                let picture = &mut self.pictures[side.0];
                if picture.get(sound.id).is_none() && contact.hostile {
                    self.events.push(Event::Detected { side, contact: sound.id });
                }
                merge(&mut picture.contacts, &contact, now);
                place = Some(contact);
            }
            if now - sound.told >= TELLING {
                sound.told = now;
                contacts.extend(place);
                if !hears {
                    continue;
                }
                bearings.push(Bearing { id: sound.id, unit: sound.unit, class: sound.class, hostile: sound.hostile, by: unit.id, by_buoy: unit.kind.def.is_listener(), from: sound.from, strength: sound.strength, heard: sound.heard });
            }
        }
        if bearings.is_empty() && contacts.is_empty() {
            return;
        }
        let links: Vec<(usize, Datalink)> = unit.kind.equipment.iter().enumerate().filter_map(|(k, e)| if let Component::Datalink(l) = &e.spec { Some((k, l.clone())) } else { None }).filter(|(_, l)| l.mode.tells()).collect();
        for (component, link) in links {
            let contacts = contacts.iter().map(|c| Contact { times: c.times.reported(*link.delay), ..c.clone() }).collect();
            self.airwaves.reports.push(Report { due: now + *link.delay, from: unit.id, component, relayed: false, contacts, bearings: bearings.clone(), lost: BTreeSet::new() });
        }
    }

    /// Whether a unit could ping now, with the sonar that it would use, or the reason why it cannot.
    pub fn can_ping(&self, unit: &Unit) -> Result<usize, Refusal> {
        let now = self.time();
        let able: Vec<(usize, &Sonar)> = unit.sonars().filter(|(_, s)| s.ping.is_some()).collect();
        let state = |i: usize| &unit.equipment[i];
        if able.is_empty() || !unit.alive() {
            return Err(Refusal::Unknown);
        }
        if able.iter().all(|(i, _)| !state(*i).working) {
            return Err(Refusal::Broken);
        }
        let Some((i, sonar)) = able.into_iter().find(|(i, _)| unit.listens(*i)) else { return Err(unit.dipped().and_then(|_| self.can_dip(unit).err()).unwrap_or(Refusal::Folded)) };
        if unit.senses.pinged.is_some_and(|last| now - last < *sonar.interval) { Err(Refusal::NotReady) } else { Ok(i) }
    }

    /// Sends a sound into the water, whose echoes tell places at once, and which every crew with a sonar around hears.
    pub(crate) fn ping(&mut self, id: UnitId) -> Result<(), Refusal> {
        let now = self.time();
        let i = self.units.binary_search_by_key(&id, |u| u.id).map_err(|_| Refusal::Unknown)?;
        let component = self.can_ping(&self.units[i])?;
        let Some(side) = self.units[i].side else { return Err(Refusal::Unknown) };
        let kind = self.units[i].kind.clone();
        let Component::Sonar(sonar) = &kind.equipment[component].spec else { unreachable!("only sonars ping") };
        let range = *sonar.ping.unwrap();
        self.units[i].senses.pinged = Some(now);

        let from = self.units[i].ear(component, sonar, &self.terrain);
        // The logic of a torpedo gets the echoes, and nobody else.
        let runs = self.units[i].torpedo().is_some();
        let mut echoes = vec![];
        for s in self.sources(Some(side)) {
            let offset = flat(s.at - from);
            let far = offset.length();
            if far > PING_HEARD * range || !self.airwaves.is_open(&self.terrain, (id, from), (s.id, s.at), now) {
                continue;
            }
            let share = passage(&self.terrain, self.layer, from, s.at);
            let target = self.get(s.id).expect("the source exists");
            let bottomed = target.dive().is_some_and(|(d, _)| d.bottomed);
            let area = target.kind.hull.shadow(target.attitude.inverse() * (s.at - from).normalize_or(DVec3::X)) * if bottomed { BOTTOMED } else { 1.0 };
            let finds = far < echo_reach(range, area) * share && self.units[i].hears_toward(sonar, offset);
            if finds && runs && lures(sonar, s.class) {
                echoes.push(Echo { unit: s.id, class: s.class, at: s.at, velocity: target.velocity, strength: (echo_reach(range, area) * share / far.max(1.0)).powi(4) });
            } else if finds && !runs && sonar.seeks(s.class) {
                let error = *sonar.error * ECHO[1];
                let kind = Kind::Echo { distance: far * (1.0 + ECHO[0] * self.random.normal()), depth: -s.at.y };
                let toward = DVec2::from_angle(offset.to_angle() + error * self.random.normal());
                self.take_in(i, side, Catch { unit: s.id, class: s.class, from, toward, error, strength: 1.0, kind }, now);
            }
            // Through the layer a ping is heard at about half the distance.
            let heard = PING_HEARD * range * share.sqrt();
            let k = self.units.binary_search_by_key(&s.id, |u| u.id).expect("the source exists");
            let listener = &self.units[k];
            // The sonar of a torpedo has no crew behind it.
            let ear = listener.sonars().find(|(c, sonar)| listener.torpedo().is_none() && listener.listens(*c) && listener.hears_toward(sonar, -offset));
            if let (Some((_, own)), Some(other)) = (ear.filter(|_| far < heard), s.side) {
                let loud = (heard / far.max(1.0)).powi(2);
                let error = sound::error(*own.error, loud);
                let (toward, place, class) = (DVec2::from_angle((-offset).to_angle() + error * self.random.normal()), s.at, self.units[i].class());
                let before = self.units[k].senses.sounds.iter().find(|s| s.unit == id).and_then(|s| s.pinged);
                let contact = self.take_in(k, other, Catch { unit: id, class, from: place, toward, error, strength: loud, kind: Kind::Ping }, now);
                if before.is_none_or(|t| now - t > QUIET) {
                    self.events.push(Event::PingHeard { unit: s.id, contact });
                }
                self.plot(k, now);
            }
        }
        if runs {
            self.follow_echo(i, sonar, echoes, now);
        } else {
            self.plot(i, now);
        }
        Ok(())
    }
}
