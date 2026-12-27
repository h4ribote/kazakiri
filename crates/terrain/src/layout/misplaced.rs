//! Finds what the author of a map has put where it cannot stand: on a runway, in the sea, or inside of something else.

use super::build::Furnishing;
use super::shape::{Slab, Taken};
use super::{Region, flat};
use glam::DVec2;
use kazakiri_data::Map;
use kazakiri_data::problem::Item;
use std::ops::Range;

/// Depth of water in which things that belong on land may stand.
const WET: f64 = 2.0;
/// Depth to which two things may reach into each other.
const CONTACT: f64 = 0.5;

/// Entry of the map with the things and the wires that it has placed.
pub(super) struct Owned {
    pub table: &'static str,
    pub name: String,
    /// Key of its place.
    pub place: &'static str,
    pub things: Range<usize>,
    pub wires: Range<usize>,
}

impl Owned {
    fn item(&self) -> Item {
        Item::default().key(self.table).key(&self.name).key(self.place)
    }
}

/// Solid part of something that an entry has placed.
struct Body {
    owner: usize,
    /// Definition of the whole.
    id: String,
    slab: Slab,
    /// Lowest and highest point.
    height: [f64; 2],
    is_unit: bool,
    /// Carries wires.
    is_mast: bool,
    /// Pieces of walls and fences may lead up to a house.
    is_piece: bool,
}

/// Position on the map for a message.
fn on_map(p: DVec2) -> String {
    format!("[{:.0}, {:.0}]", p.x, 0.0 - p.y)
}

