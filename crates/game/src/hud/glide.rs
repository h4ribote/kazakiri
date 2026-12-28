//! Landing by eye: the outline of the nearest runway or deck ahead, and a lamp that tells whether the aircraft comes in too high or too low.

use super::flight::grade;
use super::{DIM, Frame, GREEN, RED};
use crate::canvas::Canvas;
use bevy::prelude::{Color, Vec2};
use kazakiri_sim::deck::{Area, Deck};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::pilot::{SLOPE, TOUCHDOWN};
use kazakiri_sim::{Aircraft, State};
use kazakiri_terrain::Strip;

/// Distance in metres up to which a place to land is outlined, and up to which the lamp is seen.
const APPROACH: f64 = 12_000.0;
const SEEN: f64 = 7_000.0;
/// Angle in radians above or below the slope at which the ball reaches the end of its way, and largest angle beside the middle line at which the lamp is seen.
const FULL: f64 = 0.012;
const BESIDE: f64 = 0.35;
/// Length of the middle line before the place, along which the way leads there.
const LEAD: f64 = 1500.0;
/// Distance in metres at which the marks begin to grow, and their largest size, which they have near the place.
const GROWS: f64 = 3000.0;
const LARGEST: f64 = 2.2;
/// Half of the size of the lamp in views from outside.
pub const LAMP: Vec2 = Vec2::new(28.0, 54.0);
/// Speeds in m/s below and above the wanted one that are still fine.
const SPEEDS: [f64; 2] = [-2.0, 4.0];

/// Nearest place ahead on which an aircraft can land.
pub struct Glide {
    /// Both ends, both sides, and the line on which the wheels should touch, from the left to the right.
    pub edges: [[DVec3; 2]; 5],
    /// The middle line from far before the place up to its beginning. Someone on the right way sees it upright.
    pub lead: [DVec3; 2],
    /// Place of the ball of the lamp, from -1 for too low to 1 for too high.
    pub ball: Option<f64>,
    /// Size of the marks relative to that far away.
    pub size: f32,
}

/// Speed in m/s with which an aircraft should come in, as long as its gear is down and it flies.
pub fn wanted(state: &State, craft: &Aircraft) -> Option<f64> {
    (!state.on_wheels && state.gear > 0.5).then(|| craft.approach_speed(state.mass(craft)))
}

/// Color of the speed, which only counts while one is wanted.
pub fn speed_shade(speed: f64, wanted: Option<f64>) -> Color {
    grade(wanted.is_none_or(|w| (SPEEDS[0]..SPEEDS[1]).contains(&(speed - w))))
}

fn size(way: f64) -> f32 {
    (GROWS / way.max(1.0)).clamp(1.0, LARGEST) as f32
}

/// Runway for someone who comes from a place.
fn runway(strip: &Strip, from: DVec3) -> Area {
    let ahead = strip.attitude() * DVec3::NEG_Z;
    // Someone who comes from the far side lands in the other direction.
    let ahead = if (strip.center - from).dot(ahead) < 0.0 { -ahead } else { ahead };
    Area { begin: strip.center - ahead * strip.half_length, ahead, length: 2.0 * strip.half_length, half_width: strip.half_width, aim: TOUCHDOWN.min(strip.half_length), slope: SLOPE }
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
    for ([a, b], width, color) in guide.lines() {
        // Behind the eye a line has no place in the picture, so that it is drawn in pieces.
        let points: Vec<Option<Vec2>> = (0..=16).map(|i| seen(a.lerp(b, i as f64 / 16.0))).collect();
        for pair in points.windows(2) {
            if let [Some(a), Some(b)] = pair {
                canvas.line(*a, *b, 1.4 * width, color);
            }
        }
    }
    if let Some(ball) = guide.ball {
        canvas.plate(lamp - LAMP, lamp + LAMP, 1.0);
        for side in [-1.0, 1.0] {
            canvas.line(lamp + Vec2::X * side * 12.0, lamp + Vec2::X * side * 25.0, 2.4, GREEN);
        }
        canvas.disc(lamp - Vec2::Y * ball as f32 * (LAMP.y - 10.0), 8.5, shade(ball));
    }
}

impl Glide {
    /// All lines with their width relative to the usual one and their color. The place stands out more than the way to it.
    pub fn lines(&self) -> impl Iterator<Item = ([DVec3; 2], f32, Color)> + '_ {
        let color = if self.size > 1.5 { GREEN } else { DIM };
        self.edges.iter().map(move |e| (*e, self.size, color)).chain([(self.lead, 1.0, DIM)])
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
    let way = (area.begin + area.ahead * area.aim - eye).dot(area.ahead);
    Some(Glide { edges: edges(&area), lead: [area.begin - area.ahead * LEAD, area.begin], ball: ball(&area, eye - DVec3::Y * craft.spec.center.y), size: size(way) })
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
    fn marks_grow_near_the_place_and_the_speed_is_judged_only_on_an_approach() {
        assert_eq!([9000.0, 3000.0, 100.0, -50.0].map(size), [1.0, 1.0, LARGEST as f32, LARGEST as f32]);
        assert!(size(2000.0) > 1.3 && size(2000.0) < 1.7);
        let shades = [66.0, 70.0, 73.0, 80.0].map(|v| speed_shade(v, Some(70.0)) == GREEN);
        assert_eq!((shades, speed_shade(200.0, None) == GREEN), ([false, true, true, false], true));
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
