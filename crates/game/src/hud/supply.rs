//! What suppliers give to the own unit, what the own unit can give to others, and the way to the next supplier.

use super::combat::Row;
use super::{DIM, Frame, GREEN, WHITE};
use crate::words::{bearing, distance};
use bevy::prelude::Color;
use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::Goods;
use kazakiri_sim::glam::DVec3;

/// Rows with the goods that the unit gets now, each with the share that it has already, and with those that it can give.
pub fn rows(frame: &Frame) -> Vec<Row> {
    let (words, world, unit) = (frame.words, &frame.session.world, frame.unit);
    let row = |name: String, value: String, color| Row { key: String::new(), name, value, color };
    let gets = world.services(unit).into_iter().map(|(goods, share)| row(words.service(goods).into(), format!("{:.0} %", (share * 100.0).floor()), GREEN));
    let busy = world.customers(unit.id) > 0;
    let gives = unit.kind.equipment.iter().zip(&unit.equipment).filter_map(|(e, state)| if let Component::Supply(s) = &e.spec { state.working.then_some((s, state.stock)) } else { None });
    let gives = gives.map(|(supply, stock)| {
        let value = match supply.stock {
            Some(full) => format!("{stock:.1} / {full}"),
            None => (if busy { words.serves } else { words.waits }).into(),
        };
        row(words.supplies(&supply.gives), value, if busy { GREEN } else { DIM })
    });
    gets.chain(gives).collect()
}

/// Way to the next place at which an empty weapon is filled, or what keeps it from being filled there.
pub fn hint(frame: &Frame, weapon: usize) -> Option<(Color, String)> {
    let (words, world, unit) = (frame.words, &frame.session.world, frame.unit);
    if unit.equipment[weapon].count > 0 || unit.kind.equipment[weapon].spec.refill().is_none() || !world.services(unit).is_empty() {
        return None;
    }
    let way = |name: &str, at: DVec3, metres: f64| format!("{}  {}  {}", words.filled_at(name), distance(metres), bearing(at - frame.position));
    let units = world.suppliers(unit, Goods::Ammunition).map(|(u, gap, range)| (gap, if gap <= range { words.halt_to_fill.into() } else { way(u.label.get(frame.language), u.position, gap) }));
    // Only what flies is served on an airfield.
    let flies = unit.flight().is_some() || unit.hover().is_some();
    let bases = world.bases(unit).filter(|_| flies).map(|at| (at.distance(frame.position), way(words.airfield, at, at.distance(frame.position))));
    units.chain(bases).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, text)| (WHITE, text))
}