impl Furnishing<'_> {
    /// Remarks on everything that the entries of the map have put in a wrong place, once for every entry and kind of mistake.
    pub(super) fn misplaced(&mut self, map: &Map) {
        let bodies = self.bodies(map);
        let found = [self.on_runways(&bodies), self.in_water(), self.raised(map), self.enclosed(&bodies), self.flooded(map)].concat();
        found.into_iter().for_each(|(item, message)| self.remark(item, message));
    }

    /// Solid parts of all things that the entries have placed.
    fn bodies(&self, map: &Map) -> Vec<Body> {
        let mut out = vec![];
        for (owner, owned) in self.owned.iter().enumerate() {
            for thing in &self.things[owned.things.clone()] {
                let prop = &self.props[thing.prop];
                let (is_mast, is_piece) = (!prop.value.wires.is_empty(), prop.value.joint.is_some());
                out.extend(super::solids(&prop.value, thing).map(|s| Body { owner, id: prop.id.to_string(), slab: Slab { center: s.center, ahead: s.ahead, half: s.half }, height: s.height, is_unit: false, is_mast, is_piece }));
            }
        }
        for (owner, owned) in self.owned.iter().enumerate().filter(|(_, owned)| owned.table == "objects") {
            let object = &map.objects[&owned.name];
            let Some((id, unit)) = object.unit.as_ref().and_then(|id| Some((id, &self.library.units.get(id)?.value))) else { continue };
            let (at, turn) = map.placed(object.at, object.heading, object.airfield.as_ref());
            let (at, ahead) = (DVec2::from(at.xz()), DVec2::new(turn.sin(), -turn.cos()));
            let [low, high] = unit.body();
            let middle = (low + high) / 2.0;
            let ground = object.airfield.as_ref().and_then(|f| self.terrain.strip(f)).map_or(self.terrain.surface(at.x, at.y), |s| s.center.y) + *object.height;
            let slab = Slab { center: at + ahead.perp() * middle.x - ahead * middle.z, ahead, half: DVec2::new(high.x - low.x, high.z - low.z) / 2.0 };
            out.push(Body { owner, id: id.to_string(), slab, height: [ground + low.y, ground + high.y], is_unit: true, is_mast: false, is_piece: false });
        }
        out
    }

    fn on_runways(&self, bodies: &[Body]) -> Vec<(Item, String)> {
        let mut found = vec![];
        for strip in &self.terrain.strips {
            let runway = Slab { center: flat(strip.center), ahead: DVec2::new(strip.heading.sin(), -strip.heading.cos()), half: DVec2::new(strip.half_width, strip.half_length) };
            for (owner, owned) in self.owned.iter().enumerate() {
                let body = bodies.iter().filter(|b| b.owner == owner).find(|b| b.slab.touches(&runway));
                let wire = self.wires[owned.wires.clone()].iter().find(|w| Slab::along(flat(w.from), flat(w.to), 0.1).touches(&runway));
                let message = match (body, wire) {
                    (Some(body), _) => format!("\"{}\" stands on the runway of the airfield \"{}\" at {}", body.id, strip.name, on_map(body.slab.center)),
                    (None, Some(wire)) => format!("a wire hangs across the runway of the airfield \"{}\" at {}", strip.name, on_map(flat(wire.from).midpoint(flat(wire.to)))),
                    (None, None) => continue,
                };
                found.push((owned.item(), message));
            }
        }
        found
    }

    fn in_water(&self) -> Vec<(Item, String)> {
        let wet = |owned: &Owned| {
            let things = self.things[owned.things.clone()].iter();
            let belongs = |prop: &kazakiri_data::Prop| prop.in_water || prop.solids.is_empty();
            // What stands higher than the sea has something below it, such as a pier, and what lies beyond the map is a mistake of another kind.
            let low = things.filter(|t| t.at.y < CONTACT && t.foot().abs().max_element() <= self.terrain.half_size);
            let thing = low.filter(|t| !belongs(&self.props[t.prop].value)).find(|t| self.terrain.ground(t.at.x, t.at.z) < -WET)?;
            let depth = -self.terrain.ground(thing.at.x, thing.at.z);
            Some((owned.item(), format!("\"{}\" stands in the sea at {}, which is {:.0}m deep there; only props with \"in_water = true\" belong there", self.props[thing.prop].id, on_map(thing.foot()), depth.ceil())))
        };
        self.owned.iter().filter_map(wet).collect()
    }

    /// Finds groups whose level ground would be an island of its own.
    fn raised(&self, map: &Map) -> Vec<(Item, String)> {
        let island = |(name, group): (&String, &kazakiri_data::map::Group)| {
            self.library.compositions.get(&group.composition)?.value.pad.as_ref()?;
            let (x, z) = map.placed(group.at, group.heading, group.airfield.as_ref()).0.xz();
            let height = self.terrain.natural(x, z);
            (height < -WET && x.abs().max(z.abs()) <= self.terrain.half_size).then(|| (Item::default().key("groups").key(name).key("at"), format!("the group lies in the sea at {}, which is {:.0}m deep there", on_map(DVec2::new(x, z)), (-height).ceil())))
        };
        map.groups.iter().filter_map(island).collect()
    }

    /// Finds things inside of those of an earlier entry. Units may be parts of one building, and wires may lead on from the same mast.
    fn enclosed(&self, bodies: &[Body]) -> Vec<(Item, String)> {
        let (mut taken, mut found, mut last) = (Taken::default(), vec![], None);
        for body in bodies {
            let inner = body.slab.grown(-CONTACT);
            let share = |other: &&Body| other.owner != body.owner && !(other.is_unit && body.is_unit) && !(other.is_mast && body.is_mast) && !other.is_piece && body.height[0].max(other.height[0]) + CONTACT < body.height[1].min(other.height[1]);
            let other = taken.touching(&inner).into_iter().map(|i| &bodies[i as usize]).find(share);
            taken.add(body.slab);
            let Some(other) = other.filter(|_| !body.is_piece && last != Some(body.owner)) else { continue };
            last = Some(body.owner);
            let entry = &self.owned[other.owner];
            found.push((self.owned[body.owner].item(), format!("\"{}\" stands inside of the \"{}\" of {}.{} at {}", body.id, other.id, entry.table, entry.name, on_map(body.slab.center))));
        }
        found
    }

    /// Finds areas without any land.
    fn flooded(&self, map: &Map) -> Vec<(Item, String)> {
        /// Samples along the side of an area.
        const SAMPLES: usize = 24;
        let is_flooded = |cover: &super::Cover| {
            let step = (cover.high - cover.low) / SAMPLES as f64;
            let samples = (0..SAMPLES * SAMPLES).map(|i| cover.low + (DVec2::new((i % SAMPLES) as f64, (i / SAMPLES) as f64) + 0.5) * step);
            let inside: Vec<f64> = samples.filter(|p| cover.share(*p) > 0.5).map(|p| self.terrain.ground(p.x, p.y)).collect();
            !inside.is_empty() && inside.iter().all(|height| *height <= 0.0)
        };
        let covers = self.covers[..self.areas].iter().filter(|cover| map.areas.contains_key(&cover.name) && is_flooded(cover));
        covers.map(|cover| (Item::default().key("areas").key(&cover.name).key(if matches!(cover.region, Region::Circle { .. }) { "at" } else { "outline" }), "the whole area lies in the sea, where nothing grows".to_string())).collect()
    }
}
