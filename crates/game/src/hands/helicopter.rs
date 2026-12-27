//! Controls of a helicopter in two ways: by keys, with the mouse for the view and the weapons, or with the mouse as a stick.

use super::{Hands, axis};
use crate::session::Session;
use crate::settings::{Piloting, Settings};
use bevy::prelude::*;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::rotor::{Steer, Wish};
use kazakiri_sim::{Controls, Order, Unit, World};

/// Longest time in seconds between two presses that keep the helicopter going, and speed in m/s from which a taken helicopter flies on.
const TWICE: f64 = 0.35;
const UNDER_WAY: f64 = 8.0;
/// Deflection of the stick that ends a hover which the player has asked for.
const NUDGE: f32 = 0.06;

/// What the hands of a helicopter pilot remember between two frames.
#[derive(Default)]
pub struct Grip {
    /// Share of the highest speed that is kept without a key.
    pub cruise: Option<f64>,
    /// With the stick the helicopter hovers by itself until the stick is moved.
    pub hovers: bool,
    /// Time of the last press of the key for flying ahead.
    pressed: f64,
}

impl Grip {
    /// Takes over a helicopter as it flies over the ground, or over the deck of a ship that moves itself.
    pub fn of(unit: &Unit, world: &World) -> Grip {
        let center = unit.kind.helicopter.as_ref().map_or(0.0, |h| h.spec.center.y);
        let over = unit.velocity - world.floor(unit.position - DVec3::Y * center).frame(unit.position);
        let ahead = over.dot(unit.forward().with_y(0.0).normalize_or_zero());
        let fastest = unit.kind.helicopter.as_ref().map_or(1.0, |h| *h.spec.max_speed);
        Grip { cruise: (ahead > UNDER_WAY).then(|| (ahead / fastest).min(1.0)), hovers: true, pressed: f64::NEG_INFINITY }
    }
}

/// What the keys ask for, whichever way the helicopter is flown.
#[derive(Clone, Copy, Default)]
struct Asked {
    ahead: f64,
    aside: f64,
    turn: f64,
    climb: f64,
    /// The key for flying ahead goes down in this frame.
    starts: bool,
    stops: bool,
}

impl Asked {
    fn read(keys: &ButtonInput<KeyCode>, piloting: Piloting) -> Asked {
        let of = |plus, minus| axis(keys, plus, minus).unwrap_or(0.0);
        let (left_right, corners) = (of(KeyCode::KeyD, KeyCode::KeyA), of(KeyCode::KeyE, KeyCode::KeyQ));
        // A stick takes over the bank, so that the pedals move to the keys that they have in an aircraft.
        let (turn, aside) = if piloting == Piloting::Keys { (left_right, corners) } else { (corners, left_right) };
        let climb = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) as i8 - keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) as i8;
        Asked { ahead: of(KeyCode::KeyW, KeyCode::KeyS), aside, turn, climb: climb as f64, starts: keys.just_pressed(KeyCode::KeyW), stops: keys.just_pressed(KeyCode::KeyB) }
    }
}

/// Steering by keys: the helicopter goes while a key is held and stops when it is let go, unless a double press keeps it going.
fn by_keys(grip: &mut Grip, asked: Asked, now: f64) -> Steer {
    if asked.starts {
        grip.cruise = (now - grip.pressed < TWICE).then_some(1.0);
        grip.pressed = now;
    } else if asked.stops || asked.ahead < 0.0 {
        grip.cruise = None;
    }
    let ahead = if asked.ahead != 0.0 { asked.ahead } else { grip.cruise.unwrap_or(0.0) };
    Steer::Speed { ahead, aside: asked.aside }
}

/// Steering by a stick, for which the keys stand in while they are held. It hovers by itself while the player aims.
fn by_stick(grip: &mut Grip, stick: &mut Vec2, asked: Asked, aims: bool) -> Steer {
    let keys = Vec2::new(asked.aside as f32, -asked.ahead as f32);
    if asked.stops || aims {
        (grip.hovers, *stick) = (true, Vec2::ZERO);
    }
    if keys != Vec2::ZERO || stick.length() > NUDGE {
        grip.hovers = false;
    }
    if grip.hovers {
        return Steer::Speed { ahead: 0.0, aside: 0.0 };
    }
    let held = Vec2::new(if keys.x != 0.0 { keys.x } else { stick.x }, if keys.y != 0.0 { keys.y } else { stick.y });
    Steer::of_stick(DVec2::new(held.x as f64, held.y as f64))
}

