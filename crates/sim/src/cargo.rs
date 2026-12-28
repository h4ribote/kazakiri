//! Units inside of other ones. A carried unit is not among the units of the world, so that nothing sees, hits or steers it, and keeps its state until it is set down again.

use crate::event::{Drive, Event, Refusal};
use crate::kind::{Kind, Place};
use crate::pilot::Orders;
use crate::sensors::Senses;
use crate::ship::beach::Stage;
use crate::ship::heading;
use crate::unit::{MotionState, Unit, UnitId};
use crate::vehicle::block::{Block, flat};
use crate::vehicle::{VehicleState, slope, standing};
use crate::world::{STEPS_PER_TICK, TICK, World};
use glam::{DQuat, DVec2, DVec3};
use kazakiri_data::unit::component::Hold;
use kazakiri_data::unit::{Component, Motion};
use kazakiri_terrain::Terrain;

/// Highest speed at which units pass from one to the other, and at which doors stay open.
const STILL: f64 = 0.5;
const ROLLING: f64 = 1.5;
/// Largest distance of the hull of a unit from an exit through which it is loaded.
pub const NEAR: f64 = 30.0;
/// Distance between two units below which a human is told why one cannot carry the other.
const AROUND: f64 = 150.0;
/// Largest height above the ground of an aircraft that loads or unloads.
const HOVERING: f64 = 2.0;
/// Largest distance between the exits of two carriers that hand units over, and the time for it.
const ALONGSIDE: f64 = 8.0;
const ACROSS: f64 = 20.0;
/// Distance between two places before an exit that are looked at, and the free space around a unit there.
const ASIDE: f64 = 1.0;
const ROOM: f64 = 0.3;
/// Steepest ground on which units without wheels or tracks are set down.
const LEVEL: f64 = 0.35;
/// Ticks between two attempts of automatic crews.
const ATTEMPTS: u64 = 20;

/// A carried unit and the hold that it is in, given by its index among the components of the carrier.
pub struct Cargo {
    pub hold: usize,
    pub unit: Unit,
}

/// Loading or unloading of one unit that is under way.
#[derive(Clone, Copy, Debug)]
pub struct Transfer {
    /// Index of the hold among the components of the carrier.
    pub hold: usize,
    pub unit: UnitId,
    /// The unit comes in, instead of leaving.
    pub loads: bool,
    /// Time that is left after the doors are open, and the whole time.
    left: f64,
    whole: f64,
}

impl Transfer {
    /// Share that is done.
    pub fn share(&self) -> f64 {
        1.0 - self.left / self.whole
    }
}

fn hold(unit: &Unit, i: usize) -> &Hold {
    let Component::Hold(hold) = &unit.kind.equipment[i].spec else { panic!("the component {i} is no hold") };
    hold
}

/// Ends of the ramps of a hold with the directions in which units leave.
fn exits(carrier: &Unit, i: usize) -> impl Iterator<Item = (DVec2, DVec2)> {
    let ramp = *hold(carrier, i).ramp;
    (0..carrier.kind.equipment[i].mounts.len()).map(move |m| end(carrier.mount(i, m), ramp, carrier.position, carrier.attitude))
}

/// The same for a carrier of a kind that lies somewhere with its hold.
pub(crate) fn exits_at(kind: &Kind, i: usize, hold: &Hold, position: DVec3, attitude: DQuat) -> impl Iterator<Item = (DVec2, DVec2)> {
    let ramp = *hold.ramp;
    kind.equipment[i].mounts.iter().map(move |mount| end(mount, ramp, position, attitude))
}

fn end(mount: &Place, ramp: f64, position: DVec3, attitude: DQuat) -> (DVec2, DVec2) {
    let out = flat(attitude * mount.direction).normalize_or(flat(attitude * DVec3::NEG_Z).normalize_or(DVec2::NEG_Y));
    (flat(position + attitude * mount.at) + out * ramp, out)
}

/// What stands in a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Space {
    Free,
    /// Another unit, which others can pass.
    Taken,
    /// A thing of the map.
    Closed,
}

