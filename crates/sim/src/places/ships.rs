//! Places of ships: water that is deep enough.

use crate::ship;
use kazakiri_data::mission::{Start, StartPoint};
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

/// Mistake in the place where a ship starts.
pub(super) fn start(terrain: &Terrain, start: &StartPoint, spec: &Ship) -> Option<String> {
    shallow(highest_ground(terrain, start, *spec.length), ship::depth(spec) + *start.depth).map(|place| format!("the ship starts {place} along its whole length"))
}

/// Mistake in a point of the route of a ship above ground with a given height. A submarine that starts under water goes up as far as periscope depth, but not to the surface.
pub(super) fn point(unit: &str, start: &Start, height: f64, spec: &Ship) -> Option<String> {
    let sunk = match (start, &spec.dive) {
        (Start::At(start), Some(dive)) => start.depth.min(*dive.periscope),
        _ => 0.0,
    };
    shallow(height, ship::depth(spec) + sunk).map(|place| format!("the ship \"{unit}\" cannot reach this point {place}"))
}
