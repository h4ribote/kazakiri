//! Radars: what stands out of the noise, the target that each of them follows, and where their antennas point.

use super::trace::Traces;
use super::{Airwaves, Antenna, Body, SPEED_ERROR, Scene, Sighting, above_horizon, angles, within};
use crate::flight::facing;
use crate::kind::Kind;
use crate::logic::Signal;
use crate::picture::{Contact, ContactId, Estimate, Measurement, find, flies};
use crate::random::Random;
use crate::statics::Statics;
use crate::unit::{Unit, UnitId};
use crate::world::{TICK, World};
use glam::DVec3;
use kazakiri_data::unit::Class;
use kazakiri_data::unit::component::{Component, Radar, RadarRole};
use kazakiri_terrain::Terrain;
use std::f64::consts::PI;

/// Share of the noise of a jammer that enters from outside the beam.
const SIDE_LOBE: f64 = 0.001;
/// Noise relative to that of the receiver at which the direction of a jammer is known.
const JAM_HEARD: f64 = 3.0;
/// Smallest share of a slow echo that passes the clutter filter.
const CLUTTER_REST: f64 = 1e-6;
/// Error of a direction at the detection threshold as a share of the beam width, and the smallest error of strong echoes.
const DIRECTION_ERROR: [f64; 2] = [0.1, 0.005];
/// Angle in radians within which two radars of a unit hear the same jammer.
const SAME_JAMMER: f64 = 0.1;
/// Error of the direction of a jammer as a share of the beam width.
const JAM_ERROR: f64 = 0.05;
/// Error of a distance in metres at the detection threshold.
const DISTANCE_ERROR: f64 = 10.0;
/// Difference in distance below which a sensor does not separate echoes.
const RANGE_GATE: f64 = 150.0;
/// Distance around an assigned target within which a radar looks for its first echo.
const CUE_GATE: f64 = 3000.0;
/// How many times stronger another echo must be to draw a radar away from the followed target.
const DISTRACTION: f64 = 4.0;
/// Shortest time for which a followed target is expected to reappear.
const COAST: f64 = 1.0;
/// Time in seconds for which the dish of a fire radar points at a contact that it does not find.
const PATIENCE: f64 = 15.0;
/// Radars that may all look in the same ticks. The looks of more than these are spread over their periods.
const CROWD: usize = 64;

/// Properties of a sensor that decide how it follows a target.
pub(super) struct Eye {
    pub place: DVec3,
    /// Width of the view around the target.
    pub beam: f64,
    pub period: f64,
    /// It begins with the target nearest to the expected place instead of the strongest one near it.
    pub aimed: bool,
    /// It tells targets apart by their shape: they never merge, and no other one draws it away.
    pub sharp: bool,
}

impl Eye {
    fn new(radar: &Antenna<Radar>) -> Eye {
        Eye { place: radar.place, beam: *radar.spec.beam, period: *radar.spec.period, aimed: false, sharp: false }
    }
}

/// What a radar or an optic follows.
#[derive(Clone, Debug, Default)]
pub(super) struct Watch {
    pub track: Option<Estimate>,
    /// The last look found the followed target.
    pub found: bool,
    pub jam: Option<DVec3>,
    /// Contact to which the antenna turns without an assignment, and the time since when.
    guarded: Option<(ContactId, f64)>,
    /// Shells that lead to those who have fired them.
    traces: Traces,
}

/// Target that stands out during a look of a radar or an optic.
pub(super) struct Echo {
    pub body: usize,
    /// What the sensor takes it for.
    pub class: Class,
    pub hostile: bool,
    /// The sensor may follow the target, because it is hostile or the one that the unit was launched at.
    pub wanted: bool,
    /// Strength relative to the detection threshold.
    pub strength: f64,
    /// What counts in a comparison with other targets: the strength for radars, and the visible size or heat for optics, however near the target is.
    pub pull: f64,
    pub direction: DVec3,
    pub distance: f64,
}

