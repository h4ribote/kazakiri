//! Own shells in high arcs: those that are under way, and the places where the last ones have come down.

use crate::session::Session;
use bevy::prelude::Resource;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Event, Unit, UnitId};
use std::collections::BTreeSet;

/// Time in seconds for which the place of an impact is shown.
pub const SHOWN: f64 = 90.0;

#[derive(Resource, Default)]
pub struct Shells {
    flying: BTreeSet<UnitId>,
    /// Places with the times of the impacts, the oldest first.
    pub fallen: Vec<(DVec3, f64)>,
}

/// Own shells in flight.
pub fn under_way(session: &Session) -> impl Iterator<Item = &Unit> {
    let player = session.world.player();
    session.world.units().iter().filter(move |u| u.alive() && u.launch.is_some_and(|l| l.by == player && l.lobbed.is_some()))
}

/// Number of own shells in flight, and the time in seconds until the first of them comes down.
pub fn next_impact(session: &Session) -> Option<(usize, f64)> {
    let times = || under_way(session).filter_map(|u| Some(u.launch?.lobbed?.lands - session.world.time()));
    let first = times().reduce(f64::min)?;
    Some((times().count(), first.max(0.0)))
}

impl Shells {
    /// Follows the shells that the unit of the player fires, up to their end.
    pub fn watch(&mut self, session: &Session) {
        let now = session.world.time();
        self.flying.extend(under_way(session).map(|u| u.id));
        for event in &session.events {
            if let Event::Gone { unit, at } = event
                && self.flying.remove(unit)
            {
                self.fallen.push((*at, now));
            }
        }
        self.fallen.retain(|(_, time)| now - time < SHOWN);
    }
}
