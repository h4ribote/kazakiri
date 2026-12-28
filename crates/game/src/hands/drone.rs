//! Controls of a drone in two ways: keys that give its automatic pilot a course, a height and a speed while the mouse moves the camera, or the mouse as a stick. The crew of an aircraft that a human commands listens to the same keys.

use super::aircraft::{NUDGE, by_hand};
use super::{Hands, axis};
use crate::session::Session;
use crate::settings::Piloting;
use bevy::prelude::*;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::pilot::orbit_radius;
use kazakiri_sim::{Aircraft, Controls, Course, Order, State, Unit, Way, World};
use std::f64::consts::TAU;

/// Turn of the course in radians per second while a key is held, farthest that it runs ahead of the drone, which is enough for its quickest turn, and time in seconds in which a key leads through all speeds.
const TURNING: f64 = 0.5;
const LEAD: f64 = 0.4;
const THROUGH: f64 = 5.0;
/// Change of the altitude in m/s while a key is held, and farthest that it runs ahead of the drone.
const CLIMBING: f64 = 40.0;
const AHEAD: f64 = 400.0;
/// Farthest that the course of a crew runs ahead, which carries out an order long after the key has come up, and change of its altitude in m/s while a key is held.
const ORDERED_TURN: f64 = 3.0;
const ORDERED_CLIMB: f64 = 800.0;
/// Lowest height above the ground and highest altitude that a human can ask for.
const LOWEST: f64 = 60.0;
const HIGHEST: f64 = 8000.0;
/// Smallest and largest radius of a circle around the place that the camera shows.
const CIRCLES: [f64; 2] = [300.0, 3000.0];
/// Distance in metres up to which two places on the map count as the same.
const SAME: f64 = 1000.0;
/// Speeds that a human can ask for, relative to that of the approach and to the highest one, and the usual one relative to the latter.
const SLOWEST: f64 = 1.3;
const FASTEST: f64 = 0.95;
const USUAL: f64 = 0.7;

/// What the keys ask of the automatic pilot.
#[derive(Clone, Copy, Default)]
struct Asked {
    /// Turn to the right, climb and more speed, from -1 to 1.
    turn: f64,
    climb: f64,
    faster: f64,
}

/// Lowest and highest speed of a drone in level flight.
fn speeds(craft: &Aircraft, state: &State) -> [f64; 2] {
    let sound = kazakiri_sim::air::at(0.0).sound;
    [SLOWEST * craft.approach_speed(state.mass(craft)), FASTEST * craft.spec.performance.dry_speed.at(sound)]
}

/// Clockwise angle from north of the way that a drone flies.
fn track(state: &State) -> f64 {
    let v = if state.velocity.with_y(0.0).length() > 5.0 { state.velocity } else { state.forward() };
    v.x.atan2(-v.z).rem_euclid(TAU)
}

/// The course on which a drone flies already. One on the ground stays there until it is asked to climb.
pub fn present(unit: &Unit) -> Option<Course> {
    let (state, craft) = (unit.flight()?, unit.kind.aircraft.as_ref()?);
    let [low, high] = speeds(craft, state);
    let speed = if state.on_wheels { USUAL * high } else { state.velocity.length() };
    Some(Course { way: Way::Heading(track(state)), altitude: state.position.y, speed: speed.clamp(low, high) })
}

/// The circle around a zone on which the orders of a unit in the air keep it.
pub fn orbit(unit: &Unit, world: &World) -> Option<Course> {
    let given = &unit.orders.given;
    let zone = world.mission().mission.zones.get(given.orbit.as_ref()?).filter(|_| given.route.is_none() && unit.flies())?;
    let (course, (x, z)) = (present(unit)?, zone.at.xz());
    Some(Course { way: Way::Around { center: DVec2::new(x, z), radius: orbit_radius(*zone.radius, course.speed) }, ..course })
}

