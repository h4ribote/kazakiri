//! Decks of ships as moving ground for aircraft: where they are, how they move, and what stands on them.

mod crew;

pub use crew::{Act, Held, Tied};
pub(crate) use crew::StartState;

use crate::aircraft::Aircraft;
use crate::flight::facing;
use crate::kind::{Hull, Kind};
use crate::rotor::Helicopter;
use crate::ship::heading;
use crate::unit::{MotionState, SideId, Unit, UnitId};
use crate::vehicle::block::Block;
use crate::world::World;
use anyhow::{Context, Result};
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::mission::Berth;
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::{Deck as Spec, DeckLanding};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::smooth;

/// Distance from a ship and height above its deck at which the flight assistance ceases to follow its motion. Up to half of that height it follows completely.
const BESIDE: f64 = 120.0;
const ABOVE: f64 = 60.0;
/// Depth below the surface down to which something still counts as standing on it.
const SUNK: f64 = 2.0;
/// Half of the side of a square that stands for the disc of a rotor, relative to its radius, and height that it takes.
const DISC: f64 = 0.85;
const TALL: f64 = 5.0;
/// Greatest height above the deck at which a hook catches a wire, and depth below it, in which the tires give way.
const CATCH: [f64; 2] = [-1.5, 0.6];
/// Room beside the wings during a landing and a start.
const BESIDE_WINGS: f64 = 1.0;

/// Deck of a ship at one moment.
#[derive(Clone, Copy)]
pub struct Deck<'a> {
    pub ship: UnitId,
    spec: &'a Spec,
    kind: &'a Kind,
    /// Place of the origin of the model in the world, and its attitude.
    origin: DVec3,
    attitude: DQuat,
    center: DVec3,
    velocity: DVec3,
    /// Rate of the turn about the vertical, positive to the left.
    turn: f64,
    /// Distance from the center to the farthest corner of the surface.
    reach: f64,
}

/// Place of the center and attitude in which something is tied to a deck, in the coordinates of the model of the ship.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lashing {
    pub ship: UnitId,
    pub at: DVec3,
    pub turn: DQuat,
}

/// Place for landings with wings at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    /// Middle of the end over which aircraft come in.
    pub begin: DVec3,
    /// Level direction of the landing.
    pub ahead: DVec3,
    pub length: f64,
    pub half_width: f64,
    /// Way from the beginning to the place at which the wheels touch.
    pub aim: f64,
    /// Slope of the approach as a share of the way.
    pub slope: f64,
}

