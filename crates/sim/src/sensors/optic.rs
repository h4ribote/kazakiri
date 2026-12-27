//! Optics: what looks large enough to be recognized, as far as land, things of the map and plants leave it open.

use super::{Airwaves, Antenna, Body, SPEED_ERROR, Scene, Sighting, above_horizon, over_land, within};
use crate::picture::Measurement;
use crate::random::Random;
use crate::statics::{Met, Statics};
use crate::unit::UnitId;
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::Class;
use kazakiri_data::unit::component::Optic;
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::ThingId;

/// Width in metres that a target shows an optic at the distance named by its range.
const RECOGNIZED: f64 = 3.0;
/// Errors of an optic: of the direction in radians, and of the distance in metres, which a laser measures.
const SIGHT_ERROR: f64 = 0.0003;
const LASER_ERROR: f64 = 5.0;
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

impl Scene<'_> {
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
            let target = &self.bodies[blip.body];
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
            found.push(Sighting { unit: target.id, moves: target.moves(), under: target.under, traced: false, hostile: self.hostile(me.side, target.side), class: target.class, measurement });
        }
        found
    }
}

impl World {
    pub(super) fn watch(&mut self, scene: &Scene, optic: &Antenna<Optic>, now: f64) {
        let me = &scene.bodies[optic.body];
        let i = self.units.binary_search_by_key(&me.id, |u| u.id).unwrap();
        let period = *optic.spec.period;
        if me.side.is_some() && self.begins(i, optic.component, period, true, now) {
            let found = scene.watch(optic, self.visibility, &mut self.airwaves, &self.terrain, &self.statics, &mut self.random, now);
            self.report(me, i, optic.component, found, now);
        }
    }
}
