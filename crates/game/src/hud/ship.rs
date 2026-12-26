//! State of a ship: speed and heading, engines and rudder with their orders, the automatic defence, and warnings about shallow water.

use super::flight::KNOTS;
use super::{AMBER, DENSE, DIM, Frame, GREEN, RED, condition, sight, speed, status_corner, warning_place};
use crate::canvas::{Align, Canvas};
use crate::combat::known;
use crate::pilot::{TELEGRAPH, notch};
use crate::words::distance;
use bevy::prelude::Vec2;
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Contact, Defence, Unit};
use std::f64::consts::{PI, TAU};

/// Width of the scales of engines and rudder.
const SCALE: f32 = 176.0;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let unit = frame.unit;
    let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { return };
    sight::draw(canvas, frame);
    speed(canvas, frame, format!("{:.0} kt", state.speed * KNOTS));

    let words = frame.words;
    let corner = status_corner(canvas);
    canvas.plate(corner - Vec2::Y * 4.0, corner + Vec2::new(SCALE, 98.0), DENSE);
    canvas.text(corner, Align::Left, 14.0, DIM, words.engine);
    canvas.text(corner + Vec2::new(SCALE, -2.0), Align::Right, 16.0, GREEN, words.telegraph(unit.drive.throttle));
    let place = |throttle: f64| corner + Vec2::new((throttle as f32 + 1.0) / 2.0 * SCALE, 24.0);
    let ordered = notch(unit.drive.throttle);
    canvas.line(place(-1.0), place(1.0), 1.2, DIM);
    for (i, t) in TELEGRAPH.iter().enumerate() {
        canvas.line(place(*t) - Vec2::Y * 4.0, place(*t) + Vec2::Y * 4.0, if i == ordered { 4.0 } else { 1.2 }, if i == ordered { GREEN } else { DIM });
    }
    pointer(canvas, place(share(state.speed, *spec.max_speed)));

    let rudder = |helm: f64| corner + Vec2::new(78.0 + (helm as f32 + 1.0) / 2.0 * (SCALE - 78.0), 46.0);
    canvas.text(corner + Vec2::Y * 37.0, Align::Left, 14.0, DIM, words.rudder);
    canvas.line(rudder(-1.0), rudder(1.0), 1.2, DIM);
    for helm in [-1.0, 0.0, 1.0] {
        canvas.line(rudder(helm) - Vec2::Y * 4.0, rudder(helm) + Vec2::Y * 4.0, 1.2, DIM);
    }
    pointer(canvas, rudder(state.helm.clamp(-1.0, 1.0)));

    let color = match unit.defence {
        Defence::Free => GREEN,
        Defence::Target => AMBER,
        Defence::Hold => RED,
    };
    canvas.text(corner + Vec2::Y * 58.0, Align::Left, 14.0, DIM, words.defence);
    canvas.text(corner + Vec2::new(SCALE, 56.0), Align::Right, 16.0, color, words.defends(unit.defence));
    condition(canvas, frame, corner + Vec2::Y * 79.0);

    if state.aground {
        canvas.notice(warning_place(canvas), Align::Center, 32.0, RED, words.aground);
    } else if let Some(way) = frame.session.world.shoal(unit.id) {
        canvas.notice(warning_place(canvas), Align::Center, 28.0, AMBER, format!("{} {}", words.shoal, distance(way)));
    }
    if let Some(angle) = blind_side(unit, known(frame.session, unit), frame.session.time()) {
        let text = if angle > 0.0 { words.turn_right } else { words.turn_left };
        canvas.notice(warning_place(canvas) + Vec2::Y * 40.0, Align::Center, 24.0, RED, text.replace("{angle}", &format!("{:.0}", angle.abs().to_degrees().ceil())));
    }
}

/// Highest speed astern as a share of that ahead.
const ASTERN: f64 = 1.0 / 3.0;

/// Place of a speed on the scale of the engine telegraph, whose ends stand for the highest speeds ahead and astern.
fn share(speed: f64, fastest: f64) -> f64 {
    (speed / if speed < 0.0 { fastest * ASTERN } else { fastest }).clamp(-1.0, 1.0)
}

/// Angle in radians, positive to the right, by which a hull has to turn until a turret with limits on both sides covers a direction relative to it. Zero when it already does.
fn turn_for(bearing: f64, [left, right]: [f64; 2]) -> f64 {
    let around = |a: f64| (a + PI).rem_euclid(TAU) - PI;
    let middle = (left + right) / 2.0;
    let (off, half) = (around(bearing - middle), (right - left) / 2.0);
    // A hull that turns to the right moves everything around it to the left.
    if off.abs() <= half { 0.0 } else { off - half * off.signum() }
}

/// Largest angle between the course of a missile and the way to the ship at which it counts as approaching, and its longest time to arrival in seconds.
const HEADS: f64 = 0.35;
const SOON: f64 = 90.0;