impl<'a> Deck<'a> {
    /// The deck of a ship that floats.
    pub fn of(unit: &'a Unit) -> Option<Deck<'a>> {
        let MotionState::Ship(state) = &unit.motion else { return None };
        let spec = unit.kind.def.deck().filter(|_| unit.alive())?;
        let middle = DVec2::new(unit.kind.center.x, unit.kind.center.z);
        let reach = spec.outline.iter().map(|c| DVec2::from(*c).distance(middle)).fold(0.0, f64::max);
        Some(Deck { ship: unit.id, spec, kind: &unit.kind, origin: unit.position - unit.attitude * unit.kind.center, attitude: unit.attitude, center: unit.position, velocity: unit.velocity, turn: -state.turning(), reach })
    }

    /// Place in the model of a place in the world.
    pub fn local(&self, p: DVec3) -> DVec3 {
        self.attitude.inverse() * (p - self.origin)
    }

    /// Place in the world of a place in the model.
    pub fn world(&self, p: DVec3) -> DVec3 {
        self.origin + self.attitude * p
    }

    /// Direction in the world of one in the model.
    pub fn along(&self, direction: DVec3) -> DVec3 {
        self.attitude * direction
    }

    /// Ties something to the deck in the pose that it has now.
    pub fn tie(&self, position: DVec3, attitude: DQuat) -> Lashing {
        Lashing { ship: self.ship, at: self.local(position), turn: (self.attitude.inverse() * attitude).normalize() }
    }

    /// Position, attitude and velocity in the world of something that is tied to the deck.
    pub fn pose(&self, l: &Lashing) -> (DVec3, DQuat, DVec3) {
        let position = self.world(l.at);
        (position, (self.attitude * l.turn).normalize(), self.velocity_at(position))
    }

    /// Height of the level part of the surface at a place, also beyond its edge.
    fn plane(&self, x: f64, z: f64) -> f64 {
        let (n, on) = (self.along(DVec3::Y), self.world(DVec3::Y * *self.spec.height));
        on.y - (n.x * (x - on.x) + n.z * (z - on.z)) / n.y
    }

    /// Height of the surface at a place, also beyond its edge.
    pub fn height(&self, x: f64, z: f64) -> f64 {
        self.plane(x, z) + self.spec.profile(self.flat(x, z).y).0 - *self.spec.height
    }

    /// Direction at right angles to the surface at a place.
    fn normal(&self, x: f64, z: f64) -> DVec3 {
        self.along(DVec3::new(0.0, 1.0, self.spec.profile(self.flat(x, z).y).1).normalize())
    }

    /// Place in the model below or above a place in the world, on the surface.
    fn flat(&self, x: f64, z: f64) -> DVec2 {
        let p = self.local(DVec3::new(x, self.plane(x, z), z));
        DVec2::new(p.x, p.z)
    }

    /// Mount on the ship, as a place and a direction in the model.
    pub(crate) fn mount(&self, name: &str) -> Option<(DVec3, DVec3)> {
        let mount = self.kind.model.as_ref()?.mounts.get(name)?;
        Some((mount.at, mount.direction.normalize()))
    }

    /// Rate of the turn of the ship about the vertical in radians per second.
    pub(crate) fn turning(&self) -> f64 {
        self.turn
    }

    pub(crate) fn landing(&self) -> Option<&'a DeckLanding> {
        self.spec.landing.as_ref()
    }

    /// Area for landings with a hook.
    pub fn area(&self) -> Option<Area> {
        let l = self.landing()?;
        let (from, along) = self.mount(&l.from)?;
        Some(Area { begin: self.world(from), ahead: self.along(along).with_y(0.0).normalize(), length: *l.length, half_width: *l.width / 2.0, aim: *l.aim, slope: l.slope.tan() })
    }

    /// Whether a hook that moves from one place to another during a step catches a wire.
    pub(crate) fn catches(&self, from: DVec3, to: DVec3) -> bool {
        let Some(landing) = self.landing() else { return false };
        // The first place is seen from the ship as it was a step ago.
        let (a, b) = (self.local(from + self.velocity_at(from) * crate::STEP), self.local(to));
        landing.wires.iter().filter_map(|w| self.mount(w)).any(|(middle, along)| {
            let along = along.with_y(0.0).normalize();
            let (before, after) = ((a - middle).dot(along), (b - middle).dot(along));
            let aside = (b - middle).dot(along.cross(DVec3::Y)).abs();
            before < 0.0 && after >= 0.0 && aside < *landing.wire_length / 2.0 && (CATCH[0]..CATCH[1]).contains(&(b.y - middle.y))
        })
    }

    /// Distance of a place from the surface as seen from above, which is 0 over it.
    fn aside(&self, p: DVec3) -> f64 {
        self.spec.aside(self.flat(p.x, p.z))
    }

    /// Velocity of a place that moves with the ship.
    pub fn velocity_at(&self, p: DVec3) -> DVec3 {
        self.velocity + DVec3::Y.cross((p - self.center).with_y(0.0)) * self.turn
    }

    /// Whether a place lies inside of the hull below the surface or in a structure on it.
    fn is_solid(&self, p: DVec3) -> bool {
        let q = self.local(p);
        (q.y < self.spec.profile(q.z).0 && self.spec.covers(DVec2::new(q.x, q.z))) || self.is_structure(p)
    }

