//! Water in the hull of the own ship: its compartments from the side, how much water they hold, and what the player can do about it.

use super::{AMBER, BLUE, DENSE, DIM, Frame, GREEN, RED, left_column, warning_place};
use crate::canvas::{Align, BESIDE, Canvas, LINE, rows, width, wrap};
use crate::words::Leaking;
use bevy::prelude::{Color, Rect, Vec2};
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::Flooding;
use kazakiri_sim::Unit;
use kazakiri_sim::ship::Flood;
use kazakiri_sim::unit::MotionState;

/// Width and height of the row of compartments, and its place below the speed.
const HULL: Vec2 = Vec2::new(176.0, 11.0);
const BELOW: f32 = 64.0;
/// Change of the water per second, in full compartments, that counts as none.
const STILL: f64 = 0.0005;
/// Depth in metres from which a submarine has to come up before anything else.
const DEEP: f64 = 3.0;

/// What the water does at the present speed and depth.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Course {
    /// Positive while it rises.
    change: f64,
    /// It would sink the ship at full speed.
    endangers: bool,
    deep: bool,
}

impl Course {
    fn of(unit: &Unit, flood: &Flood, spec: &Flooding) -> Course {
        let (MotionState::Ship(state), Motion::Ship(ship)) = (&unit.motion, &unit.kind.def.motion) else { return Course { change: 0.0, endangers: false, deep: false } };
        let depth = state.dive.as_ref().map_or(0.0, |d| d.sunk);
        let change = flood.change(spec, state.pace(ship), depth);
        Course { change: if change.abs() < STILL { 0.0 } else { change }, endangers: flood.endangers(spec), deep: depth > DEEP }
    }

    fn state(self) -> (Leaking, Color) {
        match self.change {
            c if c > 0.0 => (Leaking::Rises, if self.endangers { RED } else { AMBER }),
            c if c < 0.0 => (Leaking::Falls, GREEN),
            _ => (Leaking::Stays, AMBER),
        }
    }

    /// What to do while the water rises.
    fn advice(self) -> Option<(Leaking, Color)> {
        (self.change > 0.0).then_some(match (self.endangers, self.deep) {
            (true, true) => (Leaking::ComeUp, RED),
            (true, false) => (Leaking::Danger, RED),
            _ => (Leaking::SlowDown, AMBER),
        })
    }
}

/// Areas of the compartments with the stern on the left, given from the bow to the stern.
fn cells(at: Vec2, count: usize) -> Vec<Rect> {
    let wide = HULL.x / count as f32;
    (0..count).rev().map(|i| Rect::from_corners(at + Vec2::X * wide * i as f32, at + Vec2::new(wide * (i + 1) as f32 - 2.0, HULL.y))).collect()
}

/// Shows the compartments while there is water or a hole in the hull.
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let Some((flood, spec)) = frame.unit.flooding().filter(|(flood, _)| !flood.is_dry()) else { return };
    let (words, course) = (frame.words, Course::of(frame.unit, flood, spec));
    let corner = left_column(canvas) + Vec2::new(-HULL.x, BELOW);
    canvas.plate(corner, corner + Vec2::new(HULL.x, 18.0 + HULL.y), DENSE);
    let (state, color) = course.state();
    canvas.text(corner - Vec2::Y * 2.0, Align::Left, 14.0, DIM, format!("{} {:.1} / {}", words.leaking(Leaking::Flooding), flood.water(), spec.sinks_with));
    canvas.text(corner + Vec2::new(HULL.x, -2.0), Align::Right, 14.0, color, words.leaking(state));
    for (cell, compartment) in cells(corner + Vec2::Y * 17.0, flood.compartments.len()).into_iter().zip(&flood.compartments) {
        let full = cell.max.y - cell.height() * compartment.water as f32;
        canvas.fill(&[Vec2::new(cell.min.x, full), Vec2::new(cell.max.x, full), cell.max, Vec2::new(cell.min.x, cell.max.y)], BLUE);
        canvas.path(&[cell.min, Vec2::new(cell.max.x, cell.min.y), cell.max, Vec2::new(cell.min.x, cell.max.y), cell.min], 1.2, DIM);
        if compartment.leak > 0.0 {
            let half = cell.width() * compartment.leak.max(0.15) as f32 / 2.0;
            let middle = Vec2::new(cell.center().x, cell.max.y);
            canvas.line(middle - Vec2::X * half, middle + Vec2::X * half, 3.0, RED);
        }
    }
    if let Some((text, color)) = course.advice() {
        let size = 20.0;
        let text = wrap(words.leaking(text), size, canvas.edge() - 4.0 * BESIDE);
        let half = text.lines().map(|l| width(l, size)).fold(0.0, f32::max) / 2.0;
        let at = canvas.beside(warning_place(canvas) + Vec2::Y * 74.0, half);
        canvas.plate(at - Vec2::X * half, at + Vec2::new(half, size * (1.0 + (rows(&text) - 1.0) * LINE)), DENSE);
        canvas.notice(at, Align::Center, size, if color == RED { frame.beat(RED) } else { color }, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compartments_run_from_the_bow_on_the_right_to_the_stern() {
        let all = cells(Vec2::new(20.0, 100.0), 8);
        assert!(all.len() == 8 && all[0].max.x <= 20.0 + HULL.x && all[7].min.x == 20.0);
        assert!(all.windows(2).all(|c| c[1].max.x < c[0].min.x), "they do not touch");
    }

    #[test]
    fn the_advice_fits_the_danger() {
        let course = |change: f64, endangers: bool, deep: bool| Course { change, endangers, deep };
        let advice = |c: Course| c.advice().map(|a| a.0);
        assert_eq!([advice(course(0.01, false, false)), advice(course(0.01, true, false)), advice(course(0.01, true, true))], [Some(Leaking::SlowDown), Some(Leaking::Danger), Some(Leaking::ComeUp)]);
        assert_eq!([advice(course(-0.01, true, false)), advice(course(0.0, false, false))], [None, None], "nothing has to be done while the pumps win");
        assert_eq!([course(0.01, false, false), course(-0.01, true, false), course(0.0, true, false)].map(|c| c.state().0), [Leaking::Rises, Leaking::Falls, Leaking::Stays]);
    }
}