/// Changes a course by what the keys ask during a time in seconds. It never runs far ahead of a drone, so that letting go of a key ends the change soon. A crew goes on until it has done what it was told.
fn change(course: Course, asked: Asked, seconds: f64, state: &State, craft: &Aircraft, ground: f64) -> Course {
    let Course { mut way, mut altitude, speed } = course;
    let (lead_most, climbing, ahead) = if craft.spec.commanded { (ORDERED_TURN, ORDERED_CLIMB, HIGHEST) } else { (LEAD, CLIMBING, AHEAD) };
    if asked.turn != 0.0 {
        let now = track(state);
        let wanted = if let Way::Heading(h) = way { h } else { now };
        let lead = (wanted - now + TAU * 1.5).rem_euclid(TAU) - TAU / 2.0;
        way = Way::Heading((now + (lead + asked.turn * TURNING * seconds).clamp(-lead_most, lead_most)).rem_euclid(TAU));
    }
    if asked.climb != 0.0 {
        let floor = if state.on_wheels { state.position.y } else { ground + LOWEST };
        altitude = (altitude + asked.climb * climbing * seconds).clamp(state.position.y - ahead, state.position.y + ahead).clamp(floor, HIGHEST.max(floor));
    }
    let [low, high] = speeds(craft, state);
    Course { way, altitude, speed: (speed + asked.faster * (high - low) / THROUGH * seconds).clamp(low, high) }
}

/// Circle around a place at the distance that the drone has now, or straight on if it circles already. A place chosen on the map ends only the circle around itself.
fn circle(course: Course, state: &State, place: DVec3, on_map: bool) -> Course {
    let way = match course.way {
        Way::Around { center, .. } if !on_map || center.distance(DVec2::new(place.x, place.z)) < SAME => Way::Heading(track(state)),
        _ => {
            let off = (place - state.position).with_y(0.0).length();
            Way::Around { center: DVec2::new(place.x, place.z), radius: orbit_radius(off.clamp(CIRCLES[0], CIRCLES[1]), course.speed) }
        }
    };
    Course { way, ..course }
}

