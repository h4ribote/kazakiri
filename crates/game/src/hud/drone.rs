//! State of a drone: speed, altitude and heading with what the player has asked of the automatic pilot, power and fuel.

use super::flight::{KNOTS, dangers, grade, height, is_thirsty, landing, stick};
use super::helicopter::path;
use super::{AMBER, DENSE, DIM, Frame, GREEN, OUTSIDE, by_itself, left_column, sight, state_rows, warning_place};
use crate::canvas::{Align, Canvas};
use crate::hands::Handling;
use crate::settings::Piloting;
use crate::words::degrees;
use bevy::prelude::Vec2;
use kazakiri_sim::{State, Way};

/// Differences from the wishes of the player that are not worth telling: speed in m/s, altitude in metres and heading in degrees.
const CLOSE: [f64; 3] = [1.5, 8.0, 3.0];

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let unit = frame.unit;
    let (Some(state), Some(craft)) = (unit.flight(), &unit.kind.aircraft) else { return };
    let words = frame.words;
    sight::draw(canvas, frame);
    path(canvas, frame, state.velocity);
    numbers(canvas, frame, state);
    let power = (format!("{:.0} %", unit.controls.lever * 100.0), GREEN);
    state_rows(canvas, frame, &[(words.power, power), (words.fuel, (format!("{:.0} kg", state.fuel), grade(!is_thirsty(state, craft))))]);
    if let Some(text) = landing(frame).or_else(|| doing(frame).map(String::from)) {
        by_itself(canvas, &text, OUTSIDE);
    }
    if frame.piloting == Piloting::Stick {
        stick(canvas, frame.hands.stick);
    }
    if let Some(danger) = dangers(state, craft, height(frame, state, craft), unit.controls.gear).first() {
        canvas.notice(warning_place(canvas), Align::Center, 32.0, AMBER, words.danger(*danger));
    }
}

/// What the automatic pilot does on its own.
fn doing(frame: &Frame) -> Option<&'static str> {
    let words = frame.words;
    match (frame.hands.course, frame.piloting) {
        (Some(_), Piloting::Keys) if frame.unit.grounded() => Some(words.climb_to_start),
        (Some(course), _) if matches!(course.way, Way::Around { .. }) => Some(if frame.handling == Handling::Crew { words.crew_circles } else { words.circles }),
        (Some(_), Piloting::Stick) if !frame.unit.grounded() => Some(words.keeps_course),
        _ => None,
    }
}

/// A value that has a wish behind an arrow as long as it differs from that.
fn beside(now: String, wanted: Option<String>) -> String {
    wanted.map_or(now.clone(), |w| format!("{now} > {w}"))
}

/// Lower right corner of the numbers, below which the help fits.
pub fn numbers_end(canvas: &Canvas) -> Vec2 {
    left_column(canvas) + Vec2::Y * 42.0
}

/// Width and height of the numbers, and height of each of the three.
pub const NUMBERS: Vec2 = Vec2::new(172.0, 3.0 * ROW);
const ROW: f32 = 44.0;

fn numbers(canvas: &mut Canvas, frame: &Frame, state: &State) {
    let words = frame.words;
    let course = frame.hands.course;
    let (speed, track) = (state.velocity.length(), degrees(if state.on_wheels { state.forward() } else { state.velocity }));
    let differs = |now: f64, wanted: f64, i: usize| (now - wanted).abs() > CLOSE[i];
    let faster = course.filter(|c| !state.on_wheels && differs(speed, c.speed, 0)).map(|c| format!("{:.0}", c.speed * KNOTS));
    let higher = course.filter(|c| differs(state.position.y, c.altitude, 1)).map(|c| format!("{:.0}", c.altitude));
    let turned = course.and_then(|c| if let Way::Heading(h) = c.way { Some(h.to_degrees()) } else { None });
    let turned = turned.filter(|h| ((h - track + 180.0).rem_euclid(360.0) - 180.0).abs() > CLOSE[2]).map(|h| format!("{:03.0}", h.round() % 360.0));
    let rows = [
        (words.speed, beside(format!("{:.0}", speed * KNOTS), faster), " kt"),
        (words.altitude, beside(format!("{:.0}", state.position.y), higher), " m"),
        (words.heading, beside(format!("{:03.0}", track.round() % 360.0), turned), ""),
    ];
    let end = numbers_end(canvas);
    canvas.plate(end - NUMBERS, end, DENSE);
    for (i, (name, value, unit)) in rows.into_iter().enumerate() {
        let y = end.y - NUMBERS.y + i as f32 * ROW;
        canvas.text(Vec2::new(end.x, y), Align::Right, 14.0, DIM, name);
        canvas.text(Vec2::new(end.x, y + 15.0), Align::Right, 22.0, if value.contains('>') { AMBER } else { GREEN }, value + unit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wish_stands_beside_a_value_only_while_it_differs() {
        assert_eq!((beside("81".into(), None), beside("81".into(), Some("107".into()))), ("81".into(), "81 > 107".into()));
    }
}
