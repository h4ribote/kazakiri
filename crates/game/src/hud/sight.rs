//! What ships and vehicles share: the compass of the view, and the reticle with the place that the chosen weapon would hit.

use super::{AMBER, DIM, Frame, GREEN, RED, WHITE, hits};
use crate::canvas::{Align, Canvas};
use crate::combat::{is_cannon, target};
use crate::words::{bearing, degrees, distance};
use bevy::prelude::{Alpha, Color, Vec2};
use kazakiri_data::unit::Component;
use kazakiri_sim::Kinds;
use kazakiri_sim::glam::DVec3;
use std::f32::consts::TAU;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    compass(canvas, frame);
    reticle(canvas, frame);
    hits::draw(canvas, frame);
}

/// Units of the canvas per degree of the compass.
const DEGREE: f32 = 1.7;

/// Angle of a bearing to the right of another one, from -180 to 180 degrees.
fn right_of(bearing: f64, other: f64) -> f64 {
    (bearing - other + 180.0).rem_euclid(360.0) - 180.0
}

/// Half of the width of the compass, which leaves room for messages on the left and objectives on the right.
fn half_compass(canvas: &Canvas) -> f32 {
    ((canvas.size.x - 930.0) / 2.0).clamp(95.0, 230.0)
}

/// Left edge of the compass with its background.
pub fn compass_edge(canvas: &Canvas) -> f32 {
    canvas.size.x / 2.0 - half_compass(canvas) - 8.0
}

/// Band of bearings with that of the view in the middle, and marks for the bow or the nose, the target and the objectives.
fn compass(canvas: &mut Canvas, frame: &Frame) {
    let view = degrees(frame.forward());
    let half = half_compass(canvas);
    let middle = Vec2::new(canvas.size.x / 2.0, 44.0);
    canvas.plate(middle - Vec2::new(half, 30.0), middle + Vec2::new(half, 27.0), 1.0);
    canvas.text(middle - Vec2::Y * 33.0, Align::Center, 22.0, WHITE, bearing(frame.forward()));
    canvas.line(middle - Vec2::X * half, middle + Vec2::X * half, 1.2, DIM);
    for tick in (0..360).step_by(10) {
        let x = right_of(tick as f64, view) as f32 * DEGREE;
        if x.abs() > half {
            continue;
        }
        let named = tick % 30 == 0;
        canvas.line(middle + Vec2::X * x, middle + Vec2::new(x, if named { 9.0 } else { 5.0 }), 1.2, DIM);
        if named && x.abs() < half - 10.0 {
            canvas.text(middle + Vec2::new(x, 11.0), Align::Center, 13.0, GREEN, format!("{tick:03}"));
        }
    }
    // Marks beyond the ends of the band stay there and are fainter.
    let mut mark = |direction: DVec3, color: Color, size: f32| {
        let x = right_of(degrees(direction), view) as f32 * DEGREE;
        let color = if x.abs() > half { color.with_alpha(0.55) } else { color };
        let at = middle + Vec2::X * x.clamp(-half, half);
        canvas.fill(&[at - Vec2::Y, at + Vec2::new(-size, -size * 1.6), at + Vec2::new(size, -size * 1.6)], color);
    };
    for goal in &frame.others {
        mark(goal.at - frame.position, AMBER.with_alpha(0.7), 3.0);
    }
    if let Some(goal) = &frame.goal {
        mark(goal.at - frame.position, AMBER, 5.0);
    }
    if let Some(contact) = target(frame.session, frame.unit) {
        mark(contact.at(frame.session.time()) - frame.position, RED, 5.0);
    }
    mark(frame.unit.forward(), GREEN, 7.0);
}

