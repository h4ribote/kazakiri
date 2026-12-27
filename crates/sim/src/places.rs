//! Where the units of a mission and the objects of its map stand at the start, and the mistakes in these places.

use crate::kind::{Kind, Kinds};
use crate::ship::{self, heading};
use crate::statics::CURB;
use crate::vehicle::block::Block;
use crate::vehicle::{standing, steepness};
use anyhow::{Context, Result};
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::map::Object;
use kazakiri_data::mission::{Action, Mission, Placement, Start, StartPoint};
use kazakiri_data::problem::Item;
use kazakiri_data::prop::Obstacle;
use kazakiri_data::unit::Motion;
use kazakiri_data::{Library, Map};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::layout::Thing;
use std::collections::BTreeSet;

/// Depth in metres to which units may touch at the start.
const CONTACT: f64 = 0.2;

/// Position and attitude of a unit of a mission at its start.
pub(crate) fn start(terrain: &Terrain, kind: &Kind, start: &Start) -> Result<(DVec3, DQuat)> {
    Ok(match start {
        Start::Runway(field) => {
            let strip = terrain.strip(field).with_context(|| format!("airfield \"{field}\" does not exist"))?;
            (strip.start() + DVec3::Y * kind.center.y, strip.attitude())
        }
        Start::At(s) => {
            let (x, z) = s.at.xz();
            // Ships float with their center at the height that it has in the model.
            let y = match kind.def.motion {
                Motion::Ship(_) => kind.center.y,
                Motion::Fixed(_) => terrain.surface(x, z),
                _ => *s.altitude,
            };
            standing(terrain, kind, x, z, *s.heading).unwrap_or((DVec3::new(x, y, z), DQuat::from_rotation_y(-*s.heading)))
        }
    })
}

/// Position and heading of an object of a map.
pub(crate) fn object(terrain: &Terrain, map: &Map, object: &Object) -> Result<(DVec3, f64)> {
    let (at, heading) = map.placed(object.at, object.heading, object.airfield.as_ref());
    let (x, z) = at.xz();
    let ground = match &object.airfield {
        Some(field) => terrain.strip(field).with_context(|| format!("airfield \"{field}\" does not exist"))?.center.y,
        None => terrain.surface(x, z),
    };
    Ok((DVec3::new(x, ground + *object.height, z), heading))
}

struct Places<'a> {
    library: &'a Library,
    kinds: &'a Kinds,
    mission: &'a Mission,
    terrain: &'a Terrain,
    /// Whether an entry has a mistake already, so that its value means nothing.
    known: &'a dyn Fn(&Item) -> bool,
    found: Vec<(Item, String)>,
}

/// Finds units that start or are sent where they cannot be: ships on land or in shallow water, vehicles and ground units in the sea, vehicles on slopes that they cannot climb, and units inside of each other or of things of the map.
pub fn check(library: &Library, kinds: &Kinds, mission: &Mission, terrain: &Terrain, known: &dyn Fn(&Item) -> bool) -> Vec<(Item, String)> {
    let mut places = Places { library, kinds, mission, terrain, known, found: vec![] };
    places.starts();
    places.obstructions();
    places.overlaps();
    places.enclosures();
    places.routes();
    places.found
}

/// Entry with the place of a unit.
fn at(name: &str, placement: &Placement) -> Item {
    Item::default().key("units").key(name).key("start").key(if matches!(placement.start, Start::Runway(_)) { "runway" } else { "at" })
}

/// Things of the map with their bodies near a place, except for those that vehicles pass through or over.
fn solid_things(terrain: &Terrain, at: DVec2, reach: f64) -> impl Iterator<Item = (&Thing, Block)> {
    let layout = terrain.layout();
    let things = layout.things_near(at, reach).filter(|t| layout.prop(t).vehicles != Obstacle::Yields);
    things.flat_map(|t| layout.solids(t).filter(|s| s.height[1] > t.at.y + CURB).map(move |s| (t, Block::from(s))))
}