/// First free place before an exit on which a unit of a kind can stand, with its attitude there. Nobody gets past a thing of the map.
pub(crate) fn spot(terrain: &Terrain, hold: &Hold, (end, out): (DVec2, DVec2), kind: &Kind, space: &dyn Fn(&Block) -> Space) -> Option<(DVec3, DQuat)> {
    let half = kind.hull.high.z.max(-kind.hull.low.z);
    let turned = heading(DVec3::new(out.x, 0.0, out.y));
    let steps = ((*hold.reach - half) / ASIDE).max(0.0) as usize;
    let body = |at: DVec2, height: f64| Block::new(&kind.hull, DVec3::new(at.x, height, at.y), turned).grown(ROOM / 2.0);
    let ways = (0..=steps).map(|i| end + out * (half + ROOM + i as f64 * ASIDE));
    let mut open = ways.take_while(|at| space(&body(*at, terrain.surface(at.x, at.y) + kind.center.y)) != Space::Closed);
    open.find_map(|at| {
        let depth = -terrain.ground(at.x, at.y);
        let (firm, position, attitude) = match &kind.def.motion {
            Motion::Vehicle(spec) => {
                let (position, attitude) = standing(terrain, kind, at.x, at.y, turned)?;
                let afloat = spec.swims.is_some_and(|s| depth > *s.draft);
                let drives = (spec.swims.is_some() || depth < *spec.ford) && slope(terrain, *spec.length, at.x, at.y) < *spec.climb;
                (afloat || drives, position, attitude)
            }
            _ => (depth < 0.0 && slope(terrain, half, at.x, at.y) < LEVEL, DVec3::new(at.x, -depth, at.y), DQuat::from_rotation_y(-turned)),
        };
        (firm && space(&body(at, position.y)) == Space::Free).then_some((position, attitude))
    })
}

/// Whether a component is a hold whose doors stay closed because the unit moves.
pub(crate) fn is_shut_by_way(unit: &Unit, i: usize) -> bool {
    matches!(&unit.kind.equipment[i].spec, Component::Hold(h) if h.setup.is_some()) && unit.velocity.length() > ROLLING
}

/// Intact holds of a unit.
fn holds(unit: &Unit) -> impl Iterator<Item = usize> {
    unit.kind.def.holds().map(|(i, ..)| i).filter(|i| unit.equipment[*i].working)
}

impl World {
    /// Unit that carries another one.
    pub fn carrier_of(&self, id: UnitId) -> Option<&Unit> {
        self.units.iter().find(|u| u.cargo.iter().any(|c| c.unit.id == id))
    }

    /// Unit that is inside of another one.
    pub fn carried(&self, id: UnitId) -> Option<&Unit> {
        self.units.iter().flat_map(|u| &u.cargo).find(|c| c.unit.id == id).map(|c| &c.unit)
    }

    /// Unit in the world or inside of another one.
    pub(crate) fn anywhere(&mut self, id: UnitId) -> Option<&mut Unit> {
        match self.units.binary_search_by_key(&id, |u| u.id) {
            Ok(i) => Some(&mut self.units[i]),
            Err(_) => self.units.iter_mut().flat_map(|u| &mut u.cargo).find(|c| c.unit.id == id).map(|c| &mut c.unit),
        }
    }

    /// Whether a unit is near enough to the ground and moves slowly enough for others to pass, or why not.
    fn rests(&self, unit: &Unit) -> Result<(), Refusal> {
        let height = || unit.position.y - unit.kind.center.y - self.terrain.surface(unit.position.x, unit.position.z);
        if unit.flies() && height() > HOVERING {
            return Err(Refusal::TooHigh);
        }
        if unit.velocity.length() < STILL { Ok(()) } else { Err(Refusal::Moving) }
    }

    /// Hold in which a unit finds room beside what is there already.
    pub(crate) fn stowage(&self, carrier: &Unit, unit: &Unit) -> Option<usize> {
        let parcel = unit.kind.def.parcel()?;
        let inside = |i: usize| carrier.cargo.iter().filter(move |c| c.hold == i).filter_map(|c| c.unit.kind.def.parcel());
        holds(carrier).find(|i| hold(carrier, *i).takes(inside(*i).chain([parcel])))
    }

    /// Whether a unit takes part in a loading or unloading, as the carrier or as the one that passes.
    fn is_passing(&self, id: UnitId) -> bool {
        self.units.iter().any(|u| u.transfer.is_some_and(|t| u.id == id || t.unit == id))
    }

