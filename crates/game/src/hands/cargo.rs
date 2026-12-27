//! Loading and unloading by the key of the player.

use crate::session::Session;
use bevy::prelude::*;
use kazakiri_sim::{Order, UnitId};

/// What the key for loading does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Passage {
    /// Another unit comes into the own one.
    In(UnitId),
    /// A carried unit is set down.
    Out(UnitId),
    /// The own unit gets into a carrier, and the player goes along.
    Aboard(UnitId),
}

/// What the key would do now: carriers unload what they have, and load while they are empty or with the shift key. Units without a hold look for a carrier that can take them.
pub fn passage(session: &Session, shift: bool) -> Option<Passage> {
    let unit = session.player()?;
    if unit.kind.def.holds().next().is_none() {
        return session.world.next_carrier(unit.id).map(Passage::Aboard);
    }
    let first = unit.cargo.first().filter(|_| !shift);
    first.map(|c| Passage::Out(c.unit.id)).or_else(|| session.world.next_passenger(unit.id).map(|(u, _)| Passage::In(u)))
}

/// Loads or unloads one unit. Without anything around an empty carrier says that it is empty.
pub(super) fn pass(keys: &ButtonInput<KeyCode>, session: &mut Session) {
    let Some(unit) = session.player().filter(|_| keys.just_pressed(KeyCode::KeyF)) else { return };
    let (own, carries) = (unit.id, unit.kind.def.holds().next().is_some());
    match passage(session, keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])) {
        Some(Passage::In(unit)) => session.order(own, Order::Load(unit)),
        Some(Passage::Out(unit)) => session.order(own, Order::Unload(Some(unit))),
        Some(Passage::Aboard(carrier)) => session.order(carrier, Order::Load(own)),
        None if carries => session.order(own, Order::Unload(None)),
        None => {}
    }
}
