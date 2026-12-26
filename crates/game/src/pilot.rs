//! Mouse and keyboard for the unit of the player. In an aircraft the mouse is the stick; on a ship and in a vehicle it turns the view, which guns follow.

use crate::combat::target;
use crate::hud::{Show, landing_speed};
use crate::models::Posts;
use crate::place::{Phase, Screen, Stage};
use crate::session::{Scripted, Session, Tick, begin, boarded};
use crate::settings::Settings;
use crate::view::View;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowFocused};
use kazakiri_data::unit::Motion;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Controls, Defence, Drive, Kind, Order};
use kazakiri_terrain::Terrain;

/// Kind of controls and displays that a unit has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Handling {
    #[default]
    Aircraft,
    Ship,
    Vehicle,
}

impl Handling {
    pub fn of(kind: &Kind) -> Handling {
        match kind.def.motion {
            Motion::Ship(_) => Handling::Ship,
            Motion::Vehicle(_) => Handling::Vehicle,
            _ => Handling::Aircraft,
        }
    }
}

/// What the hands of the player hold.
#[derive(Resource, Default)]
pub struct Hands {
    pub handling: Handling,
    pub controls: Controls,
    /// Stick held by the mouse: X to the right, Y toward the pilot, within a circle of radius 1.
    pub stick: Vec2,
    /// Controls of a ship or a vehicle.
    pub drive: Drive,
    /// A vehicle keeps the speed that it had before the player came, until a key moves it.
    rolls_on: bool,
    /// Horizontal course on which the automatic pilot holds an aircraft that the player has just taken over, until the stick is moved.
    pub held: Option<DVec3>,
    /// The mouse belongs to the game.
    pub captured: bool,
    /// The left button was pressed in this frame while the mouse already belonged to the game.
    pub fires: bool,
    /// The left button has been held since such a press.
    pub holds: bool,
}

pub struct PilotPlugin;

impl Plugin for PilotPlugin {
    fn build(&self, app: &mut App) {
        let human = not(resource_exists::<Scripted>);
        app.init_resource::<Hands>()
            .add_systems(OnEnter(Screen::Mission), take_seat.after(begin))
            .add_systems(Tick, take_seat.run_if(boarded))
            .add_systems(OnEnter(Phase::Running), take_mouse.run_if(human.clone()))
            .add_systems(OnExit(Phase::Running), release_mouse)
            .add_systems(Update, (change_seat, capture_mouse, look, fly, drive).chain().in_set(PilotSet).in_set(Stage::Input).run_if(human));
    }
}

/// Everything that the hands do, before weapons are used.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PilotSet;

/// Takes the controls of the player's unit as they stand. The fire control of a vehicle leaves the guns to the player.
fn take_seat(mut hands: ResMut<Hands>, mut session: Option<ResMut<Session>>) {
    let captured = hands.captured;
    let Some(unit) = session.as_ref().and_then(|s| s.player()) else {
        *hands = Hands::default();
        return;
    };
    let id = unit.id;
    // The direction in which an automatic pilot was flying ends with it.
    let controls = Controls { aim: None, ..unit.controls.clone() };
    // At the start of a mission an aircraft flies straight anyway.
    let flies = session.as_ref().is_some_and(|s| s.time() > 0.0) && unit.flight().is_some_and(|s| !s.on_wheels);
    let held = flies.then(|| unit.forward().with_y(0.0).normalize_or(DVec3::NEG_Z));
    *hands = Hands { handling: Handling::of(&unit.kind), controls, drive: unit.drive, rolls_on: true, held, captured, ..default() };
    if hands.handling == Handling::Vehicle
        && let Some(session) = &mut session
    {
        session.order(id, Order::Defend(Defence::Hold));
    }
}

/// Goes to the next unit that the player may take over, or back.
fn change_seat(keys: Res<ButtonInput<KeyCode>>, mut session: ResMut<Session>) {
    if keys.just_pressed(KeyCode::KeyN)
        && let Some(seat) = session.seat(if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) { -1 } else { 1 })
    {
        session.board(seat);
    }
}

fn grab(cursor: &mut CursorOptions, captured: bool) {
    let mode = if captured { CursorGrabMode::Locked } else { CursorGrabMode::None };
    if cursor.grab_mode != mode {
        cursor.grab_mode = mode;
        cursor.visible = !captured;
    }
}