impl Echo {
    /// What the sensor reports about the target.
    pub fn sighting(&self, scene: &Scene, measurement: Measurement) -> Sighting {
        let target = &scene.bodies[self.body];
        Sighting { unit: target.id, moves: target.moves(), under: target.under, traced: false, hostile: self.hostile, class: self.class, measurement }
    }
}

pub(super) fn covers(radar: &Radar, local: DVec3) -> bool {
    within(radar.azimuth, radar.elevation, local)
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

impl Scene<'_> {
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
    fn look(&self, radar: &Antenna<Radar>, noise: &[(DVec3, f64)], terrain: &Terrain) -> Vec<Echo> {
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
            if spec.over_land < 1.0 && strength >= 1.0 {
                // The beam that holds a low target also shines on the land below it.
                let ground = terrain.ground(blip.position.x, blip.position.z);
                if ground > 0.0 && blip.position.y - ground < distance * *spec.beam {
                    strength *= spec.over_land.powi(4);
                }
            }
            if strength < 1.0 {
                continue;
            }
            strength /= 1.0 + noise.iter().map(|(from, level)| level * reception(from.dot(direction), *spec.beam)).sum::<f64>();
            if strength >= 1.0 {
                let hostile = self.hostile(me.side, target.side);
                echoes.push(Echo { body, class, hostile, wanted: hostile || me.prey == Some(target.id), strength, pull: strength, direction, distance });
            }
        }
        echoes.sort_by(|a, b| b.strength.total_cmp(&a.strength));
        echoes
    }

    /// Echoes from the same place appear as one between them, weighted by their pull.
    fn measure(&self, eye: &Eye, echoes: &[&Echo], random: &mut Random, now: f64) -> Measurement {
        let total: f64 = echoes.iter().map(|e| e.strength).sum();
        let pull: f64 = echoes.iter().map(|e| e.pull).sum();
        let mean = |value: &dyn Fn(&Body) -> DVec3| echoes.iter().map(|e| value(&self.bodies[e.body]) * e.pull).sum::<DVec3>() / pull;
        let (position, velocity) = (mean(&|b| b.position), mean(&|b| b.velocity));
        let offset = position - eye.place;
        let distance = offset.length().max(1.0);
        let sight = offset / distance;
        let clarity = total.max(1.0).sqrt();
        let error = distance * eye.beam * (DIRECTION_ERROR[0] / clarity).max(DIRECTION_ERROR[1]);
        let (right, up) = sight.any_orthonormal_pair();
        let mut noisy = position + (right * random.normal() + up * random.normal()) * error + sight * (DISTANCE_ERROR / clarity * random.normal());
        noisy.y = noisy.y.max(0.0);
        Measurement { time: now, position: noisy, sight, receding: velocity.dot(sight) + SPEED_ERROR * random.normal(), error: error.max(1.0) }
    }
}

/// The echo with the smallest distance.
fn nearest<'a>(echoes: impl Iterator<Item = &'a Echo>, distance: impl Fn(&Echo) -> f64) -> Option<&'a Echo> {
    echoes.min_by(|a, b| distance(a).total_cmp(&distance(b)))
}