/// Flies the drone, or tells a crew how to fly. While the player aims, the automatic pilot has it in both ways.
pub(super) fn steer(keys: &ButtonInput<KeyCode>, seconds: f64, (aims, place, on_map): (bool, DVec3, bool), piloting: Piloting, hands: &mut Hands, session: &mut Session) {
    let Some(unit) = session.player() else { return };
    let (Some(state), Some(craft)) = (unit.flight(), &unit.kind.aircraft) else { return };
    let ground = session.world.terrain.surface(state.position.x, state.position.z);
    let of = |plus, minus| axis(keys, plus, minus).unwrap_or(0.0);
    let circles = keys.just_pressed(KeyCode::KeyB) && !state.on_wheels;
    let push = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) as i8 - keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) as i8;
    let asked = if piloting == Piloting::Stick {
        let steers = hands.stick.length() > NUDGE || keys.any_pressed([KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD]);
        if aims || circles {
            hands.stick = Vec2::ZERO;
            hands.course = hands.course.or_else(|| present(unit));
        } else if hands.course.is_some() && (steers || state.on_wheels) {
            // The hand goes on where the automatic pilot has left the lever.
            hands.course = None;
            hands.controls = Controls { aim: None, course: None, landing: None, ..unit.controls.clone() };
        }
        // The keys of the power lever ask the automatic pilot for more or less speed.
        Asked { faster: push as f64, ..default() }
    } else {
        hands.course = hands.course.or_else(|| present(unit));
        Asked { turn: of(KeyCode::KeyD, KeyCode::KeyA), climb: push as f64, faster: of(KeyCode::KeyW, KeyCode::KeyS) }
    };
    hands.course = hands.course.map(|c| change(c, asked, seconds, state, craft, ground));
    if circles {
        hands.course = hands.course.map(|c| circle(c, state, place, on_map));
    }
    let stick = hands.stick;
    if hands.course.is_none() {
        by_hand(keys, seconds, stick, state.on_wheels, craft.full_power(), &mut hands.controls);
    }
    let controls = Controls { course: hands.course, ..hands.controls.clone() };
    let id = unit.id;
    session.order(id, Order::Fly(controls));
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::Library;
    use kazakiri_sim::Kinds;

    fn in_the_air(unit: &str, speed: f64) -> (State, std::sync::Arc<kazakiri_sim::Kind>) {
        let library = Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kind = Kinds::new(&library).unwrap().get(&unit.into()).unwrap().clone();
        let state = State::airborne(kind.aircraft.as_ref().unwrap(), DVec3::Y * 1000.0, DVec3::X * speed);
        (state, kind)
    }

    fn flying() -> (State, std::sync::Arc<kazakiri_sim::Kind>) {
        in_the_air("std:drone", 42.0)
    }

    #[test]
    fn a_crew_takes_orders_far_ahead() {
        let (state, kind) = in_the_air("std:radar_plane", 180.0);
        let craft = kind.aircraft.as_ref().unwrap();
        let east = Course { way: Way::Heading(track(&state)), altitude: 1000.0, speed: 180.0 };
        let hold = |asked: Asked| (0..600).fold(east, |c, _| change(c, asked, 1.0 / 60.0, &state, craft, 0.0));
        let Way::Heading(heading) = hold(Asked { turn: 1.0, ..default() }).way else { panic!("a heading is expected") };
        assert!((heading - (TAU / 4.0 + ORDERED_TURN)).abs() < 1e-6, "{heading}");
        assert_eq!([1.0, -1.0].map(|climb| hold(Asked { climb, ..default() }).altitude), [HIGHEST, LOWEST]);
    }

    #[test]
    fn keys_change_the_course_within_reach_of_the_drone() {
        let (state, kind) = flying();
        let craft = kind.aircraft.as_ref().unwrap();
        let east = Course { way: Way::Heading(track(&state)), altitude: 1000.0, speed: 42.0 };
        assert_eq!(change(east, Asked::default(), 1.0, &state, craft, 0.0), east);
        let hold = |asked: Asked| (0..600).fold(east, |c, _| change(c, asked, 1.0 / 60.0, &state, craft, 0.0));
        // The course does not run away from a drone that has not reacted yet.
        for (turn, wanted) in [(1.0, TAU / 4.0 + LEAD), (-1.0, TAU / 4.0 - LEAD)] {
            let Way::Heading(heading) = hold(Asked { turn, ..default() }).way else { panic!("a heading is expected") };
            assert!((heading - wanted).abs() < 1e-6, "{heading} instead of {wanted}");
        }
        for (climb, wanted) in [(1.0, 1000.0 + AHEAD), (-1.0, 1000.0 - AHEAD)] {
            assert!((hold(Asked { climb, ..default() }).altitude - wanted).abs() < 1e-6);
        }
        assert_eq!(change(east, Asked { climb: -1.0, ..default() }, 60.0, &state, craft, 800.0).altitude, 860.0);
        let [low, high] = speeds(craft, &state);
        for (faster, wanted) in [(1.0, high), (-1.0, low)] {
            assert!((hold(Asked { faster, ..default() }).speed - wanted).abs() < 1e-6);
        }
        assert!((30.0..45.0).contains(&low) && high > 55.0, "{low} to {high}");
    }

    #[test]
    fn the_same_key_begins_and_ends_a_circle() {
        let (state, _) = flying();
        let east = Course { way: Way::Heading(track(&state)), altitude: 1000.0, speed: 42.0 };
        for (north, radius) in [(900.0, 900.0), (9000.0, CIRCLES[1]), (10.0, orbit_radius(CIRCLES[0], 42.0))] {
            let around = circle(east, &state, DVec3::new(0.0, 50.0, -north), false);
            assert_eq!(around.way, Way::Around { center: DVec2::new(0.0, -north), radius });
            assert_eq!(circle(around, &state, DVec3::ZERO, false), east);
        }
        // On the map another place moves the circle, and only the same place ends it.
        let [here, there] = [0.0, 9000.0].map(|x| DVec3::new(x, 0.0, 0.0));
        let moved = circle(circle(east, &state, here, true), &state, there, true);
        assert!(matches!(moved.way, Way::Around { center, .. } if center == DVec2::new(9000.0, 0.0)));
        assert_eq!(circle(moved, &state, there + DVec3::X * 200.0, true), east);
    }
}
