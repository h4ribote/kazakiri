//! Mines: how they fall to their depth, the fields in which they lie from the start, who knows their places, and ships that lay them or are warned of them.

use crate::flight::STEP;
use crate::kind::Kinds;
use crate::random::Random;
use crate::ship::along;
use crate::unit::{MotionState, SideId, Unit, UnitId};
use crate::world::World;
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::Mission;
use kazakiri_data::mission::{Minefield, Start};
use kazakiri_data::problem::Item;
use kazakiri_data::unit::component::Launcher;
use kazakiri_data::unit::motion::{Buoy, Ship};
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_terrain::Terrain;
use std::collections::BTreeMap;

/// Speed in metres per second at which a mine goes to its depth, and time constant with which the water takes its other speed.
const SETTLES: f64 = 2.0;
const SLOWING: f64 = 0.5;
/// Least distance in metres between two mines of a field, and water that has to remain below one.
const APART: f64 = 60.0;
const BENEATH: f64 = 2.0;
/// Places that are tried for every mine of a field.
const TRIES: u32 = 200;
/// Age in seconds of the mines of a field at the start, after which every one is armed.
const OLD: f64 = 3600.0;
/// Distance in metres from the end of a mine within which its side learns of it and strikes it off its chart.
const NOTICED: f64 = 15_000.0;
/// Way in metres between two mines that an automatic ship lays.
const SPACING: f64 = 100.0;
/// Room in metres between a hull and a known mine that the warning asks for, and time in seconds and least way over which it looks ahead.
const ROOM: f64 = 25.0;
const FORESEEN: f64 = 60.0;
const NEAREST: f64 = 400.0;
/// Water in metres between a submarine and a mine above it at which both leave each other alone.
const BELOW: f64 = 15.0;

/// Known mine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mine {
    pub at: DVec3,
    /// It belongs to the side that knows it.
    pub own: bool,
}

/// Mines whose places a side knows without having found them, by the units behind them.
pub(crate) type Chart = BTreeMap<UnitId, Mine>;

/// Moves a mine or a buoy by one step: it falls, and goes to its depth in the water or floats.
pub(crate) fn settle(unit: &mut Unit, spec: &Buoy, terrain: &Terrain) {
    let ground = terrain.ground(unit.position.x, unit.position.z);
    unit.attitude = DQuat::IDENTITY;
    if *spec.depth == 0.0 && unit.position.y <= 0.0 && ground < 0.0 {
        (unit.position.y, unit.velocity) = (0.0, DVec3::ZERO);
        return;
    }
    if unit.position.y >= 0.0 {
        unit.fall();
        return;
    }
    let left = (-*spec.depth).max(ground + BENEATH / 2.0) - unit.position.y;
    let wanted = DVec3::Y * (left / STEP).clamp(-SETTLES, SETTLES);
    unit.velocity += (wanted - unit.velocity) * (STEP / SLOWING);
    if left.abs() < 0.05 && unit.velocity.length() < 0.2 {
        unit.velocity = DVec3::ZERO;
    }
    unit.position += unit.velocity * STEP;
}