    /// Whether a place lies in a structure on the surface.
    fn is_structure(&self, p: DVec3) -> bool {
        let q = self.local(p);
        self.spec.obstacles.iter().any(|o| q.y < *o.top && o.covers(DVec2::new(q.x, q.z), 0.0))
    }

    /// Whether the lowest point of something that falls has reached the surface.
    pub(crate) fn is_touched(&self, p: DVec3) -> bool {
        let q = self.local(p);
        self.spec.covers(DVec2::new(q.x, q.z)) && (-2.0 * SUNK..0.5).contains(&(q.y - self.spec.profile(q.z).0))
    }

    /// Height of what stands within a distance of a place, or `None` beyond the deck.
    pub(crate) fn roof(&self, x: f64, z: f64, room: f64) -> Option<f64> {
        let flat = self.flat(x, z);
        let structures = self.spec.obstacles.iter().filter(|o| o.covers(flat, room)).map(|o| *o.top);
        let surface = self.spec.covers(flat).then(|| self.spec.profile(flat.y).0);
        structures.chain(surface).reduce(f64::max).map(|top| self.origin.y + top)
    }

    /// Share from 0 to 1 with which the motion of the ship guides the flight at a place.
    fn closeness(&self, p: DVec3) -> f64 {
        let beside = ((p - self.center).with_y(0.0).length() - self.reach).max(0.0);
        let above = (p.y - self.height(p.x, p.z) - ABOVE / 2.0).max(0.0);
        smooth(1.0 - beside / BESIDE) * smooth(1.0 - above / (ABOVE / 2.0))
    }
}

/// Ground below an aircraft: the land and the sea, and the deck of a ship near by.
#[derive(Clone, Copy)]
pub struct Floor<'a> {
    terrain: &'a Terrain,
    deck: Option<Deck<'a>>,
    /// The aircraft is above the surface of the deck and not beside the hull.
    above: bool,
}

impl<'a> From<&'a Terrain> for Floor<'a> {
    fn from(terrain: &'a Terrain) -> Floor<'a> {
        Floor { terrain, deck: None, above: false }
    }
}

impl<'a> Floor<'a> {
    /// The ground for something whose lowest point is at a place, with the deck that lies below it or whose edge is nearest. What is tied to a ship gets the deck of that ship, wherever others are.
    pub(crate) fn below(terrain: &'a Terrain, decks: &[Deck<'a>], p: DVec3, tied: Option<UnitId>) -> Floor<'a> {
        let own = tied.and_then(|ship| decks.iter().find(|d| d.ship == ship));
        let near = || decks.iter().filter(|d| (d.center - p).with_y(0.0).length() < d.reach + BESIDE);
        let deck = own.or_else(|| near().min_by(|a, b| a.aside(p).total_cmp(&b.aside(p)))).copied();
        Floor { terrain, deck, above: deck.is_some_and(|d| p.y > d.height(p.x, p.z) - SUNK) }
    }

    fn deck_height(&self, x: f64, z: f64) -> Option<f64> {
        self.deck.filter(|d| self.above && d.spec.covers(d.flat(x, z))).map(|d| d.height(x, z))
    }

    /// Height of the ground, which is negative on the sea bed.
    pub fn ground(&self, x: f64, z: f64) -> f64 {
        self.deck_height(x, z).unwrap_or_else(|| self.terrain.ground(x, z))
    }

    /// Height of the ground or the water.
    pub fn surface(&self, x: f64, z: f64) -> f64 {
        self.deck_height(x, z).unwrap_or_else(|| self.terrain.surface(x, z))
    }

    /// Direction at right angles to the ground.
    pub fn normal(&self, x: f64, z: f64) -> DVec3 {
        let deck = self.deck.filter(|_| self.deck_height(x, z).is_some());
        deck.map_or_else(|| self.terrain.normal(x, z), |d| d.normal(x, z))
    }

    /// Velocity of the ground at a place.
    pub fn velocity(&self, p: DVec3) -> DVec3 {
        self.deck_below(p).map_or(DVec3::ZERO, |d| d.velocity_at(p))
    }

    /// Whether a point is inside of a ship or a structure on its deck, apart from the surface on which something stands.
    pub(crate) fn blocks(&self, p: DVec3) -> bool {
        self.deck.is_some_and(|d| if self.above { d.is_structure(p) } else { d.is_solid(p) })
    }

    /// Whether a ship with a deck is near.
    pub(crate) fn is_near_deck(&self) -> bool {
        self.deck.is_some()
    }

    /// The deck of a ship with wires, if it is near and below.
    pub(crate) fn wires(&self) -> Option<Deck<'a>> {
        self.deck.filter(|d| self.above && d.landing().is_some())
    }

    /// Whether a point is below the ground or the water, or inside of a ship.
    pub fn hides(&self, p: DVec3) -> bool {
        let land = p.y < self.terrain.ceiling(p.x, p.z).max(0.0) && p.y < self.terrain.surface(p.x, p.z);
        land || self.deck.is_some_and(|d| d.is_solid(p))
    }

    /// Velocity relative to which the flight assistance works at a place.
    pub fn frame(&self, p: DVec3) -> DVec3 {
        self.deck.map_or(DVec3::ZERO, |d| d.velocity_at(p) * d.closeness(p))
    }

    /// The deck below a place.
    pub fn deck_below(&self, p: DVec3) -> Option<Deck<'a>> {
        self.deck.filter(|_| self.deck_height(p.x, p.z).is_some())
    }

    /// The deck of a ship, if it is near.
    pub(crate) fn deck_of(&self, ship: UnitId) -> Option<Deck<'a>> {
        self.deck.filter(|d| d.ship == ship)
    }
}