    /// Hold into which a carrier could load a unit now, or the reason why it cannot.
    pub fn can_load(&self, carrier: UnitId, unit: UnitId) -> Result<usize, Refusal> {
        let carrier = self.get(carrier).filter(|c| c.alive() && c.kind.def.holds().next().is_some()).ok_or(Refusal::Unknown)?;
        let (other, passenger) = match self.get(unit) {
            Some(passenger) => (None, passenger),
            None => (Some(self.carrier_of(unit).ok_or(Refusal::Unknown)?), self.carried(unit).ok_or(Refusal::Unknown)?),
        };
        // The player goes along, and needs a seat in the carrier.
        let left_behind = unit == self.player() && !self.seats().contains(&carrier.id);
        if !passenger.alive() || passenger.side != carrier.side || unit == carrier.id || other.is_some_and(|o| o.id == carrier.id) || left_behind {
            return Err(Refusal::Unknown);
        }
        if holds(carrier).next().is_none() {
            return Err(Refusal::Broken);
        }
        let place = self.stowage(carrier, passenger).filter(|_| passenger.cargo.is_empty()).ok_or(Refusal::NoRoom)?;
        let ways: Vec<DVec2> = exits(carrier, place).map(|(at, _)| at).collect();
        let near = match other {
            None => ways.iter().any(|at| passenger.distance(DVec3::new(at.x, passenger.position.y, at.y)) < NEAR),
            Some(other) => holds(other).flat_map(|i| exits(other, i)).any(|(from, _)| ways.iter().any(|at| at.distance(from) < ALONGSIDE)),
        };
        if !near {
            return Err(Refusal::TooFar);
        }
        if !passenger.is_packed() || self.is_passing(carrier.id) || self.is_passing(unit) {
            return Err(Refusal::NotReady);
        }
        self.rests(carrier).and_then(|_| self.rests(other.unwrap_or(passenger))).map(|_| place)
    }

    /// Unit around a carrier, or in another carrier beside it, that it would load next: the nearest that can come in now, or else the nearest of all, which shows why none can.
    pub fn next_passenger(&self, carrier: UnitId) -> Option<(UnitId, Result<usize, Refusal>)> {
        let own = self.get(carrier)?;
        let around = |u: &&Unit| u.id != carrier && u.alive() && u.side == own.side && u.position.distance(own.position) < AROUND;
        let outside = self.units.iter().filter(around).filter(|u| u.kind.def.parcel().is_some()).map(|u| (u.id, u.position));
        let inside = self.units.iter().filter(around).flat_map(|u| u.cargo.iter().map(|c| (c.unit.id, u.position)));
        let mut all: Vec<_> = outside.chain(inside).map(|(id, at)| (id, at.distance(own.position), self.can_load(carrier, id))).collect();
        all.sort_by(|a, b| b.2.is_ok().cmp(&a.2.is_ok()).then(a.1.total_cmp(&b.1)));
        all.first().map(|(id, _, result)| (*id, *result))
    }

    /// Nearest carrier that could take a unit in now.
    pub fn next_carrier(&self, unit: UnitId) -> Option<UnitId> {
        let own = self.get(unit)?;
        let able = self.units.iter().filter(|u| u.position.distance(own.position) < AROUND && self.can_load(u.id, unit).is_ok());
        able.min_by(|a, b| a.position.distance(own.position).total_cmp(&b.position.distance(own.position))).map(|u| u.id)
    }

    /// Unit that a carrier could set down now, which is the given one or the first that came in, or the reason why it cannot.
    pub fn can_unload(&self, carrier: UnitId, unit: Option<UnitId>) -> Result<UnitId, Refusal> {
        let carrier = self.get(carrier).filter(|c| c.alive() && c.kind.def.holds().next().is_some()).ok_or(Refusal::Unknown)?;
        let cargo = carrier.cargo.iter().find(|c| unit.is_none_or(|u| c.unit.id == u)).ok_or(Refusal::Empty)?;
        if !carrier.equipment[cargo.hold].working {
            return Err(Refusal::Broken);
        }
        if self.is_passing(carrier.id) || self.is_passing(cargo.unit.id) {
            return Err(Refusal::NotReady);
        }
        self.rests(carrier)?;
        self.landing(carrier, cargo).map(|_| cargo.unit.id).ok_or(Refusal::NoExit)
    }

    /// First free place before an exit on which a carried unit can stand, with its attitude there.
    fn landing(&self, carrier: &Unit, cargo: &Cargo) -> Option<(DVec3, DQuat)> {
        let space = |body: &Block| self.space(body, carrier.id);
        exits(carrier, cargo.hold).find_map(|exit| spot(&self.terrain, hold(carrier, cargo.hold), exit, &cargo.unit.kind, &space))
    }

