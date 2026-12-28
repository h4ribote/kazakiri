//! Suppliers and what they restore beside them: ammunition, fuel, health and broken components. Airfields do the same for aircraft.

use crate::event::Event;
use crate::unit::{MotionState, Unit, UnitId};
use crate::vehicle::block::{Block, flat};
use crate::world::{STEPS_PER_TICK, TICK, World};
use crate::{rotor, ship::heading};
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::{Goods, Supply};

/// Time between two deliveries of a supplier, and the time after which one counts as over when no other follows.
const PERIOD: f64 = 1.0;
const LASTING: f64 = 1.5;
/// Highest speed at which units are served, and that relative to each other if one of them is a ship.
const REST: f64 = 0.5;
const ALONGSIDE: f64 = 1.0;
/// Power of the engine of an aircraft below which others may work at it.
const IDLING: f64 = 0.05;
/// Units that a supplier serves at the same time.
const SERVED: usize = 3;
/// Share of the health that comes back per second, and the time for a broken component.
const HEALING: f64 = 0.01;
const MENDING: f64 = 20.0;
/// Pumps and hands of those who repair a flooded ship, as a multiple of its own.
const HELP: f64 = 3.0;
/// Fuel in kilograms per second, and the longest time for a whole tank.
const PUMPED: f64 = 25.0;
const TANKFUL: f64 = 300.0;
/// Time in which a supplier gets one full load for its stock.
const RESTOCKED: f64 = 20.0;
/// Rest of a load or tank that counts as nothing.
const NOTHING: f64 = 1e-6;

/// What suppliers do for a unit at the moment. The lists follow the order of `Goods::ALL`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Service {
    until: [f64; 3],
    /// Unit that gives it. Airfields give without one.
    by: [Option<UnitId>; 3],
    /// The unit has been told that it gets something, and not yet that it has everything.
    told: [bool; 3],
    /// Time spent on the broken component that is next.
    mending: f64,
}

fn index(goods: Goods) -> usize {
    Goods::ALL.iter().position(|g| *g == goods).unwrap()
}

/// Component with which a unit supplies others.
fn supply(unit: &Unit, i: usize) -> &Supply {
    let Component::Supply(supply) = &unit.kind.equipment[i].spec else { panic!("the component {i} supplies nothing") };
    supply
}

/// Working components with which a unit supplies others.
fn supplies(unit: &Unit) -> impl Iterator<Item = usize> {
    unit.kind.equipment.iter().enumerate().filter(|(i, e)| matches!(e.spec, Component::Supply(_)) && unit.equipment[*i].working).map(|(i, _)| i)
}

/// Full loads that a supplier can still give.
fn left(unit: &Unit, i: usize) -> f64 {
    if supply(unit, i).stock.is_some() { unit.equipment[i].stock } else { f64::INFINITY }
}

/// Whether a supplier has something of a kind.
fn has(unit: &Unit, i: usize, goods: Goods) -> bool {
    supply(unit, i).gives.contains(&goods) && (goods == Goods::Repair || left(unit, i) > NOTHING)
}

/// Whether both units are at rest, or a ship lies beside the other one or carries it.
fn rests_beside(giver: &Unit, unit: &Unit) -> bool {
    let is_ship = |u: &Unit| matches!(u.motion, MotionState::Ship(_));
    let near = if is_ship(giver) || is_ship(unit) { (giver.velocity - unit.velocity).length() < ALONGSIDE } else { giver.velocity.length() < REST && unit.velocity.length() < REST };
    near && is_shut_down(giver) && is_shut_down(unit)
}

/// Whether others can work at a unit: aircraft stand on the ground with their engines at idle, and submarines are on the surface.
fn is_shut_down(unit: &Unit) -> bool {
    !unit.flies() && !unit.submerged() && unit.flight().is_none_or(|s| s.power < IDLING)
}

/// Space between the hulls of two units on the map.
fn gap(a: &Unit, b: &Unit) -> f64 {
    let outline = |u: &Unit| Block::new(&u.kind.hull, u.position, heading(u.forward()));
    outline(a).distance(&outline(b))
}

