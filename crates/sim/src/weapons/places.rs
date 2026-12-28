//! Fire at places on the ground: those that contacts leave behind, and those that an order to bombard names.

use super::barrels::Served;
use crate::gunnery::Mark;
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::World;
use glam::DVec3;
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::FireControl;
use std::f64::consts::TAU;

/// Distance from a place within which automatic fire spares the own side.
const SPARED: f64 = 200.0;
/// Share of the radius of a zone within which an order to bombard chooses places.
const INNER: f64 = 2.0 / 3.0;

impl World {
    /// Keeps the last place of a contact that a human has chosen after it has faded, for weapons that release at places. It is dropped if the end of the unit there is known.
    pub(super) fn keep_place(&mut self, id: UnitId) {
        let unit = self.get(id).unwrap();
        if !unit.manned || !unit.kind.equipment.iter().any(|e| matches!(&e.spec, Component::Launcher(l) if l.releases_at_places())) {
            return;
        }
        let aimed = unit.target.and_then(|t| self.expected(unit, t)).map(|e| (e.unit, e.at));
        let faded = unit.target.is_some() && aimed.is_none();
        let last = unit.aimed.filter(|(behind, _)| faded && !unit.senses.lost.contains(behind));
        let spot = last.map(|(_, at)| DVec3::new(at.x, self.terrain.surface(at.x, at.z), at.z));
        let unit = self.get_mut(id).unwrap();
        if faded && unit.aimed.is_some() {
            (unit.target, unit.spot) = (None, spot);
        }
        unit.aimed = aimed;
    }

    /// Whether another unit of the side is so near to a place that automatic fire spares it.
    pub(super) fn spares(&self, unit: &Unit, place: DVec3) -> bool {
        let stays = |o: &Unit| !matches!(o.motion, MotionState::Missile(_) | MotionState::Torpedo(_) | MotionState::Buoy | MotionState::Cloud);
        self.units.iter().any(|o| o.id != unit.id && o.side == unit.side && o.side.is_some() && o.alive() && stays(o) && o.position.distance(place) < SPARED)
    }

    /// Fires the weapons of a fire control that release at places and have nothing else to do at the zone of an order. Every shot goes to another place there.
    pub(super) fn bombard(&mut self, id: UnitId, control: &FireControl, served: &mut Vec<Served>) {
        let unit = self.get(id).unwrap();
        let Some(name) = unit.orders.given.bombard.as_ref().filter(|_| !unit.manned) else { return };
        let Some((middle, radius)) = self.progress.mission.zones.get(name).map(|z| (z.at.xz(), INNER * *z.radius)) else { return };
        let kind = unit.kind.clone();
        for i in control.weapons.iter().filter_map(|w| kind.component(w)) {
            let Component::Launcher(launcher) = &kind.equipment[i].spec else { continue };
            let cannon = self.shell(&kind.equipment[i].spec).is_some();
            let unit = self.get(id).unwrap();
            let busy = served.iter().any(|s| s.component == i) || !(cannon || unit.engagements.is_empty());
            if busy || !launcher.releases_at_places() || !unit.equipment[i].active() || unit.equipment[i].count == 0 {
                continue;
            }
            let reachable = |world: &World, at: DVec3| {
                let unit = world.get(id).unwrap();
                (*launcher.range[0]..=*launcher.range[1]).contains(&unit.position.distance(at)) && !world.spares(unit, at)
            };
            let spot = unit.spot.filter(|at| reachable(self, *at)).unwrap_or_else(|| {
                let (way, turn) = (radius * self.random.roll().sqrt(), TAU * self.random.roll());
                let (x, z) = (middle.0 + way * turn.cos(), middle.1 + way * turn.sin());
                DVec3::new(x, self.terrain.surface(x, z), z)
            });
            self.get_mut(id).unwrap().spot = Some(spot);
            if !reachable(self, spot) {
                continue;
            }
            self.get_mut(id).unwrap().equipment[i].aim = None;
            if let Some(bearing) = self.bearing(self.get(id).unwrap(), i, &Mark::place(spot)) {
                served.push(Served { component: i, contact: None, bearing, fires: false });
            }
            // The way of a shell is only calculated for a shot that could leave now. A place that it does not reach gives way to another one.
            let unit = self.get(id).unwrap();
            if (launcher.lob.is_none() || unit.is_steady()) && self.can_release(unit, i, None).is_ok() {
                if !cannon || self.clears(unit, i, spot) {
                    _ = self.release_from(id, i, None);
                }
                self.get_mut(id).unwrap().spot = None;
            }
        }
    }
}
