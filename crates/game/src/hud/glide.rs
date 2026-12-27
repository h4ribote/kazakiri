//! Landing by eye: the outline of the nearest runway or deck ahead, and a lamp that tells whether the aircraft comes in too high or too low.

use super::flight::grade;
use super::{DIM, Frame, GREEN, RED};
use crate::canvas::Canvas;
use bevy::prelude::{Color, Vec2};
use kazakiri_sim::deck::{Area, Deck};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Aircraft, State};
use kazakiri_terrain::Strip;

/// Distance in metres up to which a place to land is outlined, and up to which the lamp is seen.
const APPROACH: f64 = 12_000.0;
const SEEN: f64 = 7_000.0;
/// Way behind the beginning of a runway at which the wheels should touch, and slope that leads there.
const TOUCH: f64 = 300.0;
const SLOPE: f64 = 0.052;
/// Angle in radians above or below the slope at which the ball reaches the end of its way, and largest angle beside the middle line at which the lamp is seen.
const FULL: f64 = 0.012;
const BESIDE: f64 = 0.35;

/// Nearest place ahead on which an aircraft can land.
pub struct Glide {
    /// Both ends, both sides, and the line on which the wheels should touch, from the left to the right.
    pub edges: [[DVec3; 2]; 5],
    /// Place of the ball of the lamp, from -1 for too low to 1 for too high.
    pub ball: Option<f64>,
}

/// Runway for someone who comes from a place.
fn runway(strip: &Strip, from: DVec3) -> Area {
    let ahead = strip.attitude() * DVec3::NEG_Z;
    // Someone who comes from the far side lands in the other direction.
    let ahead = if (strip.center - from).dot(ahead) < 0.0 { -ahead } else { ahead };
    Area { begin: strip.center - ahead * strip.half_length, ahead, length: 2.0 * strip.half_length, half_width: strip.half_width, aim: TOUCH.min(strip.half_length), slope: SLOPE }
}

fn edges(area: &Area) -> [[DVec3; 2]; 5] {
    let right = area.ahead.cross(DVec3::Y) * area.half_width;
    let across = |way: f64| [-1.0, 1.0].map(|side| area.begin + area.ahead * way + right * side);
    let ([a, b], [c, d]) = (across(0.0), across(area.length));
    [[a, b], [c, d], [a, c], [b, d], across(area.aim)]
}

/// Where the ball stands for wheels at a place.
fn ball(area: &Area, wheels: DVec3) -> Option<f64> {
    let offset = area.begin + area.ahead * area.aim - wheels;
    let (way, aside) = (offset.dot(area.ahead), offset.dot(area.ahead.cross(DVec3::Y)));
    let is_seen = (20.0..SEEN).contains(&way) && aside.abs() < BESIDE * way + area.half_width;
    is_seen.then(|| ((-offset.y / way).atan() - area.slope.atan()) / FULL).map(|b| b.clamp(-1.0, 1.0))
}

/// Color of the ball: green on the slope, and red where the aircraft would come down before the place.
pub fn shade(ball: f64) -> Color {
    if ball < -0.8 {
        RED
    } else {
        grade(ball.abs() < 0.35)
    }
}

/// The same marks as on the head-up display for views from outside, in which the own aircraft would cover the lamp, so that it stands at a place of its own.
pub fn draw(canvas: &mut Canvas, frame: &Frame, state: &State, craft: &Aircraft, lamp: Vec2) {
    let Some(guide) = guide(frame, state, craft) else { return };
    let seen = |p: DVec3| frame.lens.direction(p - frame.lens.eye);
    for [a, b] in guide.edges {
        // Behind the eye a line has no place in the picture, so that it is drawn in pieces.
        let points: Vec<Option<Vec2>> = (0..=16).map(|i| seen(a.lerp(b, i as f64 / 16.0))).collect();
        for pair in points.windows(2) {
            if let [Some(a), Some(b)] = pair {
                canvas.line(*a, *b, 1.4, DIM);
            }
        }
    }
    if let Some(ball) = guide.ball {
        canvas.plate(lamp - Vec2::new(20.0, 36.0), lamp + Vec2::new(20.0, 36.0), 1.0);
        for side in [-1.0, 1.0] {
            canvas.line(lamp + Vec2::X * side * 9.0, lamp + Vec2::X * side * 18.0, 1.8, GREEN);
        }
        canvas.disc(lamp - Vec2::Y * ball as f32 * 28.0, 5.5, shade(ball));
    }
}

/// Guidance for a flying aircraft with its gear down.
pub fn guide(frame: &Frame, state: &State, craft: &Aircraft) -> Option<Glide> {
    if state.on_wheels || state.gear < 0.5 {
        return None;
    }
    let (world, eye, ahead) = (&frame.session.world, state.position, state.forward());
    let runways = world.terrain.strips.iter().map(|s| runway(s, eye));
    let own = world.units().iter().filter(|u| craft.spec.hook.is_some() && u.side == frame.unit.side);
    let decks = own.filter_map(Deck::of).filter_map(|d| d.area());
    let middle = |a: &Area| a.begin + a.ahead * a.length / 2.0;
    let near = |a: &Area| middle(a).distance(eye);
    let area = runways.chain(decks).filter(|a| near(a) < APPROACH && (middle(a) - eye).dot(ahead) > 0.0).min_by(|a, b| near(a).total_cmp(&near(b)))?;
    Some(Glide { edges: edges(&area), ball: ball(&area, eye - DVec3::Y * craft.spec.center.y) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runways_are_outlined_from_where_the_aircraft_comes() {
        let session = crate::session::tests::flight();
        let strip = &session.world.terrain.strips[0];
        let ahead = strip.attitude() * DVec3::NEG_Z;
        for side in [-1.0, 1.0] {
            let from = strip.center + ahead * side * 5000.0 + DVec3::Y * 200.0;
            let [near, far, .., touch] = edges(&runway(strip, from));
            let way = |line: [DVec3; 2]| line[0].midpoint(line[1]).distance(from);
            assert!(way(near) < way(touch) && way(touch) < way(far));
            assert!((way(far) - way(near) - 2.0 * strip.half_length).abs() < 5.0 && (near[0].distance(near[1]) - 2.0 * strip.half_width).abs() < 1e-6);
        }
    }

    #[test]
    fn the_ball_rises_above_the_slope_and_falls_below_it() {
        let area = Area { begin: DVec3::new(0.0, 18.0, 0.0), ahead: DVec3::NEG_Z, length: 200.0, half_width: 12.0, aim: 60.0, slope: 0.061 };
        let at = |way: f64, aside: f64, height: f64| ball(&area, DVec3::new(aside, 18.0 + height, way - 60.0));
        for way in [100.0, 1000.0, 5000.0] {
            assert!(at(way, 0.0, 0.061 * way).unwrap().abs() < 0.01);
            assert!(at(way, 0.0, 0.067 * way).unwrap() > 0.4 && at(way, 0.0, 0.055 * way).unwrap() < -0.4);
        }
        assert_eq!((at(1000.0, 0.0, 200.0), at(1000.0, 0.0, 5.0)), (Some(1.0), Some(-1.0)));
        assert_eq!((at(-10.0, 0.0, 0.0), at(1000.0, 600.0, 60.0), at(9000.0, 0.0, 500.0)), (None, None, None), "past it, beside it and far away");
    }
}