impl Unit {
    /// Whether the unit can supply others.
    pub fn is_supplier(&self) -> bool {
        supplies(self).next().is_some()
    }

    /// Fuel in the tanks of an aircraft or a helicopter, and what they hold.
    fn tank(&mut self) -> Option<(&mut f64, f64)> {
        match &mut self.motion {
            MotionState::Aircraft(s) => Some((&mut s.fuel, *self.kind.aircraft.as_ref()?.spec.mass.fuel)),
            MotionState::Helicopter(s) => Some((&mut s.fuel, *self.kind.helicopter.as_ref()?.spec.mass.fuel)),
            _ => None,
        }
    }

    /// Fuel that is left as a share of what the tanks hold.
    fn fuel(&self) -> Option<f64> {
        match &self.motion {
            MotionState::Aircraft(s) => Some(s.fuel / *self.kind.aircraft.as_ref()?.spec.mass.fuel),
            MotionState::Helicopter(s) => Some(s.fuel / *self.kind.helicopter.as_ref()?.spec.mass.fuel),
            _ => None,
        }
    }

    /// Working weapon that a supplier could fill and that is not full.
    fn is_short(&self, i: usize) -> bool {
        let (e, spec) = (&self.equipment[i], &self.kind.equipment[i].spec);
        e.working && spec.refill().is_some() && e.count < spec.capacity()
    }

    /// Weapon that is filled next. One that still has something and is used, or aims at a target, is left alone, but once the filling has begun it goes on.
    fn fillable(&self, now: f64) -> Option<usize> {
        let free = |i: &usize| {
            let e = &self.equipment[*i];
            e.count == 0 || !e.held(now) && (now < e.filling || e.aim.is_none())
        };
        (0..self.equipment.len()).filter(|i| self.is_short(*i)).find(free)
    }

    /// Stock that a supplier without end could fill.
    fn low_stock(&self, goods: Goods) -> Option<usize> {
        supplies(self).find(|i| goods != Goods::Repair && supply(self, *i).gives.contains(&goods) && supply(self, *i).stock.is_some_and(|s| self.equipment[*i].stock < s as f64 - NOTHING))
    }

    /// Whether something of a kind is missing. Suppliers without end also fill the stock of others.
    pub(crate) fn lacks(&self, goods: Goods, endless: bool) -> bool {
        let own = match goods {
            Goods::Ammunition => (0..self.equipment.len()).any(|i| self.is_short(i)),
            Goods::Fuel => self.fuel().is_some_and(|share| share < 1.0 - NOTHING),
            Goods::Repair => self.health < self.kind.def.health || self.equipment.iter().any(|e| !e.working) || self.takes_water(),
        };
        own || endless && self.low_stock(goods).is_some()
    }

    /// Whether a delivery of a kind would find something to do now.
    fn takes(&self, goods: Goods, endless: bool, now: f64) -> bool {
        self.lacks(goods, endless) && (goods != Goods::Ammunition || self.fillable(now).is_some() || endless && self.low_stock(goods).is_some())
    }

    /// Hands over what a supplier gives within a period, up to a number of full loads. Returns the loads.
    fn receive(&mut self, goods: Goods, left: f64, now: f64) -> f64 {
        match goods {
            Goods::Repair => {
                self.repair();
                return 0.0;
            }
            Goods::Ammunition => {
                if let Some(i) = self.fillable(now) {
                    return self.fill(i, left, now);
                }
            }
            Goods::Fuel => {
                if let Some((fuel, full)) = self.tank().filter(|(fuel, full)| **fuel < *full) {
                    let more = (PUMPED * PERIOD).max(full * PERIOD / TANKFUL).min(full - *fuel).min(left * full);
                    *fuel += more;
                    return more / full;
                }
            }
        }
        if let Some(i) = self.low_stock(goods) {
            let most = supply(self, i).stock.unwrap_or(0) as f64;
            let more = self.equipment[i].stock + PERIOD / RESTOCKED;
            self.equipment[i].stock = if more > most - NOTHING { most } else { more };
        }
        0.0
    }

