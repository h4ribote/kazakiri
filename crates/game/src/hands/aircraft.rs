//! Stick, power lever and pedals of an aircraft.

use super::landing::hand_over;
use super::{Handling, Hands, axis};
use crate::session::Session;
use bevy::prelude::*;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Controls, Order};
use kazakiri_terrain::Terrain;

/// Part of the travel of the stick that ends an automatic flight, or the hover of a helicopter.
pub(super) const NUDGE: f32 = 0.06;
/// Height in metres above the ground that the automatic flight keeps, and time in seconds that it looks ahead.
const CLEARANCE: f64 = 250.0;
const FORESIGHT: usize = 30;
/// Indicated speed, relative to that of the approach, below which it gives full dry power.
const SAFE: f64 = 1.5;

/// Moves the stick by a movement of the mouse. It stays where it is left.
pub(super) fn push_stick(stick: Vec2, delta: Vec2, travel: f32) -> Vec2 {
    (stick + delta / travel).clamp_length_max(1.0)
}

/// Pitch and roll commands of the stick. The middle of the travel is less sensitive than its ends.
fn stick_commands(stick: Vec2) -> (f64, f64) {
    let soft = |v: f32| (v * (0.35 + 0.65 * v.abs())) as f64;
    (soft(stick.y), soft(stick.x))
}

/// Moves the power lever. It stops at full dry power, and only a fresh press goes on to reheat or leaves it.
fn move_lever(lever: f64, push: f64, fresh: bool, dt: f64) -> f64 {
    const DRY: f64 = 1.0;
    const REHEAT: f64 = 1.1;
    let speed = 0.55;
    match (lever > DRY, push) {
        (_, 0.0) => lever,
        (false, p) if p > 0.0 && fresh && lever > DRY - 1e-6 => REHEAT,
        (false, p) => (lever + p * speed * dt).clamp(0.0, DRY),
        (true, p) if p < 0.0 && fresh => DRY,
        (true, _) => lever,
    }
}

/// Direction of a level flight along a course, or upward as far as the land ahead demands it.
fn level_flight(terrain: &Terrain, from: DVec3, course: DVec3, speed: f64) -> DVec3 {
    let slope = |seconds: usize| {
        let way = seconds as f64 * speed.max(50.0);
        let p = from + course * way;
        (terrain.surface(p.x, p.z) + CLEARANCE - from.y) / way
    };
    let steepest = (1..=FORESIGHT).map(slope).fold(0.0, f64::max);
    (course + DVec3::Y * steepest.min(0.5)).normalize()
}

pub(super) fn fly(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, mut session: ResMut<Session>, mut hands: ResMut<Hands>) {
    if hands.handling != Handling::Aircraft || hand_over(&keys, &mut hands, &mut session) {
        return;
    }
    let Some(unit) = session.player() else { return };
    let on_wheels = unit.grounded();
    let steers = hands.stick.length() > NUDGE || keys.any_pressed([KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD, KeyCode::KeyQ, KeyCode::KeyE]);
    hands.held = hands.held.filter(|_| !steers && !on_wheels);
    let aim = hands.held.map(|course| level_flight(&session.world.terrain, unit.position, course, unit.velocity.length()));
    let Some((state, craft)) = unit.flight().zip(unit.kind.aircraft.as_ref()) else { return };
    let slow = state.indicated_speed() < SAFE * craft.approach_speed(state.mass(craft));
    let stick = hands.stick;
    let c = &mut hands.controls;
    by_hand(&keys, time.delta_secs_f64(), stick, on_wheels, craft.full_power(), c);
    c.aim = aim;
    if aim.is_some() {
        (c.pitch, c.roll) = (None, None);
        if slow {
            c.lever = c.lever.max(1.0);
        }
    }
    let player = session.world.player();
    session.order(player, Order::Fly(hands.controls.clone()));
}