pub(super) fn steer(keys: &ButtonInput<KeyCode>, aims: bool, settings: &Settings, hands: &mut Hands, session: &mut Session) {
    let asked = Asked::read(keys, settings.helicopter);
    let Some(unit) = session.player().filter(|u| u.hover().is_some()) else { return };
    let id = unit.id;
    let steer = match settings.helicopter {
        Piloting::Keys => by_keys(&mut hands.grip, asked, session.time()),
        Piloting::Stick => by_stick(&mut hands.grip, &mut hands.stick, asked, aims),
    };
    let gear = hands.controls.wish.gear ^ keys.just_pressed(KeyCode::KeyG);
    hands.controls = Controls { wish: Wish { steer, climb: asked.climb, turn: asked.turn, gear, engines: true }, ..default() };
    session.order(id, Order::Fly(hands.controls.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(ahead: f64) -> Asked {
        Asked { ahead, ..default() }
    }

    #[test]
    fn letting_go_stops_and_a_double_press_goes_on() {
        let mut grip = Grip::default();
        let ahead = |steer: Steer| if let Steer::Speed { ahead, .. } = steer { ahead } else { panic!("keys ask for speeds") };
        let press = |grip: &mut Grip, now: f64| ahead(by_keys(grip, Asked { starts: true, ..asked(1.0) }, now));
        assert_eq!((press(&mut grip, 10.0), ahead(by_keys(&mut grip, asked(0.0), 10.5))), (1.0, 0.0));
        press(&mut grip, 20.0);
        press(&mut grip, 20.2);
        assert_eq!(ahead(by_keys(&mut grip, asked(0.0), 30.0)), 1.0);
        // Another single press takes the speed back into the hand, and so do the keys for the way back and for a stop.
        press(&mut grip, 40.0);
        assert_eq!(ahead(by_keys(&mut grip, asked(0.0), 41.0)), 0.0);
        for ends in [asked(-1.0), Asked { stops: true, ..default() }] {
            grip.cruise = Some(0.6);
            by_keys(&mut grip, ends, 50.0);
            assert_eq!(ahead(by_keys(&mut grip, asked(0.0), 51.0)), 0.0);
        }
    }

    #[test]
    fn a_stick_flies_until_the_player_stops_or_aims() {
        let (mut grip, mut stick) = (Grip::default(), Vec2::new(0.0, -0.8));
        assert!(matches!(by_stick(&mut grip, &mut stick, asked(0.0), false), Steer::Tilt { ahead, .. } if ahead > 0.4));
        // Aiming hovers, and the helicopter goes on hovering until the stick moves again.
        for (ask, aims) in [(asked(0.0), true), (Asked { stops: true, ..default() }, false)] {
            stick = Vec2::new(0.3, -0.8);
            by_stick(&mut grip, &mut stick, asked(0.0), false);
            assert_eq!(by_stick(&mut grip, &mut stick, ask, aims), Steer::Speed { ahead: 0.0, aside: 0.0 });
            assert_eq!((stick, by_stick(&mut grip, &mut stick, asked(0.0), false)), (Vec2::ZERO, Steer::Speed { ahead: 0.0, aside: 0.0 }));
        }
        stick = Vec2::new(0.5, 0.0);
        assert!(matches!(by_stick(&mut grip, &mut stick, asked(0.0), false), Steer::Tilt { aside, .. } if aside > 0.2));
        // Keys stand in for the stick.
        stick = Vec2::ZERO;
        assert_eq!(by_stick(&mut grip, &mut stick, Asked { ahead: 1.0, aside: -1.0, ..default() }, false), Steer::Tilt { ahead: 1.0, aside: -1.0 });
    }
}
