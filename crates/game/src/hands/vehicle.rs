//! Pedals and steering of a vehicle.

use super::{Hands, axis};
use crate::session::Session;
use bevy::prelude::*;
use kazakiri_sim::{Drive, Order};

/// Sets the vehicle up, or packs it if it is set up or about to be.
pub(super) fn unfold(keys: &ButtonInput<KeyCode>, session: &mut Session) {
    if let Some((id, setup)) = session.player().and_then(|u| Some((u.id, u.setup?)))
        && keys.just_pressed(KeyCode::KeyG)
    {
        session.order(id, Order::SetUp(!setup.wanted));
    }
}

/// Drives as the keys say. Until the first of them, the vehicle goes on as before the player came.
pub(super) fn steer(keys: &ButtonInput<KeyCode>, hands: &mut Hands, turn: f64) {
    hands.rolls_on &= !keys.any_pressed([KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD, KeyCode::KeyB]);
    if !hands.rolls_on {
        hands.drive = Drive { throttle: axis(keys, KeyCode::KeyW, KeyCode::KeyS).unwrap_or(0.0), turn, brake: keys.pressed(KeyCode::KeyB) };
    }
}
