//! Mouse and keyboard for the unit of the player. In an aircraft the mouse is the stick; on a ship and in a vehicle it turns the view, which guns follow; in a helicopter and with a drone it does what the settings say.

mod aircraft;
mod cargo;
mod drone;
mod helicopter;
mod landing;
mod ship;
mod vehicle;

pub use cargo::{ANOTHER, Passage, passage};
pub use ship::{TELEGRAPH, notch};

use crate::atlas::Atlas;
use crate::combat::target;
use crate::hud::Show;
use crate::models::Posts;
use crate::place::{Phase, Screen, Stage};
use crate::session::{Scripted, Session, Tick, begin, boarded};
use crate::settings::{Piloting, Settings};
use crate::view::{Gaze, View};
use aircraft::{fly, push_stick};
use helicopter::Grip;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowFocused};
use kazakiri_data::unit::Motion;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Controls, Course, Defence, Drive, Kind, Order};

/// Kind of controls and displays that a unit has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Handling {
    #[default]
    Aircraft,
    /// An aircraft that a human guides from afar.
    Drone,
    /// An aircraft that a crew flies by the word of a human, who looks at the map as at the screen of a radar.
    Crew,
    Helicopter,
    Ship,
    Vehicle,
    /// A crew that stays where it is, and only looks and fires.
    Post,
}

impl Handling {
    pub fn of(kind: &Kind) -> Handling {
        match &kind.def.motion {
            Motion::Aircraft(a) if a.commanded => Handling::Crew,
            Motion::Aircraft(a) if a.remote => Handling::Drone,
            Motion::Ship(_) => Handling::Ship,
            Motion::Vehicle(_) => Handling::Vehicle,
            Motion::Helicopter(_) => Handling::Helicopter,
            Motion::Fixed(_) => Handling::Post,
            _ => Handling::Aircraft,
        }
    }

    /// Whether the mouse is the stick, if helicopters and drones are flown in a certain way.
    pub fn has_stick(self, piloting: Piloting) -> bool {
        self == Handling::Aircraft || (matches!(self, Handling::Helicopter | Handling::Drone) && piloting == Piloting::Stick)
    }

    /// Whether the unit moves through the air, so that the player needs the view ahead.
    pub fn is_in_the_air(self) -> bool {
        matches!(self, Handling::Aircraft | Handling::Drone | Handling::Crew | Handling::Helicopter)
    }

    /// The way of control that counts, given the one that the settings choose for helicopters and drones. A crew always listens to the keys.
    pub fn piloting(self, chosen: Piloting) -> Piloting {
        if self == Handling::Crew { Piloting::Keys } else { chosen }
    }
}

/// What the hands of the player hold.
#[derive(Resource, Default)]
pub struct Hands {
    pub handling: Handling,
    pub controls: Controls,
    /// Stick held by the mouse: X to the right, Y toward the pilot, within a circle of radius 1.
    pub stick: Vec2,
    /// What the pilot of a helicopter goes on doing without a key.
    pub grip: Grip,
    /// Course on which the automatic pilot flies a drone, unless the player has the stick.
    pub course: Option<Course>,
    /// Controls of a ship or a vehicle.
    pub drive: Drive,
    /// A vehicle keeps the speed that it had before the player came, until a key moves it.
    rolls_on: bool,
    /// Horizontal course on which the automatic pilot holds an aircraft that the player has just taken over, until the stick is moved.
    pub held: Option<DVec3>,
    /// The automatic pilot lands the aircraft since a time, until the player takes it back.
    pub lands: Option<f64>,
    /// The mouse belongs to the game.
    pub captured: bool,
    /// The left button was pressed in this frame while the mouse already belonged to the game.
    pub fires: bool,
    /// The left button has been held since such a press.
    pub holds: bool,
    /// The same press while the large map is open, which has the button instead of the weapons.
    pub points: bool,
}

pub struct HandsPlugin;

impl Plugin for HandsPlugin {
    fn build(&self, app: &mut App) {
        let human = not(resource_exists::<Scripted>);
        app.init_resource::<Hands>()
            .add_systems(OnEnter(Screen::Mission), take_seat.after(begin))
            .add_systems(Tick, take_seat.run_if(boarded))
            .add_systems(OnEnter(Phase::Running), take_mouse.run_if(human.clone()))
            .add_systems(OnExit(Phase::Running), release_mouse)
            .add_systems(Update, (change_seat, capture_mouse, look, fly, drive).chain().in_set(HandsSet).in_set(Stage::Input).run_if(human));
    }
}

/// Everything that the hands do, before weapons are used.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct HandsSet;

/// Takes the controls of the player's unit as they stand. The fire control of a vehicle or a post leaves the weapons to the player.
fn take_seat(mut hands: ResMut<Hands>, mut session: Option<ResMut<Session>>) {
    let captured = hands.captured;
    let Some(unit) = session.as_ref().and_then(|s| s.player()) else {
        *hands = Hands::default();
        return;
    };
    let id = unit.id;
    // The direction in which an automatic pilot was flying ends with it.
    let controls = Controls { aim: None, course: None, landing: None, ..unit.controls.clone() };
    // At the start of a mission an aircraft flies straight anyway.
    let handling = Handling::of(&unit.kind);
    let flies = session.as_ref().is_some_and(|s| s.time() > 0.0) && unit.flies() && handling == Handling::Aircraft;
    // On an approach the stick in its middle keeps the way down, which a level flight would leave.
    let comes_down = unit.flight().is_some_and(|s| s.gear > 0.5);
    let held = (flies && !comes_down).then(|| unit.forward().with_y(0.0).normalize_or(DVec3::NEG_Z));
    let orbit = session.as_ref().and_then(|s| drone::orbit(unit, &s.world)).filter(|_| handling == Handling::Crew);
    let course = orbit.or_else(|| drone::present(unit)).filter(|_| matches!(handling, Handling::Drone | Handling::Crew));
    let grip = session.as_ref().map_or_else(Grip::default, |s| Grip::of(unit, &s.world));
    *hands = Hands { handling, controls, grip, course, drive: unit.drive, rolls_on: true, held, captured, ..default() };
    if matches!(hands.handling, Handling::Vehicle | Handling::Post)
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
    (hands.captured, hands.fires, hands.holds, hands.points) = (false, false, false, false);
    buttons.release_all();
    if let Some(mut cursor) = cursor {
        grab(&mut cursor, false);
    }
}