impl World {
    /// Decks of all ships that float.
    pub(crate) fn decks(&self) -> Vec<Deck<'_>> {
        self.units.iter().filter_map(Deck::of).collect()
    }

    /// Ground below something in the air whose lowest point is at a place.
    pub fn floor(&self, p: DVec3) -> Floor<'_> {
        Floor::below(&self.terrain, &self.decks(), p, None)
    }

    /// How a unit is tied in a mission that lets it start at a place on the deck of a ship.
    pub(crate) fn start_on_deck(&self, kind: &Kind, berth: &Berth) -> Result<Lashing> {
        let ship = self.find(&berth.ship).with_context(|| format!("the ship \"{}\" is not in the world", berth.ship))?;
        let deck = Deck::of(ship).with_context(|| format!("\"{}\" has no deck", berth.ship))?;
        let wanted = deck.berth(kind, &berth.place).with_context(|| format!("\"{}\" has no place \"{}\" for this unit", berth.ship, berth.place))?;
        // At the beginning the mission alone decides, and later another one may stand there.
        if self.time() == 0.0 {
            return Ok(wanted);
        }
        let taken = self.taken(&deck, UnitId(u32::MAX));
        let free = |l: &Lashing| !taken.iter().any(|t| footprint(kind, l).touch(t).is_some());
        let others = if kind.helicopter.is_some() { &deck.spec.mounts } else { &deck.spec.parking };
        Ok(if free(&wanted) { wanted } else { others.iter().filter_map(|name| deck.berth(kind, name)).find(free).unwrap_or(wanted) })
    }

    /// Ties aircraft and helicopters from the deck of a ship to the same places on that of another one of the same kind, where the crew goes on with them.
    pub(crate) fn tie_over(&mut self, from: UnitId, to: UnitId) {
        let Some(deck) = self.get(to).and_then(Deck::of) else { return };
        let over = |l: Lashing| Lashing { ship: to, ..l };
        let standing = self.units.iter().filter(|u| u.alive()).filter_map(|u| Some((u.id, over(u.lashed().filter(|l| l.ship == from)?))));
        let poses: Vec<_> = standing.map(|(id, lash)| (id, lash, deck.pose(&lash))).collect();
        for (id, lash, pose) in poses {
            let unit = self.get_mut(id).unwrap();
            (unit.position, unit.attitude, unit.velocity) = pose;
            match &mut unit.motion {
                MotionState::Aircraft(s) => {
                    (s.position, s.attitude, s.velocity) = pose;
                    s.tied = s.tied.map(|t| Tied { lash, act: if let Act::Tow { to } = t.act { Act::Tow { to: over(to) } } else { t.act }, ..t });
                }
                MotionState::Helicopter(s) => {
                    (s.position, s.attitude, s.velocity) = pose;
                    s.lashed = Some(lash);
                }
                _ => {}
            }
        }
    }

    /// Whether the deck of a ship can be used.
    pub(crate) fn deck_works(&self, ship: &Unit) -> bool {
        ship.alive() && ship.kind.equipment.iter().zip(&ship.equipment).any(|(e, state)| matches!(e.spec, Component::Deck(_)) && state.working)
    }

    /// Boxes on the deck of a ship, in the coordinates of its model, that units take or are on their way to, apart from one unit. Wrecks count as well.
    pub(crate) fn taken(&self, deck: &Deck, id: UnitId) -> Vec<Block> {
        let others = self.units.iter().filter(|u| u.id != id && matches!(u.motion, MotionState::Aircraft(_) | MotionState::Helicopter(_)));
        let all = others.flat_map(|u| {
            let goal = u.heads_for().filter(|(to, _)| *to == deck.ship && u.alive()).and_then(|(_, name)| deck.berth(&u.kind, name));
            let towed = u.flight().and_then(|s| s.tied).and_then(|t| if let Act::Tow { to } = t.act { Some(to) } else { None });
            let tied = u.lashed().filter(|l| l.ship == deck.ship);
            [goal, towed.filter(|l| l.ship == deck.ship), tied].into_iter().flatten().map(|l| footprint(&u.kind, &l))
        });
        all.collect()
    }

    /// First free place on the deck of a ship with room for the rotor of a helicopter. Those that others are on their way to are not free.
    pub(crate) fn free_berth(&self, ship: &Unit, id: UnitId) -> Option<String> {
        let (deck, kind) = (Deck::of(ship)?, &self.get(id)?.kind);
        let craft = kind.helicopter.as_ref()?;
        let taken = self.taken(&deck, id);
        let suits = |name: &&String| {
            let free = |l: Lashing| !taken.iter().any(|t| footprint(kind, &l).touch(t).is_some());
            deck.berth(kind, name).is_some_and(free) && deck.mount(name).is_some_and(|(at, nose)| has_room(deck.spec, craft, at, nose))
        };
        deck.spec.mounts.iter().filter(|_| self.deck_works(ship)).find(suits).cloned()
    }

    /// Nearest ship of a side within a distance that has a free place on its deck, with that place.
    pub(crate) fn deck_near(&self, side: Option<SideId>, id: UnitId, from: DVec3, within: f64) -> Option<(UnitId, String)> {
        let near = |u: &&Unit| u.side == side && u.position.distance(from) < within;
        let mut own: Vec<(f64, &Unit)> = self.units.iter().filter(near).filter_map(|u| Some((Deck::of(u)?.aside(from), u))).collect();
        own.sort_by(|a, b| a.0.total_cmp(&b.0));
        own.into_iter().find_map(|(_, ship)| Some((ship.id, self.free_berth(ship, id)?)))
    }
}

