//! Where the units of a mission and the objects of its map stand at the start, and the mistakes in these places.

mod air;
mod ground;
mod ships;

pub use ships::beaches;

use crate::kind::{Kind, Kinds};
use crate::mines;
use crate::ship::heading;
use crate::vehicle::block::Block;
use crate::vehicle::standing;
use anyhow::{Context, Result, bail};
use glam::{DQuat, DVec2, DVec3};
use ground::{described, inside, solid_things};
use kazakiri_data::map::Object;
use kazakiri_data::mission::{Action, Mission, Orders, Placement, Start};
use kazakiri_data::problem::Item;
use kazakiri_data::unit::Motion;
use kazakiri_data::{Library, Map};
use kazakiri_terrain::Terrain;
use std::collections::BTreeSet;

/// Depth in metres to which units may touch at the start.
const CONTACT: f64 = 0.2;

/// Height of the wheels in metres below which a helicopter starts on the ground.
pub(crate) const STANDING: f64 = 1.0;

/// Position and attitude in the world of a unit of a mission at its start.
pub(crate) fn start(terrain: &Terrain, kind: &Kind, start: &Start) -> Result<(DVec3, DQuat)> {
    Ok(match start {
        Start::Aboard(carrier) => bail!("the unit starts inside of \"{carrier}\" and not in the world"),
        Start::Deck(berth) => bail!("the unit starts on the deck of \"{}\"", berth.ship),
        Start::Approach(a) => bail!("the unit starts on the approach to \"{}\"", a.to),
        Start::Runway(field) => {
            let strip = terrain.strip(field).with_context(|| format!("airfield \"{field}\" does not exist"))?;
            (strip.start() + DVec3::Y * kind.center.y, strip.attitude())
        }
        Start::At(s) => {
            let (x, z) = s.at.xz();
            // Ships float with their center at the height that it has in the model.
            let y = match kind.def.motion {
                Motion::Ship(ref m) if m.cushion.is_some() => kind.center.y + terrain.surface(x, z),
                Motion::Ship(_) => kind.center.y - *s.depth,
                Motion::Fixed(_) => terrain.surface(x, z),
                Motion::Helicopter(_) => s.altitude.max(terrain.surface(x, z) + kind.center.y),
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

/// Finds units that start or are sent where they cannot be: aircraft in the air without enough speed, ships on land or in shallow water, vehicles and ground units in the sea, vehicles on slopes that they cannot climb, landings on unsuitable beaches, units inside of each other or of things of the map, and fields without room for their mines.
pub fn check(library: &Library, kinds: &Kinds, mission: &Mission, terrain: &Terrain, known: &dyn Fn(&Item) -> bool) -> Vec<(Item, String)> {
    let mut places = Places { library, kinds, mission, terrain, known, found: vec![] };
    places.starts();
    places.air_starts();
    places.runways();
    places.decks();
    places.obstructions();
    places.overlaps();
    places.enclosures();
    places.routes();
    places.beaches();
    places.hunts();
    places.found.extend(mines::check(kinds, mission, terrain, known));
    places.found
}

/// Entry with the place of a unit.
fn at(name: &str, placement: &Placement) -> Item {
    Item::default().key("units").key(name).key("start").key(if matches!(placement.start, Start::Runway(_)) { "runway" } else { "at" })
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
            let mistake = match motion {
                Motion::Ship(spec) => ships::start(terrain, start, spec),
                Motion::Fixed(_) => ground::building(terrain.ground(x, z)),
                Motion::Vehicle(spec) => ground::vehicle(terrain, start, spec).or_else(|| {
                    let setup = self.library.units[&placement.unit].value.setup.as_ref().filter(|_| placement.set_up)?;
                    ground::set_up(terrain, start, spec, setup)
                }),
                Motion::Helicopter(_) => air::helicopter(terrain, self.kinds.get(&placement.unit).ok(), start),
                Motion::Aircraft(_) | Motion::Missile(_) | Motion::Torpedo(_) | Motion::Buoy(_) | Motion::Cloud(_) => None,
            };
            self.found.extend(mistake.map(|message| (item, message)));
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
            if !matches!(kind.def.motion, Motion::Vehicle(_) | Motion::Aircraft(_) | Motion::Helicopter(_) | Motion::Ship(_)) {
                continue;
            }
            let block = Block::new(&kind.hull, position, heading(attitude * DVec3::NEG_Z));
            let touches = solid_things(self.terrain, block.center, block.reach()).filter_map(|(thing, b)| Some((thing, block.touch(&b)?)));
            let Some((thing, touch)) = touches.max_by(|a, b| a.1.depth.total_cmp(&b.1.depth)).filter(|(_, t)| t.depth > CONTACT) else { continue };
            let away = heading(DVec3::new(touch.normal.x, 0.0, touch.normal.y)).to_degrees().rem_euclid(360.0);
            self.found.push((at(name, placement), format!("the unit starts inside of {}; move it by at least {:.0}m toward {away:.0}deg", described(self.terrain, thing), touch.depth.ceil())));
        }
    }

    /// Orders of all units, those of triggers included, with their place in the mission.
    fn orders(&self) -> Vec<(Item, &String, &Orders)> {
        let given = self.mission.units.iter().map(|(name, p)| (Item::default().key("units").key(name).key("orders"), name, &p.orders));
        let later = self.mission.triggers.iter().flat_map(|(name, t)| {
            let at = Item::default().key("triggers").key(name).key("do");
            t.actions.iter().enumerate().filter_map(move |(i, a)| if let Action::Order { unit, orders } = a { Some((at.index(i).key("order").key("orders"), unit, &**orders)) } else { None })
        });
        given.chain(later).collect()
    }

    /// Finds points of routes that ships and vehicles with an order to follow them cannot reach.
    fn routes(&mut self) {
        let (mut done, mut found) = (BTreeSet::new(), vec![]);
        for (_, unit, orders) in self.orders() {
            let (Some(route), Some(motion)) = (&orders.route, self.motion(unit)) else { continue };
            for (i, point) in self.mission.routes.get(route).into_iter().flat_map(|r| r.points.iter().enumerate()) {
                let item = Item::default().key("routes").key(route).key("points").index(i);
                let (x, z) = point.xz();
                let (height, place) = (self.terrain.ground(x, z), DVec2::new(x, z));
                let mistake = match motion {
                    Motion::Ship(spec) => ships::point(unit, &self.mission.units[unit].start, height, spec).or_else(|| inside(self.terrain, "ship", unit, place, *spec.beam)),
                    Motion::Vehicle(spec) => ground::point(unit, height, spec).or_else(|| inside(self.terrain, "vehicle", unit, place, *spec.width)),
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
