//! The key that hands an aircraft to its automatic pilot for a landing, and the way back into the hands of the player.

use super::aircraft::NUDGE;
use super::helicopter::Grip;
use super::{Handling, Hands, drone};
use crate::session::Session;
use bevy::prelude::*;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Controls, Order, Unit};

/// Time in seconds after which a landing that has not begun is refused.
const ANSWER: f64 = 0.2;

/// Whether the player moves the stick or presses a key for flying.
fn steers(keys: &ButtonInput<KeyCode>, stick: Vec2) -> bool {
    use KeyCode::*;
    stick.length() > NUDGE || keys.any_pressed([KeyW, KeyS, KeyA, KeyD, KeyQ, KeyE, KeyB, ShiftLeft, ShiftRight, ControlLeft, ControlRight])
}

/// Whether the wheels are down and nothing is left to do.
fn is_over(unit: &Unit) -> bool {
    unit.approach().map_or(unit.hover().is_some() && unit.grounded(), |a| a.is_over())
}

/// Gives the aircraft to the automatic pilot or takes it back. Tells whether that pilot has it.
pub(super) fn hand_over(keys: &ButtonInput<KeyCode>, hands: &mut Hands, session: &mut Session) -> bool {
    let Some(unit) = session.player() else { return false };
    let (id, now, pressed) = (unit.id, session.time(), keys.just_pressed(KeyCode::KeyL));
    let Some(since) = hands.lands else {
        if pressed && unit.flies() {
            (hands.lands, hands.stick) = (Some(now), Vec2::ZERO);
            session.order(id, Order::Land(None));
        }
        return hands.lands.is_some();
    };
    let refused = unit.controls.landing.is_none() && now - since > ANSWER;
    let by_hand = steers(keys, hands.stick);
    if !(pressed || by_hand || refused || is_over(unit)) {
        return true;
    }
    hands.lands = None;
    hands.controls = Controls { aim: None, course: None, landing: None, ..unit.controls.clone() };
    match hands.handling {
        // Without a movement of the stick the aircraft goes on straight and level.
        Handling::Aircraft => hands.held = (!by_hand && !unit.grounded()).then(|| unit.forward().with_y(0.0).normalize_or(DVec3::NEG_Z)),
        Handling::Drone | Handling::Crew => hands.course = drone::present(unit),
        Handling::Helicopter => hands.grip = Grip::of(unit, &session.world),
        Handling::Ship | Handling::Vehicle | Handling::Post => {}
    }
    false
}
