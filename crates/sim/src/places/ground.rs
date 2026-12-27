//! Places of vehicles and buildings, and the things of the map that stand there already.

use super::{Places, at, start};
use crate::statics::CURB;
use crate::vehicle::block::Block;
use crate::vehicle::steepness;
use glam::{DVec2, DVec3};
use kazakiri_data::mission::{Start, StartPoint};
use kazakiri_data::prop::Obstacle;
use kazakiri_data::unit::motion::Vehicle;
use kazakiri_data::unit::{Motion, Setup};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::Thing;

/// Things of the map with their bodies near a place, except for those that vehicles pass through or over.
pub(super) fn solid_things(terrain: &Terrain, at: DVec2, reach: f64) -> impl Iterator<Item = (&Thing, Block)> {
    let layout = terrain.layout();
    let things = layout.things_near(at, reach).filter(|t| layout.prop(t).vehicles != Obstacle::Yields);
    things.flat_map(|t| layout.solids(t).filter(|s| s.height[1] > t.at.y + CURB).map(move |s| (t, Block::from(s))))
}

/// Thing as the messages name it: by its prop and its place on the map.
pub(super) fn described(terrain: &Terrain, thing: &Thing) -> String {
    format!("a \"{}\" of the map, which stands at [{:.0}, {:.0}]", terrain.layout().props[thing.prop].id, thing.at.x, 0.0 - thing.at.z)
}

/// Mistake in the place where something starts that stands on the ground.
pub(super) fn building(height: f64) -> Option<String> {
    (height < 0.0).then(|| format!("the unit stands on the ground, but starts in the sea, which is {:.0}m deep there", (-height).ceil()))
}

/// Mistake in the place where a vehicle starts.
pub(super) fn vehicle(terrain: &Terrain, start: &StartPoint, spec: &Vehicle) -> Option<String> {
    let (x, z) = start.at.xz();
    let height = terrain.ground(x, z);
    if spec.swims.is_some_and(|s| -height > *s.draft) {
        return None;
    }
    let slope = steepness(terrain, spec, x, z);
    if spec.swims.is_none() && -height > *spec.ford {
        Some(format!("the vehicle starts in water that is {:.1}m deep; it can only wade through {:.1}m", -height, *spec.ford))
    } else {
        (slope > *spec.climb).then(|| format!("the vehicle starts on a slope of {:.0}deg; it can only climb {:.0}deg", slope.to_degrees().ceil(), spec.climb.to_degrees()))
    }
}

/// Mistake in the place where a vehicle stands set up from the start.
pub(super) fn set_up(terrain: &Terrain, start: &StartPoint, spec: &Vehicle, setup: &Setup) -> Option<String> {
    let (x, z) = start.at.xz();
    if terrain.ground(x, z) < 0.0 {
        return Some("the vehicle stands set up in water, where it cannot unfold; move it ashore or remove \"set_up\"".into());
    }
    let slope = steepness(terrain, spec, x, z);
    (slope > *setup.steepest).then(|| format!("the vehicle stands set up on a slope of {:.0}deg, but it only sets up on up to {:.0}deg", slope.to_degrees().ceil(), setup.steepest.to_degrees()))
}

/// Mistake in a point of the route of a vehicle above ground with a given height.
pub(super) fn point(unit: &str, height: f64, spec: &Vehicle) -> Option<String> {
    (-height > *spec.ford && spec.swims.is_none()).then(|| format!("the vehicle \"{unit}\" cannot reach this point in water that is {:.1}m deep; it can only wade through {:.1}m", -height, *spec.ford))
}

/// Mistake in a point of a route that lies inside of a thing of the map. Half of the width of the unit fits between the point and whatever stands beside it.
pub(super) fn inside(terrain: &Terrain, what: &str, unit: &str, place: DVec2, width: f64) -> Option<String> {
    let stops = |thing: &Thing| terrain.layout().prop(thing).vehicles == Obstacle::Stops;
    let thing = solid_things(terrain, place, width / 2.0).find(|(thing, b)| stops(thing) && b.margin(place) < width / 2.0)?.0;
    Some(format!("the {what} \"{unit}\" cannot reach this point inside of {}", described(terrain, thing)))
}

impl Places<'_> {
    /// Finds buildings that stand on a road or on a runway.
    pub(super) fn obstructions(&mut self) {
        /// Way by which a building may reach over the edge of a road, and distance between the places that are looked at.
        const EDGE: f64 = 0.5;
        const STEP: f64 = 1.0;
        let terrain = self.terrain;
        for (name, placement) in self.mission.units.iter().filter(|(name, p)| !(self.known)(&at(name, p))) {
            let Ok(kind) = self.kinds.get(&placement.unit) else { continue };
            let (Motion::Fixed(_), Start::At(_), Ok((position, attitude))) = (&kind.def.motion, &placement.start, start(terrain, kind, &placement.start)) else { continue };
            let (low, high) = (kind.hull.low + EDGE, kind.hull.high - EDGE);
            let places = |low: f64, high: f64| {
                let count = ((high - low) / STEP).ceil().clamp(0.0, 200.0) as usize;
                (0..=count).map(move |i| if count == 0 { (low + high) / 2.0 } else { low + (high - low) * i as f64 / count as f64 })
            };
            let mut ground = places(low.x, high.x).flat_map(|x| places(low.z, high.z).map(move |z| (x, z))).map(|(x, z)| position + attitude * DVec3::new(x, 0.0, z));
            let on = ground.find_map(|p| {
                let on_road = terrain.layout().road_at(DVec2::new(p.x, p.z), 0.0).is_some_and(|r| r.offset.abs() < terrain.layout().roads[r.road].half);
                let strip = terrain.strips.iter().find(|s| s.on_runway(p.x, p.z));
                strip.map(|s| format!("the runway of the airfield \"{}\"", s.name)).or(on_road.then(|| "a road".into())).map(|what| (what, p))
            });
            self.found.extend(on.map(|(what, p)| (at(name, placement), format!("the building stands on {what} at [{:.0}, {:.0}]", p.x, 0.0 - p.z))));
        }
    }
}
