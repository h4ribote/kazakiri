//! Ways of automatic vehicles to a supplier and back.

use super::block::{Block, flat};
use super::driver::Driver;
use super::duty::Duty;
use crate::ship::heading;
use crate::unit::{MotionState, Unit, UnitId};
use crate::world::World;
use glam::{DVec2, DVec3};
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::Goods;
use std::f64::consts::TAU;

/// Largest distance to a supplier for which a vehicle leaves its place.
const FAR: f64 = 5000.0;
/// Share of the health below which a vehicle goes to be repaired.
const WEAK: f64 = 0.4;
/// Shortest range of a supplier that a vehicle can drive to, and the share of the range within which it halts.
const SHORTEST: f64 = 10.0;
const INSIDE: f64 = 0.7;
/// Free space between the vehicle and its supplier, and the directions from the supplier that are looked at.
const ROOM: f64 = 4.0;
const DIRECTIONS: usize = 12;
/// Way of a supplier after which the vehicle follows it.
const FOLLOWS: f64 = 20.0;
/// Slowest pace on the way to a supplier, and the time beyond that, after which the vehicle gives up.
const PACE: f64 = 3.0;
const DELAY: f64 = 120.0;
/// Time for which a supplier that it could not reach is left out, and the time between two looks for one.
const REFUSED: f64 = 300.0;
const AGAIN: f64 = 3.0;
/// Distance at which the vehicle is back.
const BACK: f64 = 15.0;

/// What a vehicle gets from others at the moment.
#[derive(Clone, Debug, Default)]
pub(crate) struct Errand {
    visit: Option<Visit>,
    /// Place to which the vehicle returns, unless a route or its firing positions lead it on.
    home: Option<DVec2>,
    /// Suppliers that it could not reach, with the time until which they are left out.
    refused: Vec<(UnitId, f64)>,
    /// Time of the next look for a supplier.
    look: f64,
}

#[derive(Clone, Debug)]
struct Visit {
    supplier: UnitId,
    goods: Goods,
    /// Place beside the supplier, and where that one was then.
    place: DVec2,
    around: DVec2,
    /// Time at which the vehicle gives up.
    until: f64,
    /// The vehicle has arrived.
    beside: bool,
}

/// What an automatic vehicle needs so much that it goes and gets it: ammunition for the weapon that shoots the farthest, or repair outside of a fight.
fn shortage(unit: &Unit, fights: bool) -> Option<Goods> {
    let weapons = unit.kind.equipment.iter().zip(&unit.equipment).filter(|(_, state)| state.working);
    let ranges = weapons.filter_map(|(e, state)| match &e.spec {
        // What needs neither a target nor a turret is a decoy.
        Component::Launcher(l) if l.needs_target || l.turret.is_some() => Some((*l.range[1], state.count, l.refill)),
        Component::Gun(g) => Some((*g.range, state.count, g.refill)),
        _ => None,
    });
    match ranges.reduce(|a, b| if b.0 > a.0 { b } else { a }) {
        Some((_, 0, Some(_))) => Some(Goods::Ammunition),
        _ => (!fights && unit.health < WEAK * unit.kind.def.health).then_some(Goods::Repair),
    }
}

impl World {
    /// Lets a vehicle that is short of something go to a supplier, wait there until it has everything, and return.
    pub(super) fn errand(&self, unit: &Unit, driver: &mut Driver) -> Option<Duty> {
        let (now, at) = (self.time(), flat(unit.position));
        let (arrived, fights) = (driver.has_arrived(), driver.is_fighting());
        let errand = &mut driver.errand;
        if let Some(visit) = &mut errand.visit {
            let supplier = self.suppliers(unit, visit.goods).find(|(u, ..)| u.id == visit.supplier).filter(|_| unit.lacks(visit.goods, false));
            if let Some((supplier, gap, range)) = supplier {
                visit.beside = gap <= if visit.beside { range } else { INSIDE * range };
                if visit.beside {
                    return Some(Duty::Stay);
                }
                if arrived != Some(visit.place) && now < visit.until {
                    if flat(supplier.position).distance(visit.around) > FOLLOWS {
                        (visit.place, visit.around) = (self.berth(unit, supplier), flat(supplier.position));
                    }
                    return Some(Duty::Go(visit.place));
                }
                errand.refused.push((visit.supplier, now + REFUSED));
            }
            errand.visit = None;
        }
        if now >= errand.look
            && let Some(goods) = shortage(unit, fights)
        {
            errand.look = now + AGAIN;
            errand.refused.retain(|(_, until)| now < *until);
            let drives_to = |u: &Unit, gap: f64, range: f64| matches!(u.motion, MotionState::Vehicle(_) | MotionState::Fixed) && gap < FAR && range >= SHORTEST && !errand.refused.iter().any(|(id, _)| *id == u.id);
            let nearest = self.suppliers(unit, goods).filter(|(u, gap, range)| drives_to(u, *gap, *range)).min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
            if let Some((supplier, gap, range)) = nearest {
                if !unit.orders.given.positions.is_empty() {
                    driver.post.leave();
                } else if self.has_come(unit) {
                    errand.home.get_or_insert(at);
                }
                let place = self.berth(unit, supplier);
                let beside = gap <= INSIDE * range;
                errand.visit = Some(Visit { supplier: supplier.id, goods, place, around: flat(supplier.position), until: now + gap / PACE + DELAY, beside });
                driver.stray();
                return Some(if beside { Duty::Stay } else { Duty::Go(place) });
            }
        }
        let home = errand.home.filter(|home| !fights && at.distance(*home) > BACK && arrived != Some(*home));
        errand.home = home;
        home.map(Duty::Go)
    }

    /// Place beside a supplier at which a vehicle finds room, the nearest one if possible.
    fn berth(&self, unit: &Unit, supplier: &Unit) -> DVec2 {
        let (at, middle) = (flat(unit.position), flat(supplier.position));
        let away = (at - middle).normalize_or(DVec2::X);
        let hull = Block::new(&supplier.kind.hull, supplier.position, heading(supplier.forward()));
        let place = |i: usize| {
            // One to the left, one to the right, and so on.
            let turn = i.div_ceil(2) as f64 * if i.is_multiple_of(2) { 1.0 } else { -1.0 };
            let out = DVec2::from_angle(turn * TAU / DIRECTIONS as f64).rotate(away);
            middle + out * (hull.extent(out) + unit.kind.hull.reach() + ROOM)
        };
        let is_free = |p: &DVec2| {
            let (ground, way) = (self.terrain.ground(p.x, p.y), *p - at);
            let body = Block::new(&unit.kind.hull, DVec3::new(p.x, ground + unit.kind.center.y, p.y), heading(DVec3::new(way.x, 0.0, way.y)));
            ground > 0.0 && self.is_free(&body.grown(ROOM / 2.0), unit.id)
        };
        (0..DIRECTIONS).map(place).find(is_free).unwrap_or(place(0))
    }
}