/// Holds the mouse from the start. A player who has gone to another window meanwhile finds the mission paused.
fn take_mouse(mut hands: ResMut<Hands>, mut phase: ResMut<NextState<Phase>>, window: Option<Single<(&Window, &mut CursorOptions), With<PrimaryWindow>>>) {
    if let Some(window) = window {
        let (window, mut cursor) = window.into_inner();
        hands.captured = window.focused;
        grab(&mut cursor, hands.captured);
        if !window.focused {
            phase.set(Phase::Paused);
        }
    }
}

/// Lets go of the mouse. A button that comes up in another window is never reported, so that all of them count as released.
fn release_mouse(mut hands: ResMut<Hands>, mut buttons: ResMut<ButtonInput<MouseButton>>, cursor: Option<Single<&mut CursorOptions, With<PrimaryWindow>>>) {
    (hands.captured, hands.fires, hands.holds) = (false, false, false);
    buttons.release_all();
    if let Some(mut cursor) = cursor {
        grab(&mut cursor, false);
    }
}

fn capture_mouse(mut hands: ResMut<Hands>, keys: Res<ButtonInput<KeyCode>>, buttons: Res<ButtonInput<MouseButton>>, mut focus: MessageReader<WindowFocused>, mut phase: ResMut<NextState<Phase>>, mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>) {
    let left = focus.read().any(|f| !f.focused);
    if keys.just_pressed(KeyCode::Escape) || left {
        phase.set(Phase::Paused);
    }
    let pressed = buttons.just_pressed(MouseButton::Left);
    hands.fires = pressed && hands.captured;
    hands.holds = hands.fires || (hands.holds && buttons.pressed(MouseButton::Left));
    hands.captured |= pressed;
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

/// Difference of two keys, or `None` while neither is held.
fn axis(keys: &ButtonInput<KeyCode>, plus: KeyCode, minus: KeyCode) -> Option<f64> {
    let held = |k: KeyCode| keys.pressed(k) as u8 as f64;
    keys.any_pressed([plus, minus]).then_some(held(plus) - held(minus))
}

/// Settings of the engine telegraph of a ship as shares of the highest speed, from full astern to flank speed.
pub const TELEGRAPH: [f64; 8] = [-1.0, -0.5, 0.0, 0.2, 0.4, 0.6, 0.8, 1.0];

/// The setting of the telegraph that is nearest to a share of the highest speed.
pub fn notch(throttle: f64) -> usize {
    let far = |i: &usize| (TELEGRAPH[*i] - throttle).abs();
    (0..TELEGRAPH.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
}

/// The next setting of the telegraph above or below a share of the highest speed.
fn move_telegraph(throttle: f64, up: bool) -> f64 {
    const NEAR: f64 = 0.01;
    let next = if up { TELEGRAPH.iter().find(|t| **t > throttle + NEAR) } else { TELEGRAPH.iter().rev().find(|t| **t < throttle - NEAR) };
    next.copied().unwrap_or(throttle)
}

/// What an automatic defence may do after the key has been pressed once more.
fn next_defence(defence: Defence) -> Defence {
    match defence {
        Defence::Free => Defence::Target,
        Defence::Target => Defence::Hold,
        Defence::Hold => Defence::Free,
    }
}

fn drive(keys: Res<ButtonInput<KeyCode>>, mut hands: ResMut<Hands>, mut session: ResMut<Session>) {
    let Some(unit) = session.player().filter(|u| u.alive()) else { return };
    let (id, defence) = (unit.id, unit.defence);
    let turn = axis(&keys, KeyCode::KeyD, KeyCode::KeyA).unwrap_or(0.0);
    match hands.handling {
        Handling::Aircraft => return,
        Handling::Ship => {
            let mut throttle = hands.drive.throttle;
            for (key, up) in [(KeyCode::KeyW, true), (KeyCode::KeyS, false)] {
                if keys.just_pressed(key) {
                    throttle = move_telegraph(throttle, up);
                }
            }
            hands.drive = Drive { throttle, turn, brake: false };
            if keys.just_pressed(KeyCode::KeyB) {
                session.order(id, Order::Defend(next_defence(defence)));
            }
        }
        Handling::Vehicle => {
            hands.rolls_on &= !keys.any_pressed([KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD, KeyCode::KeyB]);
            if !hands.rolls_on {
                hands.drive = Drive { throttle: axis(&keys, KeyCode::KeyW, KeyCode::KeyS).unwrap_or(0.0), turn, brake: keys.pressed(KeyCode::KeyB) };
            }
        }
    }
    session.order(id, Order::Drive(hands.drive));
}

/// Part of the travel of the stick that ends the automatic flight after a change of the seat.
const NUDGE: f32 = 0.06;
/// Height in metres above the ground that the automatic flight keeps, and time in seconds that it looks ahead.
const CLEARANCE: f64 = 250.0;
const FORESIGHT: usize = 30;
/// Indicated speed, relative to that of the approach, below which it gives full dry power.
const SAFE: f64 = 1.5;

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

fn fly(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, mut session: ResMut<Session>, mut hands: ResMut<Hands>) {
    if hands.handling != Handling::Aircraft {
        return;
    }
    let Some(unit) = session.player() else { return };
    let on_wheels = unit.flight().is_some_and(|s| s.on_wheels);
    let steers = hands.stick.length() > NUDGE || keys.any_pressed([KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD, KeyCode::KeyQ, KeyCode::KeyE]);
    hands.held = hands.held.filter(|_| !steers && !on_wheels);
    let aim = hands.held.map(|course| level_flight(&session.world.terrain, unit.position, course, unit.velocity.length()));
    let slow = unit.flight().zip(unit.kind.aircraft.as_ref()).is_some_and(|(s, craft)| s.indicated_speed() < SAFE * landing_speed(craft));
    let (pitch, roll) = stick_commands(hands.stick);
    let c = &mut hands.controls;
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
    c.lever = move_lever(c.lever, push as f64, keys.any_just_pressed(MORE) || keys.any_just_pressed(LESS), time.delta_secs_f64());
    c.pitch = axis(&keys, KeyCode::KeyS, KeyCode::KeyW).or(Some(pitch));
    c.roll = axis(&keys, KeyCode::KeyD, KeyCode::KeyA).or(Some(roll));
    c.yaw = axis(&keys, KeyCode::KeyE, KeyCode::KeyQ).unwrap_or(0.0);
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

/// Movement of the wheel in lines.
pub fn wheel(scroll: &AccumulatedMouseScroll) -> f32 {
    if scroll.unit == MouseScrollUnit::Line { scroll.delta.y } else { scroll.delta.y / 40.0 }
}

/// Turns the view and moves the stick.
fn look(
    keys: Res<ButtonInput<KeyCode>>, (motion, scroll, buttons): (Res<AccumulatedMouseMotion>, Res<AccumulatedMouseScroll>, Res<ButtonInput<MouseButton>>), time: Res<Time>, settings: Res<Settings>, session: Res<Session>, posts: Res<Posts>, show: Res<Show>, mut view: ResMut<View>,
    mut hands: ResMut<Hands>,
) {
    let lines = wheel(&scroll);
    let delta = if hands.captured { motion.delta } else { Vec2::ZERO };
    let right = buttons.pressed(MouseButton::Right);
    let cockpit = view.cockpit ^ keys.just_pressed(KeyCode::KeyV);
    if cockpit != view.cockpit {
        (view.at_panel, view.bent, view.closeness) = (false, 0.0, 1.0);
    } else if keys.just_pressed(KeyCode::KeyZ) && view.has_instruments(&session) {
        view.at_panel = !view.at_panel;
    }
    view.bend(time.delta_secs());
    let magnified = view.free && right && hands.captured;
    if (cockpit, magnified) != (view.cockpit, view.magnified) {
        let opened = magnified && !view.magnified;
        view.move_eye(&session, &posts, |v| (v.cockpit, v.magnified) = (cockpit, magnified));
        // The sight opens on the chosen target.
        if opened && let Some(contact) = session.player().and_then(|u| target(&session, u)) {
            view.face(contact.at(session.time()), &session, &posts);
        }
    }
    // The wheel belongs to the large tactical display while it is open, except in the sight.
    if view.magnified || !show.large_map {
        view.zoom(lines);
    }
    if view.free {
        let slower = if view.magnified { view.power } else { 1.0 };
        view.turn(delta * settings.aim_speed / slower);
    } else if right {
        view.turn(delta * settings.look_speed);
    } else {
        view.look = Vec2::new(view.look.x % std::f32::consts::TAU, view.look.y) * (-8.0 * time.delta_secs()).exp();
        hands.stick = push_stick(hands.stick, delta, settings.stick_travel);
    }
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
    fn telegraph_moves_one_setting_at_a_time_from_any_speed() {
        assert_eq!((move_telegraph(0.0, true), move_telegraph(0.0, false)), (0.2, -0.5));
        assert_eq!((move_telegraph(1.0, true), move_telegraph(-1.0, false)), (1.0, -1.0));
        // A ship that was taken over at an odd speed keeps it until the first key.
        assert_eq!((move_telegraph(0.53, true), move_telegraph(0.53, false)), (0.6, 0.4));
        assert_eq!((move_telegraph(0.395, true), notch(0.395)), (0.6, 4), "a speed that is nearly reached counts as reached");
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