    /// Fills a weapon for a period. What does not make up a whole round waits for the next one.
    fn fill(&mut self, i: usize, left: f64, now: f64) -> f64 {
        let spec = &self.kind.equipment[i].spec;
        let (full, time) = (spec.capacity(), spec.refill().map_or(f64::INFINITY, |t| *t));
        let e = &mut self.equipment[i];
        let missing = (full - e.count) as f64 - e.filled;
        let share = (PERIOD / time).min(missing / full as f64).min(left);
        e.filled += share * full as f64;
        let whole = (e.filled + NOTHING).floor();
        e.count += whole as u32;
        e.filled = if e.count >= full { 0.0 } else { (e.filled - whole).max(0.0) };
        // After the last one a moment is left in which the crew may drive away before it fires.
        e.filling = now + LASTING * PERIOD;
        share
    }

    /// Repairs the unit for a period: first the whole of it, and then one broken component after the other. Meanwhile the helpers close holes and pump as well.
    fn repair(&mut self) {
        let full = self.kind.def.health;
        self.help_pump(HELP * PERIOD);
        if self.health < full {
            self.health = (self.health + HEALING * PERIOD * full).min(full);
            rotor::recover(self);
        } else if let Some(i) = self.equipment.iter().position(|e| !e.working) {
            self.service.mending += PERIOD;
            if self.service.mending >= MENDING {
                self.equipment[i].working = true;
                self.service.mending = 0.0;
            }
        }
    }

    /// Whether another supplier gives a unit something of a kind.
    fn is_taken(&self, goods: Goods, by: Option<UnitId>, now: f64) -> bool {
        now < self.service.until[index(goods)] && self.service.by[index(goods)] != by
    }
}

impl World {
    /// Lets suppliers and airfields hand over what they give within a period. The units take their turns within it.
    pub(crate) fn supply(&mut self) {
        let period = (PERIOD / TICK).round();
        let turn = self.steps / STEPS_PER_TICK;
        let is_due = |u: &&Unit| u.alive() && (turn + (u.id.phase() * period) as u64).is_multiple_of(period as u64);
        let givers: Vec<(UnitId, usize)> = self.units.iter().filter(is_due).flat_map(|u| supplies(u).map(|i| (u.id, i))).collect();
        let landed: Vec<UnitId> = self.units.iter().filter(is_due).filter(|u| u.grounded() && self.is_at_base(u)).map(|u| u.id).collect();
        for (giver, i) in givers {
            self.hand_out(giver, i);
        }
        for id in landed {
            Goods::ALL.into_iter().for_each(|goods| self.serve(id, goods, None));
        }
    }

    /// Whether an aircraft stands on an airfield that serves its side.
    fn is_at_base(&self, unit: &Unit) -> bool {
        let Some(side) = unit.side else { return false };
        let on = |field: &String| self.terrain.strip(field).is_some_and(|s| s.outside(unit.position.x, unit.position.z) == 0.0);
        unit.velocity.length() < REST && is_shut_down(unit) && self.progress.mission.sides[side.0].airfields.iter().any(on)
    }

    /// Serves the nearest units around a supplier.
    fn hand_out(&mut self, by: UnitId, i: usize) {
        let now = self.time();
        let giver = self.get(by).unwrap();
        let (own, endless) = (supply(giver, i), supply(giver, i).stock.is_none());
        let wants = |u: &&Unit| own.gives.iter().any(|g| has(giver, i, *g) && u.takes(*g, endless, now) && !u.is_taken(*g, Some(by), now));
        let solid = |u: &&Unit| u.kind.def.fights() && !matches!(u.motion, MotionState::Missile(_) | MotionState::Torpedo(_) | MotionState::Cloud);
        let far = |u: &&Unit| flat(u.position).distance(flat(giver.position)) > *own.range + u.kind.hull.reach() + giver.kind.hull.reach();
        let around = self.units.iter().filter(|u| u.id != by && u.alive() && u.side.is_some() && u.side == giver.side && !far(u)).filter(solid);
        let mut near: Vec<(f64, UnitId)> = around.filter(|u| rests_beside(giver, u)).filter(wants).map(|u| (gap(giver, u), u.id)).filter(|(gap, _)| *gap <= *own.range).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for goods in own.gives.clone() {
            near.iter().take(SERVED).for_each(|(_, id)| self.serve(*id, goods, Some((by, i))));
        }
    }