impl Watch {
    /// Follows one target through the echoes of a look, given from the strongest to the weakest: the one near the expected place, or else a new one. Only echoes count that nothing hides.
    pub fn follow(&mut self, scene: &Scene, eye: &Eye, echoes: &[Echo], mut open: impl FnMut(&Echo) -> bool, cue: Signal, random: &mut Random, now: f64) {
        let patience = COAST.max(2.5 * eye.period);
        self.track.take_if(|t| now - t.time > patience);
        self.found = false;
        let mut strongest = |near: &dyn Fn(&Echo) -> bool| echoes.iter().find(|e| e.wanted && near(e) && open(e));
        let gate = |at: DVec3, slack: f64| {
            let offset = at - eye.place;
            let distance = offset.length().max(1.0);
            let direction = offset / distance;
            let width = eye.beam / 2.0 + 3.0 * slack / distance;
            move |e: &Echo| (e.distance - distance).abs() < RANGE_GATE + 3.0 * slack && e.direction.angle_between(direction) < width
        };
        let followed = self.track.as_ref().filter(|_| !eye.sharp).and_then(|t| strongest(&gate(t.at(now), t.error(now))));
        let drawn = followed.is_some_and(|f| strongest(&|e| e.pull > DISTRACTION * f.pull).is_some());
        if drawn {
            self.track = None;
        }
        let center = match &self.track {
            Some(t) => Some((t.at(now), t.error(now))),
            None => {
                let place = |e: &Echo| scene.bodies[e.body].position;
                let expected = if let Signal::Track { position, .. } = cue { Some(position) } else { None };
                let near = |e: &Echo| expected.is_some_and(|at| place(e).distance(at) < CUE_GATE);
                let first = match expected.filter(|_| eye.aimed && !drawn) {
                    Some(at) => nearest(echoes.iter().filter(|e| e.wanted && near(e) && open(e)), |e| place(e).distance(at)),
                    None => strongest(&near),
                };
                first.or_else(|| echoes.iter().find(|e| e.wanted && open(e))).map(|e| (place(e), 0.0))
            }
        };
        let Some((at, slack)) = center else { return };
        let inside = gate(at, slack);
        let mut merged: Vec<&Echo> = echoes.iter().filter(|e| e.wanted && inside(e) && open(e)).collect();
        if eye.sharp {
            merged = nearest(merged.into_iter(), |e| scene.bodies[e.body].position.distance(at)).into_iter().collect();
        }
        let Some(first) = merged.first() else { return };
        let m = scene.measure(eye, &merged, random, now);
        self.found = true;
        match &mut self.track {
            Some(t) => t.measure(&m),
            None => self.track = Some(Estimate::new(&m, first.class)),
        }
    }
}

impl World {
    /// Directions from which jammers disturb the radars of a unit, each one once.
    pub fn jammed(&self, unit: UnitId) -> Vec<DVec3> {
        let Some(unit) = self.get(unit) else { return vec![] };
        let mut all: Vec<DVec3> = vec![];
        for (i, jam) in unit.senses.watches.iter().enumerate().filter_map(|(i, w)| Some((i, w.jam?))) {
            let Component::Radar(spec) = &unit.kind.equipment[i].spec else { continue };
            if unit.works(i) && spec.role != RadarRole::Seeker && all.iter().all(|d| d.angle_between(jam) > SAME_JAMMER) {
                all.push(jam);
            }
        }
        all
    }

    pub(super) fn look(&mut self, scene: &Scene, radar: &Antenna<Radar>, now: f64) {
        let me = &scene.bodies[radar.body];
        let i = self.units.binary_search_by_key(&me.id, |u| u.id).unwrap();
        if !self.begins(i, radar.component, *radar.spec.period, scene.radars.len() > CROWD, now) {
            return;
        }
        let noise = scene.noise(radar, &mut self.airwaves, &self.terrain, &self.statics, now);
        let mut echoes = scene.look(radar, &noise, &self.terrain);
        let reports = radar.spec.role != RadarRole::Seeker && me.side.is_some();
        let mut open = |e: &Echo| self.airwaves.line(&self.terrain, &self.statics, (me.id, radar.place), (scene.bodies[e.body].id, scene.bodies[e.body].top), now).1;
        if reports {
            echoes.retain(&mut open);
        }

        let unit = &mut self.units[i];
        let cue = unit.cue(radar.component);
        let watch = &mut unit.senses.watches[radar.component];
        let eye = Eye::new(radar);
        let loudest = noise.iter().filter(|(d, level)| *level > JAM_HEARD && covers(radar.spec, radar.into * *d)).max_by(|a, b| a.1.total_cmp(&b.1));
        watch.jam = loudest.map(|(direction, _)| {
            let (right, up) = direction.any_orthonormal_pair();
            (*direction + (right * self.random.normal() + up * self.random.normal()) * JAM_ERROR * *radar.spec.beam).normalize()
        });
        watch.follow(scene, &eye, &echoes, |e| reports || open(e), cue, &mut self.random, now);
        if reports {
            let sighting = |e: &Echo| e.sighting(scene, scene.measure(&eye, &[e], &mut self.random, now));
            let matters = |e: &&Echo| !scene.bodies[e.body].is_scenery() || e.wanted;
            let mut found: Vec<Sighting> = echoes.iter().filter(matters).map(sighting).collect();
            if radar.spec.traces {
                found.extend(watch.traces.follow(scene, radar, echoes.iter().map(|e| e.body), &unit.senses.lost, &self.terrain, &mut self.random, now));
            }
            self.report(me, i, radar.component, found, now);
        }
    }

