//! Pedals and steering of a vehicle.

use super::{Hands, axis};
use bevy::prelude::*;
use kazakiri_sim::Drive;

/// Drives as the keys say. Until the first of them, the vehicle goes on as before the player came.
pub(super) fn steer(keys: &ButtonInput<KeyCode>, hands: &mut Hands, turn: f64) {
    hands.rolls_on &= !keys.any_pressed([KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD, KeyCode::KeyB]);
    if !hands.rolls_on {
        hands.drive = Drive { throttle: axis(keys, KeyCode::KeyW, KeyCode::KeyS).unwrap_or(0.0), turn, brake: keys.pressed(KeyCode::KeyB) };
    }
}
