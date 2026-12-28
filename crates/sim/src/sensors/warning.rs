//! Warning receivers: the hostile radars that shine on a unit, and the places of those that some receivers find.

use super::radar::covers;
use super::{Scene, Sighting, above_horizon};
use crate::picture::{Contact, Measurement, Threat, flies};
use crate::unit::{Unit, UnitId};
use crate::world::{STEPS_PER_TICK, TICK, World};
use glam::DVec3;
use kazakiri_data::unit::component::{Component, RadarRole};

/// Ticks between two runs of a warning receiver, and between two times at which it finds the places of radars. The latter is a multiple of the former.
const LISTENING: u64 = 5;
const LOCATING: u64 = 20;
/// Time in seconds between the latter.
pub(super) const LOCATED: f64 = LOCATING as f64 * TICK;
/// Error of the distance as a multiple of that of the direction, and the error of a place that counts for both.
const DISTANT: f64 = 3.0;
const BOTH: f64 = 2.0;

impl World {
    /// Finds the hostile radars that every warning receiver hears.
    pub(super) fn listen(&mut self, scene: &Scene, now: f64) {
        let tick = self.steps / STEPS_PER_TICK;
        // Places of radars by the index of the unit and its receiver.
        let mut located: Vec<(usize, usize, Vec<Sighting>)> = vec![];
        for (index, unit) in self.units.iter_mut().enumerate() {
            if !(tick + unit.id.0 as u64).is_multiple_of(LISTENING) {
                continue;
            }
            unit.senses.threats.clear();
            if !unit.alive() {
                continue;
            }
            for (i, e) in unit.kind.equipment.iter().enumerate() {
                let Component::Warning(spec) = &e.spec else { continue };
                if !unit.works(i) {
                    continue;
                }
                let place = unit.place(unit.mount(i, 0).at);
                let precision = spec.locates.map(|a| *a).filter(|_| (tick + unit.id.0 as u64).is_multiple_of(LOCATING));
                let mut found: Vec<Sighting> = vec![];
                for radar in &scene.radars {
                    let from = &scene.bodies[radar.body];
                    let offset = radar.place - place;
                    let strength = (spec.reach * *radar.spec.range).powi(2) / offset.length_squared().max(1.0);
                    if strength < 1.0 || !scene.hostile(unit.side, from.side) || !spec.bands.contains(&radar.spec.band) || !above_horizon(radar.place, place) {
                        continue;
                    }
                    let direction = offset.normalize_or(DVec3::Y);
                    if covers(radar.spec, radar.into * -direction) && self.airwaves.line(&self.terrain, &self.statics, (unit.id, place), (from.id, radar.place), now).0 {
                        unit.senses.threats.push(Threat { direction, role: radar.spec.role, band: radar.spec.band.clone(), strength, from: from.id });
                        // A unit with several radars has one place.
                        if let Some(precision) = precision.filter(|_| radar.spec.role != RadarRole::Seeker && !found.iter().any(|s| s.unit == from.id)) {
                            let (across, up) = direction.any_orthonormal_pair();
                            let error = precision * offset.length();
                            let mut noise = || self.random.normal() * error;
                            let mut position = from.position + direction * (DISTANT * noise()) + across * noise() + up * noise();
                            // What does not fly stands on the ground that the crew has on its map.
                            if !flies(from.class) {
                                position.y = self.terrain.surface(position.x, position.z);
                            }
                            let receding = if flies(from.class) { from.velocity.dot(direction) } else { 0.0 };
                            let measurement = Measurement { time: now, position, sight: direction, receding, error: BOTH * error };
                            found.push(Sighting { unit: from.id, moves: from.moves(), under: from.under, traced: false, hostile: true, class: from.class, measurement });
                        }
                    }
                }
                if !found.is_empty() {
                    located.push((index, i, found));
                }
            }
            // A missile stays with the radar that it was launched at as long as it hears that.
            let prey = unit.prey();
            unit.senses.threats.sort_by(|a, b| (Some(b.from) == prey).cmp(&(Some(a.from) == prey)).then(b.role.cmp(&a.role)).then(b.strength.total_cmp(&a.strength)));
        }
        for (index, component, found) in located {
            let me = self.units[index].id;
            if let Some(body) = scene.bodies.iter().find(|b| b.id == me) {
                self.report(body, index, component, found, now);
            }
        }
    }

    /// Whether a unit hears a radar of a contact, apart from seekers.
    pub fn transmits(&self, unit: &Unit, contact: &Contact) -> bool {
        unit.senses.threats.iter().any(|t| t.from == contact.unit && t.role != RadarRole::Seeker)
    }

    /// Radars that the warning receivers of a unit hear now, the most dangerous one first.
    pub fn threats(&self, unit: UnitId) -> Vec<Threat> {
        self.get(unit).map_or(vec![], |u| u.senses.threats.clone())
    }
}