/// Turn that brings the nearest approaching missile before a launcher against missiles, while no such launcher reaches it.
fn blind_side<'a>(ship: &Unit, contacts: impl Iterator<Item = &'a Contact>, now: f64) -> Option<f64> {
    let launchers: Vec<[f64; 2]> = ship
        .kind
        .equipment
        .iter()
        .zip(&ship.equipment)
        .filter(|(_, state)| state.active() && state.count > 0)
        .filter_map(|(e, _)| match &e.spec {
            Component::Launcher(l) if l.against.contains(&Class::Missile) => {
                let ahead = e.mounts.first()?.direction;
                let limits = l.turret.as_ref()?.azimuth;
                Some(limits.map(|a| *a + ahead.x.atan2(-ahead.z)))
            }
            _ => None,
        })
        .collect();
    if launchers.is_empty() {
        return None;
    }
    let approaching = contacts.filter(|c| c.hostile && c.class == Class::Missile).filter_map(|c| {
        let way = c.at(now) - ship.position;
        let time = way.length() / c.velocity.length().max(1.0);
        (c.velocity.angle_between(-way) < HEADS && time < SOON).then_some((time, way))
    });
    let (_, way) = approaching.min_by(|a, b| a.0.total_cmp(&b.0))?;
    let bow = ship.forward();
    let bearing = way.x.atan2(-way.z) - bow.x.atan2(-bow.z);
    let turn = launchers.into_iter().map(|limits| turn_for(bearing, limits)).min_by(|a, b| a.abs().total_cmp(&b.abs()))?;
    (turn != 0.0).then_some(turn)
}

/// Mark below a scale that shows the present value.
fn pointer(canvas: &mut Canvas, at: Vec2) {
    canvas.fill(&[at + Vec2::Y * 2.0, at + Vec2::new(5.0, 10.0), at + Vec2::new(-5.0, 10.0)], AMBER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{afloat, convoy};
    use kazakiri_sim::glam::DQuat;
    use kazakiri_sim::{Drive, Order};

    #[test]
    fn both_ends_of_the_telegraph_are_reached() {
        let mut session = afloat();
        let own = session.world.player();
        let mut settled = |throttle: f64| {
            for _ in 0..3000 {
                session.order(own, Order::Drive(Drive { throttle, ..Default::default() }));
                session.advance(0.1);
            }
            let unit = session.player().unwrap();
            let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { panic!() };
            assert!(!state.aground);
            share(state.speed, *spec.max_speed)
        };
        for throttle in [-1.0, -0.5, 0.4] {
            let shown = settled(throttle);
            assert!((shown - throttle).abs() < 0.05, "{shown} at an order of {throttle}");
        }
    }

    #[test]
    fn hulls_turn_by_the_shorter_way() {
        let limits = [-170f64, 170.0].map(f64::to_radians);
        let turn = |bearing: f64, limits| turn_for(bearing.to_radians(), limits).to_degrees().round();
        assert_eq!([0.0, 169.0, 175.0, -175.0, 185.0, 539.0].map(|b| turn(b, limits)), [0.0, 0.0, 5.0, -5.0, -5.0, 9.0]);
        // A launcher that stands across the ship and covers only its right side.
        let right = [0f64, 180.0].map(f64::to_radians);
        assert_eq!([90.0, -10.0, -170.0].map(|b| turn(b, right)), [0.0, -10.0, 10.0]);
        assert_eq!(turn(180.0, [-PI, PI]), 0.0);
    }

    #[test]
    fn missiles_from_the_blind_sector_demand_a_turn() {
        let mut session = convoy();
        let (blue, raider) = (session.player().unwrap().side.unwrap(), session.world.find("raider_1").unwrap().id);
        let id = session.world.observe(blue, raider).unwrap();
        let ship = session.player().unwrap();
        let contact = session.world.picture(blue).get(id).unwrap().clone();
        // A missile at an angle to the right of the bow, whose course points past the ship by another angle.
        let seen = |angle: f64, past: f64, class: Class, hostile: bool| {
            let way = DQuat::from_rotation_y(-angle.to_radians()) * ship.forward().with_y(0.0).normalize() * 9000.0;
            let velocity = DQuat::from_rotation_y(past.to_radians()) * -way.normalize() * 280.0;
            let mut missile = contact.clone();
            (missile.position, missile.velocity, missile.class, missile.hostile) = (ship.position + way, velocity, class, hostile);
            blind_side(ship, [missile].iter(), contact.seen).map(|a| a.to_degrees().round())
        };
        let missile = |angle, past| seen(angle, past, Class::Missile, true);
        assert_eq!([missile(178.0, 0.0), missile(-176.0, 5.0), missile(90.0, 0.0)], [Some(8.0), Some(-6.0), None]);
        assert_eq!(missile(178.0, 40.0), None, "it goes for another ship");
        assert_eq!([seen(178.0, 0.0, Class::Aircraft, true), seen(178.0, 0.0, Class::Missile, false)], [None; 2]);
        assert_eq!(blind_side(ship, std::iter::empty(), 0.0), None);
    }
}