/// Cross in the middle, a ring where the barrel points or the shell would land, which is red and crossed out if that is land before the target, the measured distance, and the progress of loading.
fn reticle(canvas: &mut Canvas, frame: &Frame) {
    let middle = canvas.size / 2.0;
    let (gap, long, wide) = if frame.view.magnified { (14.0, 34.0, 130.0) } else { (9.0, 12.0, 12.0) };
    for (d, length) in [(Vec2::X, wide), (Vec2::NEG_X, wide), (Vec2::Y, long), (Vec2::NEG_Y, long)] {
        canvas.line(middle + d * gap, middle + d * (gap + length), 1.6, GREEN);
    }
    canvas.reserve(middle - gap - 12.0, middle + gap + 12.0);

    let weapon = frame.selection.component(&frame.roles);
    let goal = frame.lay.and_then(|l| l.at).unwrap_or(frame.gaze);
    if let Some(lay) = &frame.lay {
        // While the barrel still turns, what lies in its way does not matter yet.
        let blocked = lay.settled && lay.blocked;
        let color = if blocked {
            RED
        } else if lay.settled {
            GREEN
        } else {
            AMBER
        };
        let place = lay.impact.unwrap_or(lay.from + lay.direction * goal.distance(lay.from));
        match frame.lens.inside(place - frame.lens.eye, 12.0) {
            Some(at) => {
                canvas.circle(at, 7.0, 2.0, color);
                if blocked {
                    for arm in [Vec2::new(9.0, 9.0), Vec2::new(9.0, -9.0)] {
                        canvas.line(at - arm, at + arm, 2.0, color);
                    }
                } else {
                    canvas.line(at - 0.5, at + 0.5, 2.6, color);
                }
            }
            None => {
                // The barrel points out of the picture, toward the side of the arrow.
                let toward = frame.lens.toward(place - frame.lens.eye);
                let (tip, side) = (middle + toward * 78.0, toward.perp() * 9.0);
                canvas.path(&[tip - toward * 9.0 + side, tip, tip - toward * 9.0 - side], 2.4, color);
            }
        }
    }

    let beside = middle + Vec2::new(gap + 22.0, 12.0);
    let metres = goal.distance(frame.unit.position);
    // A line that meets neither land nor water measures nothing.
    let text = if metres < MEASURED { distance(metres) } else { "---".into() };
    canvas.notice(beside, Align::Left, 17.0, GREEN, text);
    if let Some((left, whole)) = weapon.and_then(|w| loading(frame, w)) {
        canvas.arc(middle, 32.0, 0.0, TAU * (1.0 - left / whole).clamp(0.0, 1.0) as f32, 3.0, AMBER);
        canvas.notice(beside + Vec2::Y * 21.0, Align::Left, 15.0, AMBER, format!("{} {left:.1} s", frame.words.reloading));
    }
}

/// Longest distance that is shown.
const MEASURED: f64 = 29_000.0;

/// Remaining and whole time of loading a weapon, while it takes long enough to be noticed.
pub fn loading(frame: &Frame, component: usize) -> Option<(f64, f64)> {
    let state = &frame.unit.equipment[component];
    let spec = &frame.unit.kind.equipment[component].spec;
    let whole = match spec {
        Component::Launcher(l) => *l.interval,
        _ => return None,
    };
    let left = state.ready - frame.session.time();
    (state.working && state.count > 0 && !is_rapid(spec, &frame.content.kinds) && left > 0.0).then_some((left, whole))
}

/// Longest interval in seconds between two shots of a cannon that seems to fire without a pause.
const RAPID: f64 = 2.0;

/// Whether a cannon fires so quickly that its loading would only flicker.
pub fn is_rapid(weapon: &Component, kinds: &Kinds) -> bool {
    matches!(weapon, Component::Launcher(l) if *l.interval < RAPID && is_cannon(l, kinds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearings_lie_on_the_shorter_side() {
        assert_eq!([(10.0, 350.0), (350.0, 10.0), (200.0, 190.0), (0.0, 180.0)].map(|(a, b)| right_of(a, b)), [20.0, -20.0, 10.0, -180.0]);
    }
}
