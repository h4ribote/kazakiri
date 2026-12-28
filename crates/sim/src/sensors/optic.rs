//! Optics: what looks large or warm enough to be recognized, as far as land, things of the map and plants leave it open.

use super::radar::{Echo, Eye, cross_section};
use super::{Airwaves, Antenna, Body, SPEED_ERROR, Scene, above_horizon, over_land, within};
use crate::logic::{Signal, Source};
use crate::picture::Measurement;
use crate::random::Random;
use crate::statics::{Met, Statics};
use crate::unit::{Unit, UnitId};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::component::{Optic, OpticRole, Sense};
use kazakiri_data::unit::{Class, Motion};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::ThingId;

/// Width in metres that a target shows an optic at the distance named by its range.
const RECOGNIZED: f64 = 3.0;
/// Errors of an optic: of the direction in radians, and of the distance in metres, which a laser measures.
const SIGHT_ERROR: f64 = 0.0003;
const LASER_ERROR: f64 = 5.0;
/// Heat of an aircraft with an idle engine and with full reheat, relative to that with full power without reheat.
const IDLE_HEAT: f64 = 0.3;
const REHEAT_HEAT: f64 = 4.0;
/// Share of the height of a target at which it is seen over a crest that hides its middle.
const CREST: f64 = 0.9;
/// Movement after which a line of sight to a target is checked again: a share of the distance, the least one in metres, and the most for targets far below a crest.
const SIGHT_SHIFT: [f64; 3] = [0.005, 1.0, 40.0];

/// Line of sight of an optic to a target.
pub(super) struct View {
    eye: DVec3,
    target: DVec3,
    /// Share of the target that land, things of the map and plants leave open.
    share: f64,
    /// Thing that hides a part of it, and the number of losses at the last look at whether it still stands.
    behind: Option<ThingId>,
    losses: usize,
    /// Movement of both ends after which it is checked again.
    holds: f64,
    pub used: f64,
}

impl Airwaves {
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

/// Warmth of a unit as a multiple of its `heat`. Aircraft follow their engine, missiles are warm while a stage burns, and clouds for some time after their release.
pub(super) fn warmth(unit: &Unit, now: f64) -> f64 {
    let input = |name: &str| unit.input(name).unwrap_or(0.0);
    match &unit.kind.def.motion {
        Motion::Aircraft(_) => IDLE_HEAT + (1.0 - IDLE_HEAT) * input("power") + (REHEAT_HEAT - 1.0) * input("reheat"),
        Motion::Missile(_) => input("power"),
        Motion::Cloud(cloud) => (now - unit.born < *cloud.burns) as u8 as f64,
        Motion::Helicopter(_) | Motion::Ship(_) | Motion::Vehicle(_) | Motion::Torpedo(_) | Motion::Buoy(_) | Motion::Fixed(_) => 1.0,
    }
}

/// What an optic takes a target for, or `None` for one that it does not mind. A decoy that burns looks like a target to a seeker that senses heat.
fn apparent(spec: &Optic, class: Class) -> Option<Class> {
    match class {
        Class::Decoy if spec.role == OpticRole::Seeker && spec.senses == Sense::Heat => Some(spec.detects.first().copied().unwrap_or(Class::Aircraft)),
        Class::Decoy if spec.detects.is_empty() => None,
        class => Some(class).filter(|c| c.sought(&spec.detects)),
    }
}

impl Scene<'_> {
    /// Everything that an optic sees now, up to the distance at which haze hides it.
    fn watch(&self, optic: &Antenna<Optic>, visibility: f64, air: &mut Airwaves, terrain: &Terrain, statics: &Statics, now: f64) -> Vec<Echo> {
        let me = &self.bodies[optic.body];
        let spec = optic.spec;
        let mut found = vec![];
        for blip in self.sought(me.side, |class| apparent(spec, class).is_some()) {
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
            // Both the visible size and the heat fade with the square of the distance.
            let (whole, needed) = match spec.senses {
                Sense::Shape => (target.hull.shadow(target.into * direction), (RECOGNIZED * distance / *spec.range).powi(2)),
                Sense::Heat => (cross_section(&target.heat, target.forward, direction), (distance / *spec.range).powi(2)),
            };
            if whole < needed || !above_horizon(optic.place, target.top.max(target.position)) {
                continue;
            }
            let pull = whole * air.shown(terrain, statics, optic, me.id, target, now);
            if pull >= needed {
                let hostile = self.hostile(me.side, target.side);
                let class = apparent(spec, target.class).unwrap_or(target.class);
                found.push(Echo { body, class, hostile, wanted: hostile || me.prey == Some(target.id), strength: pull / needed, pull, direction, distance });
            }
        }
        found
    }

    /// Place and speed of a target as an optic measures them.
    fn sight(&self, Echo { body, direction, distance, .. }: &Echo, random: &mut Random, now: f64) -> Measurement {
        let target = &self.bodies[*body];
        let (right, up) = direction.any_orthonormal_pair();
        let across = SIGHT_ERROR * distance;
        let position = target.position + (right * random.normal() + up * random.normal()) * across + *direction * LASER_ERROR * random.normal();
        let receding = target.velocity.dot(*direction) + SPEED_ERROR * random.normal();
        Measurement { time: now, position, sight: *direction, receding, error: across.hypot(LASER_ERROR) }
    }
}

impl World {
    pub(super) fn watch(&mut self, scene: &Scene, optic: &Antenna<Optic>, now: f64) {
        let me = &scene.bodies[optic.body];
        let i = self.units.binary_search_by_key(&me.id, |u| u.id).unwrap();
        let period = *optic.spec.period;
        if me.side.is_none() || !self.begins(i, optic.component, period, true, now) {
            return;
        }
        let mut echoes = scene.watch(optic, self.visibility, &mut self.airwaves, &self.terrain, &self.statics, now);
        if optic.spec.role == OpticRole::Seeker {
            echoes.sort_by(|a, b| b.pull.total_cmp(&a.pull));
            let sharp = optic.spec.senses == Sense::Shape;
            let eye = Eye { place: optic.place, beam: *optic.spec.beam, period, aimed: true, sharp };
            let unit = &mut self.units[i];
            // Without another place in its logic it begins with the target of the launch.
            let cue = match unit.cue(optic.component) {
                Signal::Empty => unit.sense(Source::Launch, now, &self.terrain),
                cue => cue,
            };
            unit.senses.watches[optic.component].follow(scene, &eye, &echoes, |_| true, cue, &mut self.random, now);
            return;
        }
        let found = echoes.iter().map(|e| e.sighting(scene, scene.sight(e, &mut self.random, now))).collect();
        self.report(me, i, optic.component, found, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burning_decoys_look_like_targets_only_to_seekers_of_heat() {
        let optic = |entries: &str| toml::from_str::<Optic>(&format!("range = '1km'\n{entries}")).unwrap();
        let taken_for = |entries: &str| apparent(&optic(entries), Class::Decoy);
        assert_eq!(taken_for("role = 'seeker'\nsenses = 'heat'\ndetects = ['aircraft']"), Some(Class::Aircraft));
        assert_eq!(taken_for("role = 'seeker'\ndetects = ['vehicle']"), None);
        assert_eq!(taken_for("senses = 'heat'\ndetects = ['missile']"), None);
        assert_eq!((taken_for(""), taken_for("detects = ['decoy']")), (None, Some(Class::Decoy)));
    }
}
