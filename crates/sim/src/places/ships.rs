//! Places of ships: water that is deep enough, and beaches on which they can set their cargo ashore.

use super::Places;
use super::ground::solid_things;
use crate::cargo::Space;
use crate::kind::Kind;
use crate::ship::beach::{Shore, run_up};
use crate::ship::{self, Flaw};
use crate::vehicle::block::Block;
use glam::DVec3;
use kazakiri_data::mission::{Beach, Start, StartPoint};
use kazakiri_data::quantity::{Angle, Point};
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::Ship;
use kazakiri_terrain::Terrain;

/// Highest ground under a ship at its start.
fn highest_ground(terrain: &Terrain, start: &StartPoint, length: f64) -> f64 {
    let (x, z) = start.at.xz();
    let along = ship::along(*start.heading) * length;
    [-0.5, 0.0, 0.5].map(|share| terrain.ground(x + along.x * share, z + along.z * share)).into_iter().fold(f64::NEG_INFINITY, f64::max)
}

/// What keeps a ship out of a place whose ground has a given height.
fn shallow(height: f64, needed: f64) -> Option<String> {
    match height {
        h if h >= 0.0 => Some(format!("on land; it needs water with a depth of at least {needed:.0}m")),
        h if h > -needed => Some(format!("in water that is only {:.0}m deep; it needs at least {needed:.0}m", -h)),
        _ => None,
    }
}

/// Way behind the point of a beach on which the shore has to begin.
const BEHIND: f64 = 150.0;

/// Mistake in the place where a ship starts.
pub(super) fn start(terrain: &Terrain, start: &StartPoint, spec: &Ship) -> Option<String> {
    if spec.cushion.is_some() {
        let (x, z) = start.at.xz();
        return (!ship::rides(terrain, spec, DVec3::new(x, 0.0, z), *start.heading)).then(|| "the hovercraft starts on ground that is too steep or too rough for its cushion".into());
    }
    shallow(highest_ground(terrain, start, *spec.length), ship::depth(spec) + *start.depth).map(|place| format!("the ship starts {place} along its whole length"))
}

/// Mistake in a point of the route of a ship above ground with a given height. A submarine that starts under water goes up as far as periscope depth, but not to the surface.
pub(super) fn point(unit: &str, start: &Start, height: f64, spec: &Ship) -> Option<String> {
    if spec.cushion.is_some() {
        return None;
    }
    let sunk = match (start, &spec.dive) {
        (Start::At(start), Some(dive)) => start.depth.min(*dive.periscope),
        _ => 0.0,
    };
    shallow(height, ship::depth(spec) + sunk).map(|place| format!("the ship \"{unit}\" cannot reach this point {place}"))
}

/// Mistake in a beach for a ship with its cargo.
pub(crate) fn landing(terrain: &Terrain, ship: &Kind, cargo: Vec<&Kind>, beach: &Beach) -> Option<String> {
    let Motion::Ship(spec) = &ship.def.motion else { return None };
    let run = run_up(spec);
    let (x, z) = beach.at.xz();
    let ahead = ship::along(*beach.heading);
    let from = DVec3::new(x, 0.0, z) - ahead * run;
    let space = |body: &Block| if solid_things(terrain, body.center, body.reach()).any(|(_, b)| body.touch(&b).is_some()) { Space::Closed } else { Space::Free };
    let shore = Shore { terrain, space: &space, ship, cargo };
    let hovers = spec.cushion.is_some();
    let limit = if hovers { run } else { run + BEHIND };
    let Some(landfall) = shore.landfall(from, *beach.heading, limit, hovers) else {
        return Some(format!("the ship meets no shore from {run:.0}m before this point to {BEHIND:.0}m behind it"));
    };
    let place = from + ahead * landfall.way;
    let there = format!("at [{:.0}, {:.0}]", place.x, 0.0 - place.z);
    Some(match landfall.flaw? {
        Flaw::Stern => format!("the rear half of the ship touches the ground first {there}; it needs a steeper beach, or deeper water before it"),
        Flaw::Deep => format!("the ship stops {there}, where the water at the end of its ramp is {:.1}m deep, too deep for what it carries; it needs a steeper beach", landfall.depth),
        Flaw::Steep => format!("the ground {there} or behind it is too steep"),
        Flaw::Blocked => format!("something stands in the way {there}, or beside the ramp there"),
    })
}