    /// Hands over one kind for a period, if the unit needs it, the supplier has it, and nobody else gives it.
    fn serve(&mut self, id: UnitId, goods: Goods, from: Option<(UnitId, usize)>) {
        let now = self.time();
        let by = from.map(|f| f.0);
        let (loads, endless) = match from {
            Some((by, i)) => {
                let giver = self.get(by).unwrap();
                if !has(giver, i, goods) {
                    return;
                }
                (left(giver, i), supply(giver, i).stock.is_none())
            }
            None => (f64::INFINITY, true),
        };
        let unit = self.get_mut(id).unwrap();
        if !unit.takes(goods, endless, now) || unit.is_taken(goods, by, now) {
            return;
        }
        let k = index(goods);
        let used = unit.receive(goods, loads, now);
        let done = !unit.lacks(goods, endless);
        // What a single delivery makes up for, like the fuel of an idling engine, is no news.
        let news = if done { unit.service.told[k] } else { now >= unit.service.until[k] };
        unit.service.told[k] = !done;
        (unit.service.by[k], unit.service.until[k]) = (by, if done { now } else { now + LASTING * PERIOD });
        if news {
            self.events.push(Event::Served { unit: id, goods, done });
        }
        if let Some((by, i)) = from.filter(|_| loads.is_finite()) {
            let giver = &mut self.get_mut(by).unwrap().equipment[i];
            giver.stock = Some(giver.stock - used).filter(|s| *s > NOTHING).unwrap_or(0.0);
        }
    }

    /// What a unit gets at the moment, with the share that it has already: of the weapon that is filled, of the fuel, and of the health or the repair of a component.
    pub fn services(&self, unit: &Unit) -> Vec<(Goods, f64)> {
        let now = self.time();
        let share = |goods| match goods {
            Goods::Ammunition => {
                // The one before may be occupied for a moment more.
                let filling = unit.equipment.iter().zip(&unit.kind.equipment).filter(|(e, _)| now < e.filling).max_by(|a, b| a.0.filling.total_cmp(&b.0.filling));
                let stock = || unit.low_stock(goods).map_or(1.0, |i| unit.equipment[i].stock / supply(unit, i).stock.unwrap_or(1) as f64);
                filling.map_or_else(stock, |(e, kind)| (e.count as f64 + e.filled) / kind.spec.capacity() as f64)
            }
            Goods::Fuel => unit.fuel().or_else(|| unit.low_stock(goods).map(|i| unit.equipment[i].stock / supply(unit, i).stock.unwrap_or(1) as f64)).unwrap_or(1.0),
            Goods::Repair if unit.health < unit.kind.def.health => unit.health / unit.kind.def.health,
            Goods::Repair => unit.service.mending / MENDING,
        };
        Goods::ALL.into_iter().filter(|g| now < unit.service.until[index(*g)]).map(|g| (g, share(g))).collect()
    }

    /// Number of units that a supplier serves at the moment.
    pub fn customers(&self, giver: UnitId) -> usize {
        let now = self.time();
        self.units.iter().filter(|u| (0..Goods::ALL.len()).any(|k| u.service.by[k] == Some(giver) && now < u.service.until[k])).count()
    }

    /// Units of the own side that can give something of a kind, with the space between the hulls and the largest one at which they give it.
    pub fn suppliers<'a>(&'a self, unit: &'a Unit, goods: Goods) -> impl Iterator<Item = (&'a Unit, f64, f64)> {
        let others = self.units.iter().filter(move |u| u.id != unit.id && u.alive() && u.side.is_some() && u.side == unit.side);
        others.filter_map(move |u| supplies(u).find(|i| has(u, *i, goods)).map(|i| (u, gap(u, unit), *supply(u, i).range)))
    }

    /// Airfields that serve a side, by their places in the world.
    pub fn bases(&self, unit: &Unit) -> impl Iterator<Item = glam::DVec3> {
        let fields = unit.side.map_or(&[][..], |side| &self.progress.mission.sides[side.0].airfields);
        fields.iter().filter_map(|f| self.terrain.strip(f)).map(|s| s.center)
    }
}