    /// What stands in a box, besides one unit.
    pub(crate) fn space(&self, body: &Block, except: UnitId) -> Space {
        let touches = |b: &Block| body.touch(b).is_some();
        let near = |u: &&Unit| u.id != except && flat(u.position).distance(body.center) < body.reach() + u.kind.hull.reach();
        if self.statics.near(body.center, body.reach()).into_iter().any(|t| self.statics.obstacles(t).any(touches)) {
            Space::Closed
        } else if self.units.iter().filter(near).filter_map(Block::of).any(|b| touches(&b)) {
            Space::Taken
        } else {
            Space::Free
        }
    }

    /// Whether nothing stands in a box, except for one unit.
    pub(crate) fn is_free(&self, body: &Block, except: UnitId) -> bool {
        self.space(body, except) == Space::Free
    }

    /// Begins to load a unit. The doors open first, also those of a carrier that it comes from.
    pub(crate) fn load(&mut self, carrier: UnitId, unit: UnitId) -> Result<(), Refusal> {
        let hold = self.can_load(carrier, unit)?;
        let from = self.carrier_of(unit).map(|o| (o.id, o.cargo.iter().find(|c| c.unit.id == unit).unwrap().hold));
        if let Some((other, i)) = from {
            self.get_mut(other).unwrap().equipment[i].on = true;
        }
        self.pass(carrier, hold, unit, true, from.map(|_| ACROSS));
        Ok(())
    }

    /// Begins to set a unit down.
    pub(crate) fn unload(&mut self, carrier: UnitId, unit: Option<UnitId>) -> Result<(), Refusal> {
        let unit = self.can_unload(carrier, unit)?;
        let hold = self.get(carrier).unwrap().cargo.iter().find(|c| c.unit.id == unit).unwrap().hold;
        self.pass(carrier, hold, unit, false, None);
        Ok(())
    }

    fn pass(&mut self, carrier: UnitId, i: usize, unit: UnitId, loads: bool, time: Option<f64>) {
        let carrier = self.get_mut(carrier).unwrap();
        let whole = time.unwrap_or(*hold(carrier, i).interval);
        carrier.equipment[i].on = true;
        carrier.transfer = Some(Transfer { hold: i, unit, loads, left: whole, whole });
    }

    /// Goes on with loading and unloading, lets automatic crews begin with it, and closes the doors of carriers that move.
    pub(crate) fn move_cargo(&mut self) {
        let busy: Vec<UnitId> = self.units.iter().filter(|u| u.transfer.is_some()).map(|u| u.id).collect();
        for carrier in busy {
            self.go_on(carrier);
        }
        for unit in self.units.iter_mut().filter(|u| u.transfer.is_none()) {
            let shut: Vec<usize> = unit.kind.def.holds().map(|(i, ..)| i).filter(|i| is_shut_by_way(unit, *i)).collect();
            shut.into_iter().for_each(|i| unit.equipment[i].on = false);
        }
        self.attend_cargo();
    }

    /// Goes on with the transfer of a carrier for a tick, as long as nothing has changed that forbids it.
    fn go_on(&mut self, id: UnitId) {
        let Some(mut transfer) = self.get_mut(id).and_then(|u| u.transfer.take()) else { return };
        let possible = if transfer.loads { self.can_load(id, transfer.unit).map(|_| ()) } else { self.can_unload(id, Some(transfer.unit)).map(|_| ()) };
        let until = self.time() + 2.0 * TICK;
        let from = self.carrier_of(transfer.unit).map(|o| (o.id, o.cargo.iter().find(|c| c.unit.id == transfer.unit).unwrap().hold));
        let open = from.filter(|(other, _)| *other != id).is_none_or(|(other, i)| self.get(other).unwrap().works(i));
        for party in [Some(id), Some(transfer.unit), from.map(|f| f.0)].into_iter().flatten() {
            if let Some(unit) = self.get_mut(party) {
                unit.halts = until;
            }
        }
        let carrier = self.get_mut(id).unwrap();
        if let Err(reason) = possible {
            if carrier.manned {
                let component = carrier.kind.equipment[transfer.hold].name.clone();
                self.events.push(Event::Refused { unit: id, component, reason });
            }
            return;
        }
        if open && carrier.works(transfer.hold) {
            transfer.left -= TICK;
        }
        if transfer.left > 0.0 {
            carrier.transfer = Some(transfer);
        } else if transfer.loads {
            self.stow(id, transfer.hold, transfer.unit);
        } else {
            self.set_down(id, transfer.unit);
        }
    }