/// Beaches of a map on which a ship can set a cargo ashore, at least some hundred metres apart, each with the way onto it straight up the shore.
pub fn beaches(terrain: &Terrain, ship: &Kind, cargo: &[&Kind]) -> Vec<Beach> {
    /// Distance between the places that are looked at, between two beaches, and over which the rise of the shore is measured.
    const GRID: f64 = 50.0;
    const APART: f64 = 400.0;
    const RISE: f64 = 60.0;
    let count = (terrain.half_size / GRID) as i32;
    let wet = |x: f64, z: f64| terrain.ground(x, z) < 0.0;
    let mut found: Vec<Beach> = vec![];
    for (i, k) in (-count..count).flat_map(|i| (-count..count).map(move |k| (i, k))) {
        let (x, z) = (i as f64 * GRID, k as f64 * GRID);
        if terrain.ceiling(x, z) <= 0.0 && terrain.ceiling(x + GRID, z + GRID) <= 0.0 || wet(x, z) == wet(x + GRID, z) && wet(x, z) == wet(x, z + GRID) {
            continue;
        }
        let rise = |dx: f64, dz: f64| terrain.ground(x + dx, z + dz) - terrain.ground(x - dx, z - dz);
        let up = DVec3::new(rise(RISE, 0.0), 0.0, rise(0.0, RISE)).normalize_or_zero();
        // The sea ends somewhere along the way up.
        let Some(way) = (-40..40).map(|s| s as f64 * 2.0).find(|s| !wet(x + up.x * s, z + up.z * s)) else { continue };
        let at = Point { east: (x + up.x * way).round(), north: 0.0 - (z + up.z * way).round() };
        let near = |b: &Beach| (b.at.east - at.east).hypot(b.at.north - at.north) < APART;
        let beach = Beach { at, heading: Angle((up.x.atan2(-up.z).to_degrees().round().rem_euclid(360.0) + 0.0).to_radians()), stays: false };
        if up != DVec3::ZERO && !found.iter().any(near) && landing(terrain, ship, cargo.to_vec(), &beach).is_none() {
            found.push(beach);
        }
    }
    found
}

impl Places<'_> {
    /// Finds orders to land where the ship cannot set its cargo ashore.
    pub(super) fn beaches(&mut self) {
        let mut found = vec![];
        for (item, unit, orders) in self.orders() {
            let Some(beach) = &orders.beach else { continue };
            let item = item.key("beach");
            let Some(placement) = self.mission.units.get(unit).filter(|_| !(self.known)(&item)) else { continue };
            let Ok(ship) = self.kinds.get(&placement.unit) else { continue };
            let aboard = self.mission.units.values().filter(|p| p.start.carrier() == Some(unit)).filter_map(|p| self.kinds.get(&p.unit).ok()).map(|k| &**k);
            found.extend(landing(self.terrain, ship, aboard.collect(), beach).map(|message| (item, message)));
        }
        self.found.extend(found);
    }

    /// Finds orders to hunt in a zone without water for the ship.
    pub(super) fn hunts(&mut self) {
        /// Places that are looked at along the radius of a zone.
        const LOOKS: i32 = 10;
        let mut found = vec![];
        for (item, unit, orders) in self.orders() {
            let Some((name, zone)) = orders.hunt.as_ref().and_then(|h| self.mission.zones.get_key_value(&h.zone)) else { continue };
            let item = item.key("hunt").key("zone");
            let Some(placement) = self.mission.units.get(unit).filter(|_| !(self.known)(&item)) else { continue };
            let Ok(kind) = self.kinds.get(&placement.unit) else { continue };
            let Motion::Ship(spec) = &kind.def.motion else { continue };
            let ((x, z), needed) = (zone.at.xz(), ship::room(spec));
            let places = (-LOOKS..=LOOKS).flat_map(|i| (-LOOKS..=LOOKS).map(move |k| (i, k))).filter(|(i, k)| i * i + k * k <= LOOKS * LOOKS);
            let step = *zone.radius / LOOKS as f64;
            if !places.into_iter().any(|(i, k)| self.terrain.ground(x + i as f64 * step, z + k as f64 * step) < -needed) {
                found.push((item, format!("the zone \"{name}\" has no water for \"{unit}\", which needs a depth of at least {needed:.0}m to hunt there")));
            }
        }
        self.found.extend(found);
    }
}