fn capture_mouse(mut hands: ResMut<Hands>, show: Res<Show>, keys: Res<ButtonInput<KeyCode>>, buttons: Res<ButtonInput<MouseButton>>, mut focus: MessageReader<WindowFocused>, mut phase: ResMut<NextState<Phase>>, mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>) {
    let left = focus.read().any(|f| !f.focused);
    if keys.just_pressed(KeyCode::Escape) || left {
        phase.set(Phase::Paused);
    }
    let pressed = buttons.just_pressed(MouseButton::Left);
    hands.fires = pressed && hands.captured && !show.large_map;
    hands.points = pressed && hands.captured && show.large_map;
    hands.holds = hands.fires || (hands.holds && buttons.pressed(MouseButton::Left) && !show.large_map);
    hands.captured |= pressed;
    grab(&mut cursor, hands.captured);
}

/// Difference of two keys, or `None` while neither is held.
fn axis(keys: &ButtonInput<KeyCode>, plus: KeyCode, minus: KeyCode) -> Option<f64> {
    let held = |k: KeyCode| keys.pressed(k) as u8 as f64;
    keys.any_pressed([plus, minus]).then_some(held(plus) - held(minus))
}

fn drive(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, (settings, view, gaze, show, atlas): (Res<Settings>, Res<View>, Res<Gaze>, Res<Show>, Res<Atlas>), mut hands: ResMut<Hands>, mut session: ResMut<Session>) {
    let Some(unit) = session.player().filter(|u| u.alive()) else { return };
    let (id, defence) = (unit.id, unit.defence);
    let turn = axis(&keys, KeyCode::KeyD, KeyCode::KeyA).unwrap_or(0.0);
    if matches!(hands.handling, Handling::Drone | Handling::Crew | Handling::Helicopter) && landing::hand_over(&keys, &mut hands, &mut session) {
        return;
    }
    match hands.handling {
        Handling::Aircraft => return,
        Handling::Drone | Handling::Crew => {
            // On the open map a crew circles around the cursor.
            let on_map = show.large_map && hands.handling == Handling::Crew;
            let place = if on_map { atlas.place() } else { gaze.0 };
            return drone::steer(&keys, time.delta_secs_f64(), (view.magnified, place, on_map),hands.handling.piloting(settings.helicopter), &mut hands, &mut session);
        }
        Handling::Helicopter => {
            cargo::pass(&keys, &mut session);
            return helicopter::steer(&keys, view.magnified, &settings, &mut hands, &mut session);
        }
        Handling::Ship => {
            cargo::pass(&keys, &mut session);
            ship::steer(&keys, &mut hands, &mut session, (id, defence), turn);
            ship::dive(&keys, &mut session);
        }
        Handling::Vehicle => {
            cargo::pass(&keys, &mut session);
            vehicle::unfold(&keys, &mut session);
            vehicle::steer(&keys, &mut hands, turn);
        }
        Handling::Post => cargo::pass(&keys, &mut session),
    }
    session.order(id, Order::Drive(hands.drive));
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
    let magnified = view.free && right && hands.captured && !show.large_map;
    if (cockpit, magnified) != (view.cockpit, view.magnified) {
        let opened = magnified && !view.magnified;
        view.move_eye(&session, &posts, |v| (v.cockpit, v.magnified) = (cockpit, magnified));
        // The sight opens on the chosen target.
        if opened && let Some(contact) = session.player().and_then(|u| target(&session, u)) {
            view.face(contact.at(session.time()), &session, &posts);
        }
    }
    // The wheel belongs to the large map while it is open, and so does the mouse, except as the stick.
    if !show.large_map {
        view.zoom(lines);
    }
    let by_stick = hands.handling.has_stick(settings.helicopter);
    // The camera of a drone stays on the place that it shows until the mouse moves it, and any other view turns with the unit.
    let stays = hands.handling == Handling::Drone && (view.magnified || (view.cockpit && !by_stick));
    view.go_along(&session, !stays);
    if !stays || delta != Vec2::ZERO && !show.large_map {
        view.anchor = None;
    }
    if show.large_map && (right || !by_stick) {
        return;
    }
    if by_stick && view.free && !right {
        // The view stays behind the helicopter or on its nose, so that the mouse is free for the stick.
        view.look_ahead(time.delta_secs());
        hands.stick = push_stick(hands.stick, delta, settings.stick_travel);
    } else if view.free {
        let slower = if view.magnified { view.power } else { 1.0 };
        view.turn(delta * settings.aim_speed / slower);
        if stays && view.anchor.is_none() {
            view.stay(&session, &posts);
        }
    } else if right {
        view.turn(delta * settings.look_speed);
    } else {
        view.look = Vec2::new(view.look.x % std::f32::consts::TAU, view.look.y) * (-8.0 * time.delta_secs()).exp();
        hands.stick = push_stick(hands.stick, delta, settings.stick_travel);
    }
}