/// Thing as the messages name it: by its prop and its place on the map.
fn described(terrain: &Terrain, thing: &Thing) -> String {
    format!("a \"{}\" of the map, which stands at [{:.0}, {:.0}]", terrain.layout().props[thing.prop].id, thing.at.x, 0.0 - thing.at.z)
}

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

impl Places<'_> {
    fn motion(&self, unit: &str) -> Option<&Motion> {
        self.library.units.get(&self.mission.units.get(unit)?.unit).map(|u| &u.value.motion)
    }

    fn starts(&mut self) {
        let terrain = self.terrain;
        for (name, placement) in &self.mission.units {
            let item = at(name, placement);
            let (Start::At(start), Some(motion)) = (&placement.start, self.motion(name)) else { continue };
            if (self.known)(&item) {
                continue;
            }
            let (x, z) = start.at.xz();
            let height = terrain.ground(x, z);
            let mistake = match motion {
                Motion::Ship(spec) => shallow(highest_ground(terrain, start, *spec.length), ship::depth(spec)).map(|place| format!("the ship starts {place} along its whole length")),
                Motion::Fixed(_) => (height < 0.0).then(|| format!("the unit stands on the ground, but starts in the sea, which is {:.0}m deep there", (-height).ceil())),
                Motion::Vehicle(spec) => {
                    let slope = steepness(terrain, spec, x, z);
                    if -height > *spec.ford {
                        Some(format!("the vehicle starts in water that is {:.1}m deep; it can only wade through {:.1}m", -height, *spec.ford))
                    } else {
                        (slope > *spec.climb).then(|| format!("the vehicle starts on a slope of {:.0}deg; it can only climb {:.0}deg", slope.to_degrees().ceil(), spec.climb.to_degrees()))
                    }
                }
                Motion::Aircraft(_) | Motion::Missile(_) | Motion::Cloud(_) => None,
            };
            self.found.extend(mistake.map(|message| (item, message)));
        }
    }

    /// Finds buildings that stand on a road or on a runway.
    fn obstructions(&mut self) {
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

    /// Whether two units appear at the same time.
    fn meet(&self, a: &str, b: &str) -> bool {
        let waits = |name: &str| self.mission.units[name].waits;
        let stays = |name: &str| !waits(name) && matches!(self.motion(name), Some(Motion::Fixed(_)));
        let spawns = |action: &Action| if let Action::Spawn(units) = action { units.iter().any(|u| u == a) && units.iter().any(|u| u == b) } else { false };
        (!waits(a) && !waits(b)) || stays(a) || stays(b) || self.mission.triggers.values().any(|t| t.actions.iter().any(spawns))
    }

    /// Finds units inside of each other or of a building of the map. Things that never move may overlap, because parts of a building can be units of their own.
    fn overlaps(&mut self) {
        let Some(map) = self.library.maps.get(&self.mission.map).map(|m| m.value.clone()) else { return };
        let objects = map.objects.iter().filter_map(|(name, o)| {
            let kind = self.kinds.get(o.unit.as_ref()?).ok()?;
            let (position, heading) = object(self.terrain, &map, o).ok()?;
            Some((name, Block::new(&kind.hull, position, heading)))
        });
        let objects: Vec<_> = objects.collect();
        let units = self.mission.units.iter().filter(|(name, p)| !(self.known)(&at(name, p))).filter_map(|(name, p)| {
            let kind = self.kinds.get(&p.unit).ok()?;
            let (position, attitude) = start(self.terrain, kind, &p.start).ok()?;
            let moves = !matches!(kind.def.motion, Motion::Fixed(_));
            Some((name, p, Block::new(&kind.hull, position, heading(attitude * DVec3::NEG_Z)), moves))
        });
        let units: Vec<_> = units.collect();
        for (i, (name, placement, block, moves)) in units.iter().enumerate() {
            let earlier = units[..i].iter().filter(|(other, _, _, other_moves)| (*moves || *other_moves) && self.meet(name, other)).map(|(other, _, b, _)| (format!("the unit \"{other}\""), b));
            let buildings = objects.iter().filter(|_| *moves).map(|(other, b)| (format!("the object \"{other}\" of the map"), b));
            let touches = earlier.chain(buildings).filter_map(|(what, b)| Some((what, block.touch(b)?)));
            let Some((what, touch)) = touches.max_by(|a, b| a.1.depth.total_cmp(&b.1.depth)).filter(|(_, t)| t.depth > CONTACT) else { continue };
            let away = heading(DVec3::new(touch.normal.x, 0.0, touch.normal.y)).to_degrees().rem_euclid(360.0);
            self.found.push((at(name, placement), format!("the unit starts inside of {what}; move it by at least {:.0}m toward {away:.0}deg", touch.depth.ceil())));
        }
    }

    /// Finds units that start inside of things of the map. Only what vehicles pass, such as a net, may contain a unit.
    fn enclosures(&mut self) {
        for (name, placement) in self.mission.units.iter().filter(|(name, p)| !(self.known)(&at(name, p))) {
            let Ok(kind) = self.kinds.get(&placement.unit) else { continue };
            let Ok((position, attitude)) = start(self.terrain, kind, &placement.start) else { continue };
            // Buildings of a mission may stand on or against what is there already.
            if !matches!(kind.def.motion, Motion::Vehicle(_) | Motion::Aircraft(_) | Motion::Ship(_)) {
                continue;
            }
            let block = Block::new(&kind.hull, position, heading(attitude * DVec3::NEG_Z));
            let touches = solid_things(self.terrain, block.center, block.reach()).filter_map(|(thing, b)| Some((thing, block.touch(&b)?)));
            let Some((thing, touch)) = touches.max_by(|a, b| a.1.depth.total_cmp(&b.1.depth)).filter(|(_, t)| t.depth > CONTACT) else { continue };
            let away = heading(DVec3::new(touch.normal.x, 0.0, touch.normal.y)).to_degrees().rem_euclid(360.0);
            self.found.push((at(name, placement), format!("the unit starts inside of {}; move it by at least {:.0}m toward {away:.0}deg", described(self.terrain, thing), touch.depth.ceil())));
        }
    }

    /// Finds points of routes that ships and vehicles with an order to follow them cannot reach.
    fn routes(&mut self) {
        let given = self.mission.units.iter().map(|(name, p)| (name, &p.orders));
        let later = self.mission.triggers.values().flat_map(|t| &t.actions).filter_map(|a| if let Action::Order { unit, orders } = a { Some((unit, orders)) } else { None });
        let (mut done, mut found) = (BTreeSet::new(), vec![]);
        for (unit, orders) in given.chain(later) {
            let (Some(route), Some(motion)) = (&orders.route, self.motion(unit)) else { continue };
            for (i, point) in self.mission.routes.get(route).into_iter().flat_map(|r| r.points.iter().enumerate()) {
                let item = Item::default().key("routes").key(route).key("points").index(i);
                let (x, z) = point.xz();
                let height = self.terrain.ground(x, z);
                // Half of the width of the unit fits between the point and whatever stands beside it.
                let inside = |what: &str, width: f64| {
                    let place = DVec2::new(x, z);
                    let stops = |thing: &Thing| self.terrain.layout().prop(thing).vehicles == Obstacle::Stops;
                    let thing = solid_things(self.terrain, place, width / 2.0).find(|(thing, b)| stops(thing) && b.margin(place) < width / 2.0)?.0;
                    Some(format!("the {what} \"{unit}\" cannot reach this point inside of {}", described(self.terrain, thing)))
                };
                let mistake = match motion {
                    Motion::Ship(spec) => shallow(height, ship::depth(spec)).map(|place| format!("the ship \"{unit}\" cannot reach this point {place}")).or_else(|| inside("ship", *spec.beam)),
                    Motion::Vehicle(spec) if -height > *spec.ford => Some(format!("the vehicle \"{unit}\" cannot reach this point in water that is {:.1}m deep; it can only wade through {:.1}m", -height, *spec.ford)),
                    Motion::Vehicle(spec) => inside("vehicle", *spec.width),
                    _ => None,
                };
                if let Some(message) = mistake.filter(|_| !(self.known)(&item))
                    && done.insert((route, i))
                {
                    found.push((item, message));
                }
            }
        }
        self.found.extend(found);
    }
}