    /// Turns every antenna toward its target, or rotates it if it covers all directions. Sensors that do not work forget what they have followed.
    pub(super) fn turn_antennas(&mut self, now: f64) {
        for unit in &mut self.units {
            unit.senses.watches.resize_with(unit.equipment.len(), Watch::default);
            let kind = unit.kind.clone();
            for (i, e) in kind.equipment.iter().enumerate() {
                if !unit.works(i) || !unit.alive() {
                    unit.senses.watches[i] = Watch::default();
                    let state = &mut unit.equipment[i];
                    // An antenna that is stowed goes back to its rest position.
                    if let Component::Radar(spec) = &e.spec
                        && state.working
                        && state.out < 1.0
                        && e.turret.is_none()
                    {
                        let most = *spec.turn_rate * TICK;
                        state.azimuth -= state.azimuth.clamp(-most, most);
                        state.elevation -= state.elevation.clamp(-most, most);
                    }
                    continue;
                }
                let Component::Radar(spec) = &e.spec else { continue };
                if rotates(spec) {
                    unit.equipment[i].scan += TICK / spec.period.max(TICK);
                    continue;
                }
                // Fire control points its directors itself.
                if !turns(&kind, spec) || crate::weapons::turret(&kind, i).is_some() {
                    continue;
                }
                let mount = *unit.mount(i, 0);
                let place = unit.place(mount.at);
                let toward = match unit.cue(i) {
                    Signal::Track { position, .. } => Some(position - place),
                    Signal::Bearing(direction) => Some(direction),
                    _ => unit.guard(i, spec, now).map(|p| p - place),
                };
                let (azimuth, elevation) = toward.map_or((0.0, 0.0), |d| angles((unit.attitude * facing(mount.direction)).inverse() * d.normalize_or(DVec3::NEG_Z)));
                let state = &mut unit.equipment[i];
                let most = *spec.turn_rate * TICK;
                let wrap = |a: f64| (a + PI).rem_euclid(2.0 * PI) - PI;
                state.azimuth = wrap(state.azimuth + wrap(azimuth - state.azimuth).clamp(-most, most));
                state.elevation += (elevation - state.elevation).clamp(-most, most);
            }
        }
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
        let current = self.senses.watches[component].guarded.and_then(|(id, since)| Some((find(known, id)?, since)));
        let taken = |c: &Contact| self.senses.watches.iter().enumerate().any(|(i, w)| i != component && w.guarded.is_some_and(|(id, _)| id == c.id));
        let distance = |c: &Contact| c.at(now).distance_squared(self.position);
        // The dish of a fire radar gives up what it does not find, because others may tell of targets that it cannot see.
        let guides = spec.role == RadarRole::Fire;
        let failed = current.filter(|(c, since)| guides && now > c.times.lit.max(*since) + PATIENCE).map(|(c, _)| c.id);
        let near = |c: &&Contact| !guides || distance(c) < spec.range.powi(2);
        let nearest = || known.iter().filter(|c| c.hostile && !taken(c) && Some(c.id) != failed).filter(suits).filter(near).min_by(|a, b| distance(a).total_cmp(&distance(b)));
        let chosen = match current.filter(|(c, _)| Some(c.id) != failed) {
            Some(same) => Some(same),
            None => nearest().map(|c| (c, now)).or(current),
        };
        let (guarded, place) = (chosen.map(|(c, since)| (c.id, since)), chosen.map(|(c, _)| c.at(now)));
        self.senses.watches[component].guarded = guarded;
        place
    }
}
