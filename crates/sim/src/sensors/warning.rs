//! Warning receivers: the hostile radars that shine on a unit.

use super::radar::covers;
use super::{Scene, above_horizon};
use crate::picture::Threat;
use crate::unit::UnitId;
use crate::world::{STEPS_PER_TICK, World};
use glam::DVec3;
use kazakiri_data::unit::component::Component;

/// Ticks between two runs of a warning receiver.
const LISTENING: u64 = 5;

impl World {
    /// Finds the hostile radars that every warning receiver hears.
    pub(super) fn listen(&mut self, scene: &Scene, now: f64) {
        let tick = self.steps / STEPS_PER_TICK;
        for unit in &mut self.units {
            if !(tick + unit.id.0 as u64).is_multiple_of(LISTENING) {
                continue;
            }
            unit.senses.threats.clear();
            if !unit.alive() {
                continue;
            }
            for (i, (e, state)) in unit.kind.equipment.iter().zip(&unit.equipment).enumerate() {
                let Component::Warning(spec) = &e.spec else { continue };
                if !state.works() {
                    continue;
                }
                let place = unit.place(unit.mount(i, 0).at);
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
}