/// Whether a deck has room for a helicopter whose center stands over a mount.
pub(crate) fn has_room(deck: &Spec, craft: &Helicopter, at: DVec3, nose: DVec3) -> bool {
    let turn = facing(nose.with_y(0.0));
    let place = |p: DVec3| at + turn * (p - craft.spec.center).with_y(0.0);
    deck.has_room(place(craft.spec.rotor.at), *craft.spec.rotor.radius, craft.spec.contacts.iter().map(|c| place(*c)))
}

/// Box that a unit takes where it is tied. The disc of a rotor counts as a square.
fn footprint(kind: &Kind, l: &Lashing) -> Block {
    let nose = heading(l.turn * DVec3::NEG_Z);
    match &kind.helicopter {
        Some(craft) => {
            let half = DISC * *craft.spec.rotor.radius;
            let mast = l.at + l.turn * (craft.spec.rotor.at - craft.spec.center).with_y(0.0);
            Block::new(&Hull { low: DVec3::new(-half, -TALL, -half), high: DVec3::new(half, TALL, half) }, mast, nose)
        }
        None => Block::new(&kind.hull, l.at, nose),
    }
}

impl Deck<'_> {
    /// How a unit is tied at a place of the deck: helicopters with their center over the mount, and aircraft with wings with the front wheel on a start or the nose at a parking place.
    pub(crate) fn berth(&self, kind: &Kind, name: &str) -> Option<Lashing> {
        let (mount, nose) = self.mount(name)?;
        let turn = facing(nose.with_y(0.0));
        let arm = match (&kind.helicopter, &kind.aircraft) {
            (Some(craft), _) => DVec3::Y * craft.stature(1.0),
            (_, Some(craft)) if self.spec.starts.contains_key(name) => turn * (craft.spec.center - front_wheel(craft).with_y(0.0)),
            (_, Some(craft)) => turn * craft.spec.center,
            _ => return None,
        };
        Some(Lashing { ship: self.ship, at: mount + arm, turn })
    }

    /// Box above the surface that an aircraft needs free for a landing, in the coordinates of the model.
    pub(crate) fn landing_lane(&self, craft: &Aircraft) -> Option<Block> {
        let landing = self.landing()?;
        let (from, along) = self.mount(&landing.from)?;
        Some(lane(from, from + along.with_y(0.0).normalize() * *landing.length, *craft.spec.wing.span / 2.0))
    }
}

