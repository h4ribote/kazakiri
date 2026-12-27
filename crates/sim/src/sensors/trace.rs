//! Radars that follow shells and missiles back to where they were fired.

use super::{Antenna, Body, Scene, Sighting};
use crate::picture::Measurement;
use crate::random::Random;
use crate::unit::{Unit, UnitId};
use glam::DVec3;
use kazakiri_data::unit::Class;
use kazakiri_data::unit::component::Radar;
use kazakiri_terrain::Terrain;
use std::collections::{BTreeMap, BTreeSet};

/// Looks at a shell after which its path is known.
const LOOKS: u32 = 2;
/// Error of the place of a shooter as a share of its distance from the radar, and the smallest one in metres.
const ERROR: [f64; 2] = [0.01, 30.0];

/// Where a shell or missile comes from.
#[derive(Clone, Copy)]
pub(super) struct Origin {
    by: UnitId,
    class: Class,
    at: DVec3,
}

impl Origin {
    /// Origin of a unit that a vehicle or a building has fired.
    pub fn of(unit: &Unit) -> Option<Origin> {
        let launch = unit.launch.filter(|_| matches!(unit.class(), Class::Shell | Class::Missile))?;
        matches!(launch.carrier, Class::Vehicle | Class::Structure).then_some(Origin { by: launch.by, class: launch.carrier, at: launch.from })
    }
}

/// Looks that a radar has had at the shells and missiles in the air.
#[derive(Clone, Debug, Default)]
pub(super) struct Traces(BTreeMap<UnitId, u32>);

impl Traces {
    /// Sightings of the shooters of what a radar sees now, given as indices of bodies, as far as it has seen each often enough for the first time. Those whose end the unit knows are left out.
    pub fn follow(&mut self, scene: &Scene, radar: &Antenna<Radar>, seen: impl Iterator<Item = usize>, lost: &BTreeSet<UnitId>, terrain: &Terrain, random: &mut Random, now: f64) -> Vec<Sighting> {
        let Traces(looks) = self;
        looks.retain(|id, _| scene.bodies.binary_search_by_key(id, |b| b.id).is_ok());
        let mut known = |body: &Body| {
            let count = looks.entry(body.id).or_insert(0);
            *count += 1;
            *count == LOOKS
        };
        let me = &scene.bodies[radar.body];
        let bodies = seen.map(|i| &scene.bodies[i]).filter_map(|b| Some((b, b.origin?)));
        let sighting = |(body, origin): (&Body, Origin)| {
            let offset = (origin.at - radar.place).with_y(0.0);
            let error = (ERROR[0] * offset.length()).max(ERROR[1]);
            let (x, z) = (origin.at.x + error * random.normal(), origin.at.z + error * random.normal());
            // The shooter stands on the ground wherever the radar takes it to be.
            let height = origin.at.y - terrain.surface(origin.at.x, origin.at.z);
            let measurement = Measurement { time: now, position: DVec3::new(x, terrain.surface(x, z) + height, z), sight: offset.normalize_or(DVec3::NEG_Z), receding: 0.0, error };
            Sighting { unit: origin.by, moves: false, under: false, traced: true, hostile: scene.hostile(me.side, body.side), class: origin.class, measurement }
        };
        bodies.filter(|(body, origin)| known(body) && !lost.contains(&origin.by)).map(sighting).collect()
    }
}