    /// Lets units without a human get into their carriers, and carriers without one unload where their way ends.
    fn attend_cargo(&mut self) {
        let turn = self.steps / STEPS_PER_TICK;
        let is_due = |u: &&Unit| u.alive() && !u.manned && (turn + u.id.0 as u64).is_multiple_of(ATTEMPTS);
        // A carried unit gets over into the carrier of its order when that one lies beside its own.
        let inside = self.units.iter().filter(|u| u.alive()).flat_map(|u| u.cargo.iter().map(|c| &c.unit));
        let boards: Vec<(UnitId, UnitId)> = self.units.iter().chain(inside).filter(is_due).filter_map(|u| Some((self.find(u.orders.given.board.as_ref()?)?.id, u.id))).collect();
        let unloads = self.units.iter().filter(is_due).filter(|u| u.transfer.is_none() && !u.cargo.is_empty() && (u.orders.landing == Stage::Ashore || u.orders.given.unload && u.orders.given.beach.is_none() && self.has_come(u))).map(|u| u.id).collect::<Vec<_>>();
        // What stands in the way now is tried again.
        boards.into_iter().for_each(|(carrier, unit)| _ = self.load(carrier, unit));
        unloads.into_iter().for_each(|carrier| _ = self.unload(carrier, None));
    }

    /// Whether a unit has reached the end of its route, or has none.
    pub(crate) fn has_come(&self, unit: &Unit) -> bool {
        let Some(route) = unit.orders.given.route.as_ref().and_then(|r| self.progress.mission.routes.get(r)) else { return true };
        !route.repeat && unit.orders.next >= route.points.len()
    }

    /// Whether other units without a human are still to get into a unit.
    pub(crate) fn awaits(&self, carrier: &Unit) -> bool {
        let comes = |u: &Unit| u.alive() && !u.manned && u.side == carrier.side && u.orders.given.board.as_ref() == Some(&carrier.name);
        !carrier.name.is_empty() && carrier.kind.def.holds().next().is_some() && self.units.iter().any(comes)
    }

    /// Place before the exit of a carrier to which a unit drives that is to get in.
    pub(crate) fn pickup(&self, unit: &Unit) -> Option<DVec2> {
        let carrier = self.find(unit.orders.given.board.as_ref()?).filter(|c| c.alive() && c.id != unit.id)?;
        let way = |at: &DVec2| at.distance(flat(unit.position));
        let ends = exits(carrier, self.stowage(carrier, unit)?).map(|(end, out)| end + out * (unit.kind.hull.reach() + 2.0));
        ends.min_by(|a, b| way(a).total_cmp(&way(b)))
    }

    /// Takes a unit out of the world, or out of another carrier, into a hold.
    pub(crate) fn stow(&mut self, carrier: UnitId, hold: usize, id: UnitId) {
        if id == self.player() {
            self.board(carrier);
        }
        let mut unit = match self.units.binary_search_by_key(&id, |u| u.id) {
            Ok(i) => self.units.remove(i),
            Err(_) => {
                let cargo = self.units.iter_mut().find_map(|u| u.cargo.iter().position(|c| c.unit.id == id).map(|i| u.cargo.remove(i)));
                cargo.expect("the unit is somewhere").unit
            }
        };
        (unit.velocity, unit.drive, unit.target, unit.spot, unit.senses) = (DVec3::ZERO, Drive::default(), None, None, Senses::default());
        unit.engagements.clear();
        unit.noticed.clear();
        let carrier_unit = self.get_mut(carrier).unwrap();
        unit.orders.given.board.take_if(|name| *name == carrier_unit.name);
        carrier_unit.cargo.push(Cargo { hold, unit });
        self.events.push(Event::Loaded { unit: id, by: carrier });
    }

    /// Puts a carried unit into the world before the exit, where it begins with its orders.
    fn set_down(&mut self, carrier: UnitId, id: UnitId) {
        let by = self.get(carrier).unwrap();
        let i = by.cargo.iter().position(|c| c.unit.id == id).unwrap();
        let Some((position, attitude)) = self.landing(by, &by.cargo[i]) else { return };
        let mut unit = self.get_mut(carrier).unwrap().cargo.remove(i).unit;
        (unit.position, unit.attitude) = (position, attitude);
        if let MotionState::Vehicle(state) = &mut unit.motion {
            *state = VehicleState::new(attitude, 0.0);
        }
        unit.orders = Orders::new(unit.orders.given);
        let place = self.units.partition_point(|u| u.id < id);
        self.units.insert(place, unit);
        self.events.push(Event::Unloaded { unit: id, by: carrier });
    }
}