/// Box along a line on a deck with room for wings on both sides.
fn lane(from: DVec3, to: DVec3, half: f64) -> Block {
    let (way, side) = ((to - from).with_y(0.0), half + BESIDE_WINGS);
    let hull = Hull { low: DVec3::new(-side, -TALL, -way.length() / 2.0), high: DVec3::new(side, 2.0 * TALL, way.length() / 2.0) };
    Block::new(&hull, (from + to) / 2.0, heading(way))
}

/// Place of the wheel that a catapult pulls.
fn front_wheel(craft: &Aircraft) -> DVec3 {
    craft.spec.legs.iter().map(|l| l.at).min_by(|a, b| a.z.total_cmp(&b.z)).unwrap_or(craft.spec.center)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::STEP;
    use crate::kind::Kinds;
    use kazakiri_data::Mission;

    #[test]
    fn what_stands_on_a_deck_goes_back_with_the_ship() {
        let mission = "name = 'Test'\nmap = 'test:sea'\nplayer = 'heron'\n[sides.blue]\nname = 'Blue'\ncolor = '#0000ff'\n[units.carrier]\nunit = 'std:carrier'\nside = 'blue'\nstart = { at = [0, 0], speed = '28kt' }\norders = { route = 'way' }\n[routes.way]\npoints = [[0, 60000]]\nspeed = '28kt'\n[routes.out]\npoints = [[0, 90000]]\nspeed = '180m/s'\naltitude = '1km'\n";
        let stand = |name: &str, kind: &str, place: &str| format!("[units.{name}]\nunit = 'std:{kind}'\nside = 'blue'\nstart = {{ deck = {{ ship = 'carrier', place = '{place}' }} }}\n");
        let text = [mission.into(), stand("heron", "helicopter", "pad_1"), stand("parked", "interceptor", "park_12"), stand("listed", "interceptor", "park_9"), stand("towed", "interceptor", "park_14"), "orders = { route = 'out' }\n".into()].concat();
        let mut library = kazakiri_testing::library();
        library.maps.insert("test:sea".into(), kazakiri_testing::entry("name = 'Sea'\nsize = '200km'"));
        library.missions.insert("test:deck".into(), kazakiri_testing::entry::<Mission>(&text));
        let mut w = World::new(&library, &Kinds::new(&library).unwrap(), &"test:deck".into(), 1).unwrap();
        let run = |w: &mut World, seconds: f64| (0..(seconds / STEP) as usize).for_each(|_| w.step(&[]));
        let find = |w: &World, name: &str| w.find(name).unwrap().id;
        let (ship, listed) = (find(&w, "carrier"), find(&w, "listed"));
        let others = ["heron", "parked", "towed"].map(|n| find(&w, n));
        let place = |w: &World, id: UnitId| {
            let u = w.get(id).unwrap();
            assert!(u.alive() && u.crash().is_none() && u.lashed().is_some_and(|l| l.ship == find(w, "carrier")), "{} is on its own", u.name);
            Deck::of(w.find("carrier").unwrap()).unwrap().local(u.position)
        };
        let act = |w: &World| w.get(others[2]).unwrap().flight().unwrap().tied.unwrap().act;

        // The crew is towing one of them when the ship goes back.
        while !matches!(act(&w), Act::Tow { .. }) {
            run(&mut w, 1.0);
            assert!(w.time() < 60.0, "nobody tows it");
        }
        run(&mut w, 1.0);
        let gone = w.get(ship).unwrap().position.z;
        let before = others.map(|id| place(&w, id));
        w.restart(&["carrier".into(), "listed".into()]);
        assert!(find(&w, "carrier") != ship && find(&w, "listed") != listed && w.find("carrier").unwrap().position.z > gone + 50.0);
        let after = others.map(|id| place(&w, id));
        // During a step the ship moves after what stands on it.
        assert!(before.iter().zip(after).all(|(a, b)| a.distance(b) < 0.2), "from {before:.1?} to {after:.1?}");
        // The new crew brings it to a start and launches it.
        let flies = |w: &World| w.get(others[2]).is_some_and(|u| u.alive() && u.flies());
        while !flies(&w) {
            run(&mut w, 1.0);
            assert!(w.time() < 200.0, "nobody launches it");
        }
        run(&mut w, 20.0);
        assert!(flies(&w));
        let still = [others[0], others[1], find(&w, "listed")].map(|id| place(&w, id));
        assert!(still[0].distance(before[0]) < 0.5 && still[1].distance(before[1]) < 0.5, "{still:.1?}");
    }

    #[test]
    fn nothing_that_stands_on_a_carrier_blocks_the_landing_area() {
        let library = kazakiri_testing::library();
        let kinds = Kinds::new(&library).unwrap();
        let mut w = World::new(&library, &kinds, &"std:training".into(), 1).unwrap();
        for (i, ship) in ["std:carrier", "std:red_carrier"].into_iter().enumerate() {
            let id = w.insert(&ship.into(), None, DVec3::new(9000.0 * i as f64, 0.0, 0.0), DVec3::ZERO).unwrap();
            let deck = Deck::of(w.get(id).unwrap()).unwrap();
            let lane = deck.landing_lane(kinds.get(&"std:interceptor".into()).unwrap().aircraft.as_ref().unwrap()).unwrap();
            for (kind, places) in [("std:helicopter", &deck.spec.mounts), ("std:red_helicopter", &deck.spec.mounts), ("std:interceptor", &deck.spec.parking)] {
                let kind = kinds.get(&kind.into()).unwrap();
                for name in places {
                    let berth = deck.berth(kind, name).unwrap();
                    assert!(footprint(kind, &berth).touch(&lane).is_none(), "{} on {name} of {ship}", kind.id);
                    let craft = kind.helicopter.as_ref();
                    let (mount, nose) = deck.mount(name).unwrap();
                    assert!(craft.is_none_or(|c| has_room(deck.spec, c, mount, nose)), "the rotor of {} on {name} of {ship}", kind.id);
                    let at = DVec2::new(berth.at.x, berth.at.z);
                    assert!(craft.is_none() || !deck.spec.obstacles.iter().any(|o| o.covers(at, kind.hull.high.z)), "the tail of {} turns on {name} of {ship}", kind.id);
                }
            }
        }
    }
}
