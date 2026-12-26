//! Mouse and keyboard for the unit of the player. The mouse is the stick.

use crate::place::{Screen, Stage};
use crate::session::{Scripted, Session, begin};
use crate::settings::Settings;
use crate::view::View;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use kazakiri_sim::{Controls, Order};

/// What the hands of the player hold.
#[derive(Resource, Default)]
pub struct Hands {
    pub controls: Controls,
    /// Stick held by the mouse: X to the right, Y toward the pilot, within a circle of radius 1.
    pub stick: Vec2,
    /// The mouse belongs to the game.
    pub captured: bool,
}

pub struct PilotPlugin;

impl Plugin for PilotPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hands>()
            .add_systems(OnEnter(Screen::Mission), take_seat.after(begin))
            .add_systems(OnExit(Screen::Mission), release_mouse)
            .add_systems(Update, (capture_mouse, keys, mouse, send).chain().in_set(Stage::Input).run_if(not(resource_exists::<Scripted>)));
    }
}

fn take_seat(mut hands: ResMut<Hands>, session: Option<Res<Session>>) {
    let controls = session.as_ref().and_then(|s| s.player()).map(|u| u.controls.clone()).unwrap_or_default();
    *hands = Hands { controls, stick: Vec2::ZERO, captured: true };
}

fn grab(cursor: &mut CursorOptions, captured: bool) {
    let mode = if captured { CursorGrabMode::Locked } else { CursorGrabMode::None };
    if cursor.grab_mode != mode {
        cursor.grab_mode = mode;
        cursor.visible = !captured;
    }
}

fn release_mouse(cursor: Option<Single<&mut CursorOptions, With<PrimaryWindow>>>) {
    if let Some(mut cursor) = cursor {
        grab(&mut cursor, false);
    }
}

fn capture_mouse(mut hands: ResMut<Hands>, keys: Res<ButtonInput<KeyCode>>, buttons: Res<ButtonInput<MouseButton>>, mut screen: ResMut<NextState<Screen>>, window: Single<(&Window, &mut CursorOptions), With<PrimaryWindow>>) {
    let (window, mut cursor) = window.into_inner();
    if keys.just_pressed(KeyCode::Escape) {
        if hands.captured {
            hands.captured = false;
        } else {
            screen.set(Screen::Menu);
        }
    }
    if buttons.just_pressed(MouseButton::Left) {
        hands.captured = true;
    }
    if !window.focused {
        hands.captured = false;
    }
    grab(&mut cursor, hands.captured);
}

/// Moves the stick by a movement of the mouse. It stays where it is left.
fn push_stick(stick: Vec2, delta: Vec2, travel: f32) -> Vec2 {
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

fn keys(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, session: Res<Session>, mut hands: ResMut<Hands>, mut view: ResMut<View>) {
    let held = |k: KeyCode| keys.pressed(k) as u8 as f64;
    let axis = |plus: KeyCode, minus: KeyCode| (keys.pressed(plus) || keys.pressed(minus)).then_some(held(plus) - held(minus));
    if keys.just_pressed(KeyCode::KeyV) {
        view.cockpit = !view.cockpit;
    }
    let on_wheels = session.player().and_then(|u| u.flight()).is_some_and(|s| s.on_wheels);
    let c = &mut hands.controls;
    if keys.just_pressed(KeyCode::KeyG) {
        c.gear = !c.gear;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        c.flaps = !c.flaps;
    }
    c.brake = keys.pressed(KeyCode::KeyB) || (on_wheels && c.lever < 0.02);
    let push = held(KeyCode::ShiftLeft) - held(KeyCode::ControlLeft);
    c.lever = move_lever(c.lever, push, keys.just_pressed(KeyCode::ShiftLeft) || keys.just_pressed(KeyCode::ControlLeft), time.delta_secs_f64());
    c.pitch = axis(KeyCode::KeyS, KeyCode::KeyW);
    c.roll = axis(KeyCode::KeyD, KeyCode::KeyA);
    c.yaw = held(KeyCode::KeyE) - held(KeyCode::KeyQ);
}

fn mouse(motion: Res<AccumulatedMouseMotion>, scroll: Res<AccumulatedMouseScroll>, buttons: Res<ButtonInput<MouseButton>>, time: Res<Time>, settings: Res<Settings>, mut view: ResMut<View>, mut hands: ResMut<Hands>) {
    let lines = if scroll.unit == MouseScrollUnit::Line { scroll.delta.y } else { scroll.delta.y / 40.0 };
    view.distance = (view.distance * (1.0 - lines * 0.1)).clamp(14.0, 160.0);
    let delta = if hands.captured { motion.delta } else { Vec2::ZERO };
    if buttons.pressed(MouseButton::Right) {
        let look = view.look - delta * settings.look_speed;
        view.look = Vec2::new(look.x, look.y.clamp(-1.4, 1.4));
    } else {
        view.look = Vec2::new(view.look.x % std::f32::consts::TAU, view.look.y) * (-8.0 * time.delta_secs()).exp();
        hands.stick = push_stick(hands.stick, delta, settings.stick_travel);
    }
    let (pitch, roll) = stick_commands(hands.stick);
    hands.controls.pitch = hands.controls.pitch.or(Some(pitch));
    hands.controls.roll = hands.controls.roll.or(Some(roll));
}

fn send(hands: Res<Hands>, mut session: ResMut<Session>) {
    let player = session.world.player();
    session.order(player, Order::Fly(hands.controls.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