/// Moves the controls by the stick and the keys during a time in seconds, with the lever up to full power.
pub(super) fn by_hand(keys: &ButtonInput<KeyCode>, seconds: f64, stick: Vec2, on_wheels: bool, full: f64, c: &mut Controls) {
    let (pitch, roll) = stick_commands(stick);
    if keys.just_pressed(KeyCode::KeyG) {
        c.gear = !c.gear;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        c.flaps = !c.flaps;
    }
    c.brake = keys.pressed(KeyCode::KeyB) || (on_wheels && c.lever < 0.02);
    const MORE: [KeyCode; 2] = [KeyCode::ShiftLeft, KeyCode::ShiftRight];
    const LESS: [KeyCode; 2] = [KeyCode::ControlLeft, KeyCode::ControlRight];
    let push = keys.any_pressed(MORE) as i8 - keys.any_pressed(LESS) as i8;
    c.lever = move_lever(c.lever, push as f64, keys.any_just_pressed(MORE) || keys.any_just_pressed(LESS), seconds).min(full);
    c.pitch = axis(keys, KeyCode::KeyS, KeyCode::KeyW).or(Some(pitch));
    c.roll = axis(keys, KeyCode::KeyD, KeyCode::KeyA).or(Some(roll));
    c.yaw = axis(keys, KeyCode::KeyE, KeyCode::KeyQ).unwrap_or(0.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::Library;
    use kazakiri_sim::{Kinds, State, trial};

    #[test]
    fn lever_stops_at_dry_power() {
        let mut lever = 0.0;
        for i in 0..600 {
            lever = move_lever(lever, 1.0, i == 0, 1.0 / 60.0);
        }
        assert_eq!(lever, 1.0);
        lever = move_lever(lever, 1.0, true, 1.0 / 60.0);
        assert_eq!(lever, 1.1);
        assert_eq!(move_lever(lever, 1.0, false, 0.1), 1.1);
        lever = move_lever(lever, -1.0, true, 1.0 / 60.0);
        assert_eq!(lever, 1.0);
        assert!(move_lever(lever, -1.0, false, 0.1) < 1.0);
        assert_eq!(move_lever(0.4, 0.0, false, 0.1), 0.4);
    }

    #[test]
    fn stick_stays_put_and_is_soft_in_the_middle() {
        let half = push_stick(Vec2::ZERO, Vec2::new(0.0, 165.0), 330.0);
        assert_eq!(push_stick(half, Vec2::ZERO, 330.0), half);
        assert_eq!(push_stick(half, Vec2::new(0.0, 9000.0), 330.0), Vec2::Y);
        assert!(stick_commands(half).0 < 0.4 && stick_commands(Vec2::Y).0 == 1.0);
    }

    #[test]
    fn automatic_flight_climbs_only_over_land() {
        let session = crate::session::tests::flight();
        let terrain = &session.world.terrain;
        let sea = level_flight(terrain, DVec3::new(-30_000.0, 600.0, 30_000.0), DVec3::NEG_X, 200.0);
        assert_eq!(sea, DVec3::NEG_X);
        // The main island rises in the east.
        let from = DVec3::new(-3000.0, 100.0, 0.0);
        let mut at = from;
        for _ in 0..60 {
            at += level_flight(terrain, at, DVec3::X, 200.0) * 200.0;
            assert!(at.y > terrain.surface(at.x, at.z) + 60.0, "{at}");
        }
        assert!(at.y > from.y + 100.0, "{at}");
    }

    #[test]
    fn mouse_moves_the_aircraft_like_a_stick() {
        let library = Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        let craft = kinds.get(&"std:interceptor".into()).unwrap().aircraft.as_ref().unwrap();
        let fly = |delta: Vec2| {
            let mut s = State::airborne(craft, DVec3::new(0.0, 3000.0, 0.0), DVec3::NEG_Z * 200.0);
            let (pitch, roll) = stick_commands(push_stick(Vec2::ZERO, delta, 330.0));
            trial::fly(craft, &mut s, &mut Controls { pitch: Some(pitch), roll: Some(roll), lever: 0.8, gear: false, ..default() }, 1.0, |_, _| {});
            (s.forward().y, (s.attitude * DVec3::X).y)
        };
        let (level, _) = fly(Vec2::ZERO);
        // The screen counts downward, so a mouse pulled toward the pilot moves by a positive amount.
        assert!(fly(Vec2::new(0.0, 200.0)).0 > level + 0.1 && fly(Vec2::new(0.0, -200.0)).0 < level - 0.1);
        assert!(fly(Vec2::new(200.0, 0.0)).1 < -0.3 && fly(Vec2::new(-200.0, 0.0)).1 > 0.3);
    }
}
