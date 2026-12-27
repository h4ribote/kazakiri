//! Decks of ships as moving ground for helicopters: where they are, how they move, and what stands on them.

use crate::kind::Kind;
use crate::rotor::State;
use crate::unit::{MotionState, SideId, Unit, UnitId};
use crate::world::World;
use anyhow::{Context, Result};
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::mission::Berth;
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::Deck as Spec;
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::smooth;

/// Distance from a ship and height above its deck at which the flight assistance ceases to follow its motion. Up to half of that height it follows completely.
const BESIDE: f64 = 120.0;
const ABOVE: f64 = 60.0;
/// Depth below the surface down to which something still counts as standing on it.
const SUNK: f64 = 2.0;
/// Room beyond the rotor between helicopters on a deck.
const ROOM: f64 = 3.0;

/// Deck of a ship at one moment.
#[derive(Clone, Copy)]
pub struct Deck<'a> {
    pub ship: UnitId,
    spec: &'a Spec,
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

/// Place on a deck to which a helicopter is tied, in the coordinates of the model of the ship.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lashing {
    pub ship: UnitId,
    pub at: DVec3,
    /// Direction of the nose.
    pub nose: DVec3,
}

impl<'a> Deck<'a> {
    /// The deck of a ship that floats.
    pub(crate) fn of(unit: &'a Unit) -> Option<Deck<'a>> {
        let MotionState::Ship(state) = &unit.motion else { return None };
        let spec = unit.kind.def.deck().filter(|_| unit.alive())?;
        let middle = DVec2::new(unit.kind.center.x, unit.kind.center.z);
        let reach = spec.outline.iter().map(|c| DVec2::from(*c).distance(middle)).fold(0.0, f64::max);
        Some(Deck { ship: unit.id, spec, origin: unit.position - unit.attitude * unit.kind.center, attitude: unit.attitude, center: unit.position, velocity: unit.velocity, turn: -state.turning(), reach })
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

    /// Direction in the model of one in the world.
    pub fn along_model(&self, direction: DVec3) -> DVec3 {
        self.attitude.inverse() * direction
    }

    /// Height of the plane of the surface at a place, also beyond its edge.
    pub fn height(&self, x: f64, z: f64) -> f64 {
        let (n, on) = (self.along(DVec3::Y), self.world(DVec3::Y * *self.spec.height));
        on.y - (n.x * (x - on.x) + n.z * (z - on.z)) / n.y
    }

    /// Place in the model below or above a place in the world, on the surface.
    fn flat(&self, x: f64, z: f64) -> DVec2 {
        let p = self.local(DVec3::new(x, self.height(x, z), z));
        DVec2::new(p.x, p.z)
    }

    /// Velocity of a place that moves with the ship.
    pub fn velocity_at(&self, p: DVec3) -> DVec3 {
        self.velocity + DVec3::Y.cross((p - self.center).with_y(0.0)) * self.turn
    }

    /// Whether a place lies inside of the hull below the surface or in a structure on it.
    fn is_solid(&self, p: DVec3) -> bool {
        let q = self.local(p);
        let flat = DVec2::new(q.x, q.z);
        (q.y < *self.spec.height && self.spec.covers(flat)) || self.spec.obstacles.iter().any(|o| q.y < *o.top && o.covers(flat, 0.0))
    }

    /// Height of what stands within a distance of a place, or `None` beyond the deck.
    pub(crate) fn roof(&self, x: f64, z: f64, room: f64) -> Option<f64> {
        let flat = self.flat(x, z);
        let structures = self.spec.obstacles.iter().filter(|o| o.covers(flat, room)).map(|o| *o.top);
        let surface = self.spec.covers(flat).then_some(*self.spec.height);
        structures.chain(surface).reduce(f64::max).map(|top| self.origin.y + top)
    }

    /// Share from 0 to 1 with which the motion of the ship guides the flight at a place.
    fn closeness(&self, p: DVec3) -> f64 {
        let beside = ((p - self.center).with_y(0.0).length() - self.reach).max(0.0);
        let above = (p.y - self.height(p.x, p.z) - ABOVE / 2.0).max(0.0);
        smooth(1.0 - beside / BESIDE) * smooth(1.0 - above / (ABOVE / 2.0))
    }
}

/// Ground below a helicopter: the land and the sea, and the deck of a ship near by.
#[derive(Clone, Copy)]
pub struct Floor<'a> {
    terrain: &'a Terrain,
    deck: Option<Deck<'a>>,
    /// The helicopter is above the surface of the deck and not beside the hull.
    above: bool,
}

impl<'a> From<&'a Terrain> for Floor<'a> {
    fn from(terrain: &'a Terrain) -> Floor<'a> {
        Floor { terrain, deck: None, above: false }
    }
}

impl<'a> Floor<'a> {
    /// The ground for something whose lowest point is at a place.
    pub(crate) fn below(terrain: &'a Terrain, decks: &[Deck<'a>], p: DVec3) -> Floor<'a> {
        let near = decks.iter().filter(|d| (d.center - p).with_y(0.0).length() < d.reach + BESIDE);
        let deck = near.min_by(|a, b| a.center.distance(p).total_cmp(&b.center.distance(p))).copied();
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
        deck.map_or_else(|| self.terrain.normal(x, z), |d| d.along(DVec3::Y))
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
        Floor::below(&self.terrain, &self.decks(), p)
    }

    /// Place on the deck of a ship by the name of its mount, with the direction of the nose of a helicopter that stands there, in the coordinates of the model.
    pub(crate) fn place_on_deck(&self, ship: &Unit, name: &str) -> Option<(DVec3, DVec3)> {
        let mount = ship.kind.model.as_ref()?.mounts.get(name)?;
        Some((mount.at, mount.direction.normalize()))
    }

    /// A helicopter that stands with its engines off at a place on the deck of a ship.
    pub(crate) fn stand_on_deck(&self, kind: &Kind, berth: &Berth) -> Result<State> {
        let ship = self.find(&berth.ship).with_context(|| format!("the ship \"{}\" is not in the world", berth.ship))?;
        let deck = Deck::of(ship).with_context(|| format!("\"{}\" has no deck", berth.ship))?;
        let (at, nose) = self.place_on_deck(ship, &berth.place).with_context(|| format!("\"{}\" has no place \"{}\"", berth.ship, berth.place))?;
        let craft = kind.helicopter.as_ref().context("only helicopters start on a deck")?;
        Ok(State::on_deck(craft, &deck, at, nose))
    }

    /// First free place on the deck of a ship with room for the rotor of a helicopter. Those that others are on their way to are not free.
    pub(crate) fn free_berth(&self, ship: &Unit, id: UnitId, rotor: f64) -> Option<String> {
        let deck = Deck::of(ship)?;
        let works = ship.kind.equipment.iter().zip(&ship.equipment).any(|(e, state)| matches!(e.spec, Component::Deck(_)) && state.working);
        let others = self.units.iter().filter(|u| u.alive() && u.id != id && u.hover().is_some());
        let taken: Vec<DVec3> = others
            .filter_map(|u| match u.heads_for() {
                Some((to, name)) if to == ship.id => self.place_on_deck(ship, name).map(|b| b.0),
                _ => u.hover().and_then(|s| s.lashed).filter(|l| l.ship == ship.id).map(|l| l.at),
            })
            .collect();
        let free = |at: DVec3| taken.iter().all(|t| (*t - at).with_y(0.0).length() > 2.0 * rotor + ROOM);
        deck.spec.mounts.iter().filter(|_| works).find(|name| self.place_on_deck(ship, name).is_some_and(|(at, _)| free(at) && deck.spec.has_room(at, rotor))).cloned()
    }

    /// Nearest ship of a side within a distance that has a free place on its deck, with that place.
    pub(crate) fn deck_near(&self, side: Option<SideId>, id: UnitId, from: DVec3, rotor: f64, within: f64) -> Option<(UnitId, String)> {
        let mut own: Vec<(f64, &Unit)> = self.units.iter().filter(|u| u.side == side && Deck::of(u).is_some()).map(|u| (u.position.distance(from), u)).filter(|(way, _)| *way < within).collect();
        own.sort_by(|a, b| a.0.total_cmp(&b.0));
        own.into_iter().find_map(|(_, ship)| Some((ship.id, self.free_berth(ship, id, rotor)?)))
    }
}
