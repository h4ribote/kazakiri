//! State of a ship: speed and heading, engines and rudder with their orders, the automatic defence, and warnings about shallow water.

use super::flight::KNOTS;
use super::{AMBER, DIM, Frame, GREEN, RED, condition, sight, speed, status_corner, warning_place};
use crate::canvas::{Align, Canvas};
use crate::pilot::{TELEGRAPH, notch};
use crate::words::distance;
use bevy::prelude::Vec2;
use kazakiri_data::unit::Motion;
use kazakiri_sim::Defence;
use kazakiri_sim::unit::MotionState;

/// Width of the scales of engines and rudder.
const SCALE: f32 = 176.0;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let unit = frame.unit;
    let (MotionState::Ship(state), Motion::Ship(spec)) = (&unit.motion, &unit.kind.def.motion) else { return };
    sight::draw(canvas, frame);
    speed(canvas, frame, format!("{:.0} kt", state.speed * KNOTS));

    let words = frame.words;
    let corner = status_corner(canvas);
    canvas.plate(corner - Vec2::Y * 4.0, corner + Vec2::new(SCALE, 98.0), 1.0);
    canvas.text(corner, Align::Left, 14.0, DIM, words.engine);
    canvas.text(corner + Vec2::new(SCALE, -2.0), Align::Right, 16.0, GREEN, words.telegraph(unit.drive.throttle));
    let place = |throttle: f64| corner + Vec2::new((throttle as f32 + 1.0) / 2.0 * SCALE, 24.0);
    let ordered = notch(unit.drive.throttle);
    canvas.line(place(-1.0), place(1.0), 1.2, DIM);
    for (i, t) in TELEGRAPH.iter().enumerate() {
        canvas.line(place(*t) - Vec2::Y * 4.0, place(*t) + Vec2::Y * 4.0, if i == ordered { 4.0 } else { 1.2 }, if i == ordered { GREEN } else { DIM });
    }
    pointer(canvas, place((state.speed / *spec.max_speed).clamp(-1.0, 1.0)));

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
}

/// Mark below a scale that shows the present value.
fn pointer(canvas: &mut Canvas, at: Vec2) {
    canvas.fill(&[at + Vec2::Y * 2.0, at + Vec2::new(5.0, 10.0), at + Vec2::new(-5.0, 10.0)], AMBER);
}