/// Distance of a point from a line with several corners, or infinity without a line.
fn beside(line: &[DVec2], p: DVec2) -> f64 {
    let single = line.first().map_or(f64::INFINITY, |a| a.distance(p));
    line.windows(2).fold(single, |least, ends| {
        let way = ends[1] - ends[0];
        let share = ((p - ends[0]).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
        least.min((ends[0] + way * share).distance(p))
    })
}

/// Points of a route on the plane of the sea.
pub fn way(mission: &Mission, route: &str) -> Vec<DVec2> {
    mission.routes.get(route).map_or(vec![], |r| r.points.iter().map(|p| DVec2::from(p.xz())).collect())
}

/// Places of the mines of a field, which follow from its name. There are fewer than wanted if they have no room.
pub(crate) fn places(terrain: &Terrain, mission: &Mission, name: &str, field: &Minefield, depth: f64) -> Vec<DVec2> {
    let seed = name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    let mut random = Random::new(seed);
    let swept: Vec<(Vec<DVec2>, f64)> = field.swept.iter().map(|(route, width)| (way(mission, route), **width / 2.0)).collect();
    let middle = DVec2::from(field.at.xz());
    let mut found: Vec<DVec2> = vec![];
    for _ in 0..field.count * TRIES {
        if found.len() == field.count as usize {
            break;
        }
        let out = *field.radius * random.roll().sqrt();
        let p = middle + DVec2::from_angle(std::f64::consts::TAU * random.roll()) * out;
        let free = found.iter().all(|f| f.distance(p) >= APART) && swept.iter().all(|(line, half)| beside(line, p) >= *half);
        if free && terrain.ground(p.x, p.y) < -(depth + BENEATH) {
            found.push(p);
        }
    }
    found
}

/// Finds fields that have no room for all of their mines, and ships that start among the mines. Fields whose place has a mistake already are passed over.
pub(crate) fn check(kinds: &Kinds, mission: &Mission, terrain: &Terrain, known: &dyn Fn(&Item) -> bool) -> Vec<(Item, String)> {
    let mut mistakes = vec![];
    for (name, field) in &mission.fields {
        let at = Item::default().key("fields").key(name);
        let Some(Motion::Buoy(spec)) = kinds.get(&field.unit).ok().map(|k| &k.def.motion).filter(|_| !known(&at.key("at"))) else { continue };
        let all = places(terrain, mission, name, field, *spec.depth);
        if all.len() < field.count as usize {
            mistakes.push((at.key("count"), format!("only {} of the {} mines have room at least {APART:.0}m apart in water deeper than {:.0}m beside the swept ways; enlarge the radius or lower the number", all.len(), field.count, *spec.depth + BENEATH)));
        }
        for (unit, placement) in &mission.units {
            let Start::At(start) = &placement.start else { continue };
            let Some(Motion::Ship(ship)) = kinds.get(&placement.unit).ok().map(|k| &k.def.motion) else { continue };
            let here = DVec2::from(start.at.xz());
            if ship.cushion.is_none() && all.iter().any(|m| m.distance(here) < *ship.length) {
                mistakes.push((Item::default().key("units").key(unit).key("start").key("at"), format!("the ship starts beside a mine of the field \"{name}\"; move it out of the field or onto a swept way")));
            }
        }
    }
    mistakes
}

/// Whether a ship sets off mines, which a hovering one does not.
pub(crate) fn is_met(unit: &Unit) -> bool {
    matches!(&unit.kind.def.motion, Motion::Ship(s) if s.cushion.is_none())
}

impl World {
    /// Puts the mines of all fields into the water, and their places onto the charts of those who know them.
    pub(crate) fn sow(&mut self) {
        let (mission, terrain) = (self.progress.mission.clone(), self.terrain.clone());
        for (name, field) in &mission.fields {
            let Some(kind) = self.kinds.get(&field.unit).ok().cloned() else { continue };
            let Motion::Buoy(spec) = &kind.def.motion else { continue };
            let side = mission.sides.get_index_of(&field.side).map(SideId);
            let mut all = vec![];
            for p in places(&terrain, &mission, name, field, *spec.depth) {
                let at = DVec3::new(p.x, -*spec.depth, p.y);
                let id = self.add(kind.clone(), "", side, at, DVec3::ZERO, DQuat::IDENTITY);
                self.get_mut(id).unwrap().born = -OLD;
                for (i, (who, _)) in mission.sides.iter().enumerate().filter(|(_, (who, _))| field.is_known_to(who)) {
                    self.charts[i].insert(id, Mine { at, own: *who == field.side });
                }
                all.push(id);
            }
            self.progress.fields.insert(name.clone(), all);
        }
    }

    /// Notes a mine that a launcher has released on the chart of its side, where it goes down.
    pub(crate) fn chart(&mut self, mine: UnitId) {
        let Some(unit) = self.get(mine) else { return };
        let (Motion::Buoy(spec), Some(side)) = (&unit.kind.def.motion, unit.side.filter(|_| unit.kind.def.is_mine())) else { return };
        let at = unit.position.with_y(-*spec.depth);
        self.charts[side.0].insert(mine, Mine { at, own: true });
    }

    /// Strikes mines that are gone off the charts of the sides that have somebody within sight or hearing of their end.
    pub(crate) fn strike_mines(&mut self, gone: &[(UnitId, DVec3)]) {
        for (side, chart) in self.charts.iter_mut().enumerate() {
            for (mine, at) in gone {
                let near = |u: &&Unit| u.alive() && u.side == Some(SideId(side)) && u.kind.def.fights() && u.position.distance(*at) < NOTICED;
                if chart.contains_key(mine) && self.units.iter().any(|u| near(&u)) {
                    chart.remove(mine);
                }
            }
        }
    }

    /// Mines on the chart of the side of a unit, sorted by the time at which they were laid.
    pub fn charted(&self, unit: UnitId) -> impl Iterator<Item = &Mine> {
        self.get(unit).and_then(|u| u.side).into_iter().flat_map(|side| self.charts[side.0].values())
    }

    /// Fields whose mines and swept ways the side of a unit knows from the start.
    pub fn known_fields(&self, unit: UnitId) -> impl Iterator<Item = &Minefield> {
        let mission = &self.progress.mission;
        let side = self.get(unit).and_then(|u| u.side).and_then(|s| mission.sides.get_index(s.0)).map(|(name, _)| name);
        side.into_iter().flat_map(|side| mission.fields.values().filter(move |f| f.is_known_to(side)))
    }

    /// Places of all mines that a unit knows of, from the chart or because they were found.
    pub(crate) fn known_mines(&self, unit: &Unit) -> Vec<DVec3> {
        let found = self.known(unit.id).iter().filter(|c| c.class == Class::Mine).map(|c| c.position);
        self.charted(unit.id).map(|m| m.at).chain(found).collect()
    }

    /// The same without those that a ship passes over at its depth or that do not notice it.
    pub(crate) fn mines_around(&self, unit: &Unit, distance: f64) -> Vec<DVec2> {
        if !is_met(unit) {
            return vec![];
        }
        let covered = unit.covered().unwrap_or(f64::NEG_INFINITY);
        let ordered = unit.dive().map_or(f64::NEG_INFINITY, |(d, spec)| d.ordered - *spec.top);
        let above = |m: &DVec3| covered.min(ordered) > BELOW - m.y;
        self.known_mines(unit).into_iter().filter(|m| (*m - unit.position).with_y(0.0).length() < distance && !above(m)).map(|m| DVec2::new(m.x, m.z)).collect()
    }

    /// Whether a ship knows of a mine within a distance that it could set off at its depth.
    pub fn is_near_mines(&self, unit: UnitId, distance: f64) -> bool {
        self.get(unit).is_some_and(|u| u.alive() && !self.mines_around(u, distance).is_empty())
    }

    /// Way in metres that a ship can still go along its present course until it meets a known mine, or `None` if there is none near its way.
    pub fn mine_ahead(&self, unit: UnitId) -> Option<f64> {
        let unit = self.get(unit).filter(|u| u.alive())?;
        let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { return None };
        let far = (state.speed.abs() * FORESEEN).max(NEAREST) + *spec.length;
        let ahead = along(state.heading) * if state.speed < 0.0 { -1.0 } else { 1.0 };
        let (ahead, own) = (DVec2::new(ahead.x, ahead.z), DVec2::new(unit.position.x, unit.position.z));
        let ways = self.mines_around(unit, far).into_iter().filter_map(|m| {
            let (way, aside) = ((m - own).dot(ahead), (m - own).perp_dot(ahead).abs());
            (way > -*spec.length / 2.0 && aside < *spec.beam / 2.0 + ROOM).then_some((way - *spec.length / 2.0).max(0.0))
        });
        ways.min_by(f64::total_cmp)
    }

    /// Launcher from which an automatic ship lays the next mine now, because it is in the zone of its order and far enough from the last one.
    pub(crate) fn lays(&self, unit: &Unit, last: Option<DVec3>) -> Option<usize> {
        let zone = self.progress.mission.zones.get(unit.orders.given.lay.as_ref()?)?;
        let (x, z) = zone.at.xz();
        let inside = (unit.position.x - x).hypot(unit.position.z - z) <= *zone.radius;
        if !inside || last.is_some_and(|l| l.distance(unit.position) < SPACING) || self.mine_ahead(unit.id).is_some() {
            return None;
        }
        let is_mine = |l: &Launcher| self.kinds.get(&l.unit).is_ok_and(|k| k.def.is_mine());
        (0..unit.equipment.len()).find(|i| matches!(&unit.kind.equipment[*i].spec, Component::Launcher(l) if is_mine(l)) && self.can_release(unit, *i, None).is_ok())
    }
}

/// Least distance in metres between known mines and the middle line of a ship that an automatic captain keeps, with a share of the usual care.
pub(crate) fn berth(spec: &Ship, care: f64) -> f64 {
    *spec.beam / 2.0 + APART * care
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_from_a_line_count_from_its_nearest_piece() {
        let line = [DVec2::ZERO, DVec2::new(100.0, 0.0), DVec2::new(100.0, 100.0)];
        assert_eq!([DVec2::new(50.0, 7.0), DVec2::new(130.0, 60.0), DVec2::new(-30.0, 40.0)].map(|p| beside(&line, p)), [7.0, 30.0, 50.0]);
        assert_eq!((beside(&line[..1], DVec2::X * 3.0), beside(&[], DVec2::ZERO)), (3.0, f64::INFINITY));
    }
}
