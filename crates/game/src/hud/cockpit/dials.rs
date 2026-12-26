//! Round instruments, numbers and lamps.

use super::super::tactical::bearings;
use super::super::{AMBER, GREEN, RED};
use super::{Cabin, FACE, SOFT, WHITE, color, pen};
use crate::combat::target;
use crate::ink::{Ink, Surface, circle, turned, width};
use crate::words::degrees;
use bevy::prelude::{Color, Vec2};
use kazakiri_data::instrument::{CLOCK, Digits, Gauge, Lamps, Paint};
use kazakiri_data::unit::component::RadarRole;
use kazakiri_sim::glam::DVec3;
use std::f32::consts::TAU;

const SKY: Color = Color::srgb(0.18, 0.40, 0.64);
const EARTH: Color = Color::srgb(0.35, 0.23, 0.12);
const DARK: Color = Color::srgb(0.085, 0.10, 0.105);
const UNLIT: Color = Color::srgb(0.38, 0.41, 0.42);

/// Part of a convex shape on one side of a line: where the depth of a point is not negative.
fn half_of(corners: &[Vec2], depth: impl Fn(Vec2) -> f32) -> Vec<Vec2> {
    let mut kept = vec![];
    for (i, p) in corners.iter().enumerate() {
        let next = corners[(i + 1) % corners.len()];
        let (a, b) = (depth(*p), depth(next));
        if a >= 0.0 {
            kept.push(*p);
        }
        if (a >= 0.0) != (b >= 0.0) {
            kept.push(p.lerp(next, a / (a - b)));
        }
    }
    kept
}

/// Artificial horizon, which turns and shifts behind a fixed aircraft.
pub fn attitude(ink: &mut Ink, on: &Surface, cabin: &Cabin) {
    let r = on.half.x;
    let up = cabin.attitude.inverse() * DVec3::Y;
    let pitch = (cabin.attitude * DVec3::NEG_Z).y.clamp(-1.0, 1.0).asin() as f32;
    let down = -Vec2::new(up.x as f32, up.y as f32).normalize_or(Vec2::Y);
    // Half a turn of the picture spans about 70 degrees of pitch.
    let (scale, across) = (r / 0.6, down.perp());
    let shift = pitch * scale;
    ink.area(on, &on.outline(), SKY);
    ink.area(on, &half_of(&on.outline(), |p| p.dot(down) - shift), EARTH);
    let middle = down * shift;
    ink.line(on, middle - across * r * 2.0, middle + across * r * 2.0, pen(on, 0.0010, WHITE));
    for step in [-30.0f32, -20.0, -10.0, 10.0, 20.0, 30.0] {
        let at = middle - down * step.to_radians() * scale;
        // Lines far from the middle would crowd the bank marks.
        if at.length() < r * 0.72 {
            let half = across * r * if (step as i32) % 20 == 0 { 0.32 } else { 0.18 };
            ink.line(on, at - half, at + half, pen(on, 0.0007, WHITE));
        }
    }
    for angle in [-60.0f32, -30.0, 0.0, 30.0, 60.0] {
        let out = turned(angle.to_radians());
        ink.line(on, out * r * 0.98, out * r * 0.86, pen(on, 0.0010, WHITE));
    }
    // Points at the bank angle and always away from the ground.
    let tip = -down * r * 0.84;
    ink.area(on, &[tip, tip + down * r * 0.12 + across * r * 0.07, tip + down * r * 0.12 - across * r * 0.07], WHITE);
    for side in [-1.0, 1.0] {
        ink.path(on, &[Vec2::new(side * r * 0.62, 0.0), Vec2::new(side * r * 0.24, 0.0), Vec2::new(side * r * 0.24, -r * 0.12)], pen(on, 0.0020, AMBER));
    }
}

/// Compass whose card turns below a fixed aircraft, with a needle toward the objective and a mark toward the target.
pub fn situation(ink: &mut Ink, on: &Surface, cabin: &Cabin) {
    let r = on.half.x;
    ink.area(on, &on.outline(), FACE);
    let relative = |bearing: f64| turned((bearing - cabin.heading).to_radians() as f32);
    for mark in (0..360).step_by(10) {
        let out = relative(mark as f64);
        ink.line(on, out * r * 0.97, out * r * if mark % 30 == 0 { 0.84 } else { 0.90 }, pen(on, 0.0008, WHITE));
        if mark % 30 == 0 {
            let text = match mark {
                0 => "N".to_string(),
                90 => "E".into(),
                180 => "S".into(),
                270 => "W".into(),
                _ => (mark / 10).to_string(),
            };
            let height = r * 0.17;
            ink.text(on, out * r * 0.68 - Vec2::Y * height / 2.0, 0.0, height, pen(on, 0.0008, WHITE), &text);
        }
    }
    let frame = cabin.frame;
    if let Some(goal) = &frame.goal {
        let out = relative(degrees(goal.at - frame.position));
        let (tip, side) = (out * r * 0.52, out.perp() * r * 0.09);
        ink.line(on, -out * r * 0.50, tip, pen(on, 0.0015, AMBER));
        ink.area(on, &[out * r * 0.62, tip - out * r * 0.10 + side, tip - out * r * 0.10 - side], AMBER);
    }
    if let Some(contact) = target(frame.session, frame.unit) {
        let out = relative(degrees(contact.at(frame.session.time()) - frame.position));
        ink.ring(on, &[Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|d| out * r * 0.46 + d * r * 0.10), pen(on, 0.0012, RED));
    }
    // The heading is read at the fixed mark.
    ink.area(on, &[Vec2::new(0.0, r * 0.82), Vec2::new(-r * 0.07, r * 0.99), Vec2::new(r * 0.07, r * 0.99)], GREEN);
    ink.path(on, &[(0.0, 0.14), (0.0, -0.13)].map(|p| Vec2::from(p) * r), pen(on, 0.0014, GREEN));
    ink.path(on, &[(-0.13, 0.0), (0.13, 0.0)].map(|p| Vec2::from(p) * r), pen(on, 0.0014, GREEN));
}

/// Letter, color and distance from the middle of the mark of a radar. The more dangerous a radar is, the nearer it stands, so that those from one direction do not cover each other.
fn mark(role: RadarRole) -> (&'static str, Color, f32) {
    match role {
        RadarRole::Search => ("S", GREEN, 0.84),
        RadarRole::Fire => ("F", AMBER, 0.56),
        RadarRole::Seeker => ("M", RED, 0.28),
    }
}

/// Radius of the frame around a mark relative to that of the scope, and angle in degrees within which radars of one kind share a mark.
const MARK: f32 = 0.15;
const SHARED: f64 = 22.0;

/// Directions of radars around the aircraft within a radius.
pub fn scope(ink: &mut Ink, on: &Surface, cabin: &Cabin, r: f32) {
    let pen = |width: f32, color| crate::ink::Pen::new(width * r / 0.037, color);
    [0.42, 0.70].iter().for_each(|k| ink.arc(on, Vec2::ZERO, r * k, 0.0, TAU, pen(0.0005, SOFT)));
    for i in 0..12 {
        let out = turned(i as f32 / 12.0 * TAU);
        ink.line(on, out * r * 0.98, out * r * if i % 3 == 0 { 0.90 } else { 0.94 }, pen(0.0007, SOFT));
    }
    ink.path(on, &[(-0.07, -0.08), (0.0, 0.10), (0.07, -0.08)].map(|p| Vec2::from(p) * r), pen(0.0010, GREEN));
    for (role, bearing) in bearings(&cabin.threats, cabin.heading, SHARED) {
        let (letter, color, near) = mark(role);
        let color = if role == RadarRole::Seeker { cabin.frame.beat(color) } else { color };
        let out = turned(bearing.to_radians() as f32);
        let (at, height) = (out * r * near, r * MARK * 1.05);
        ink.text(on, at - Vec2::Y * height / 2.0, 0.0, height, pen(0.0011, color), letter);
        if role != RadarRole::Search {
            ink.ring(on, &[Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|d| at + d * r * MARK * 1.35), pen(0.0009, color));
        }
    }
}

pub fn threats(ink: &mut Ink, on: &Surface, cabin: &Cabin) {
    ink.area(on, &on.outline(), FACE);
    scope(ink, on, cabin, on.half.x);
}

/// Digits behind the point that the numbers of a scale need.
fn decimals(step: f64) -> usize {
    (0..3).find(|d| ((step * 10f64.powi(*d as i32)).round() / 10f64.powi(*d as i32) - step).abs() < 1e-9).unwrap_or(3)
}

/// Angle of a value on a scale, which ends at the same distance from the bottom on both sides.
fn angle(value: f64, [low, high]: [f64; 2]) -> f32 {
    (((value - low) / (high - low)).clamp(0.0, 1.0) as f32 - 0.5) * 4.6
}

pub fn gauge(ink: &mut Ink, on: &Surface, g: &Gauge, value: Option<f64>) {
    let r = on.half.x;
    ink.area(on, &on.outline(), FACE);
    let [low, high] = g.range;
    ink.arc(on, Vec2::ZERO, r * 0.93, angle(low, g.range), angle(high, g.range), pen(on, 0.0007, WHITE));
    if let Some([from, to]) = g.red {
        ink.arc(on, Vec2::ZERO, r * 0.89, angle(from, g.range), angle(to, g.range), pen(on, 0.0028, RED));
    }
    let digits = decimals(g.step);
    for i in 0..=((high - low) / g.step + 1e-6) as usize {
        let mark = low + i as f64 * g.step;
        let out = turned(angle(mark, g.range));
        ink.line(on, out * r * 0.93, out * r * 0.78, pen(on, 0.0010, WHITE));
        let (text, height) = (format!("{mark:.digits$}"), r * 0.175);
        // Long numbers move toward the middle, so that they do not touch their marks.
        let near = 0.60 - 0.05 * (text.len() as f32 - 2.0).max(0.0);
        ink.text(on, out * r * near - Vec2::Y * height / 2.0, 0.0, height, pen(on, 0.0008, WHITE), &text);
    }
    let height = (r * 0.17).min(r * 0.9 / width(&g.label).max(0.1));
    ink.text(on, Vec2::new(0.0, -r * 0.84), 0.0, height, pen(on, 0.0008, SOFT), &g.label);
    let Some(value) = value.map(|v| g.unit.map_or(v, |u| u.of(v))) else { return };
    let out = turned(angle(value, g.range));
    ink.line(on, -out * r * 0.14, out * r * 0.84, pen(on, 0.0020, AMBER));
    ink.area(on, &circle(r * 0.09), WHITE);
}

pub fn digits(ink: &mut Ink, on: &Surface, d: &Digits, value: Option<f64>) {
    let h = on.half;
    ink.area(on, &on.outline(), FACE);
    let number = value.map(|v| d.unit.map_or(v, |u| u.of(v)));
    let text = match number {
        None => "---".to_string(),
        Some(seconds) if d.input == CLOCK => format!("{}:{:02}", seconds as u64 / 60, seconds as u64 % 60),
        Some(v) => {
            let parts = 10f64.powi(d.decimals as i32);
            // The addition takes the sign from a zero.
            format!("{:.*}", d.decimals as usize, (v * parts).round() / parts + 0.0)
        }
    };
    let edge = h.x - h.y * 0.35;
    let letters = |height: f32, color| crate::ink::Pen::new(height * 0.12, color);
    let longest = width(&text).max(width("0000"));
    if h.x > h.y * 3.0 || d.label.is_empty() {
        // The label stands beside the number, and both share the length of the face.
        let label = width(&d.label) * 0.8;
        let height = (h.y * 1.3).min(edge * 2.0 / (longest + label + if label > 0.0 { 0.5 } else { 0.0 }));
        ink.text(on, Vec2::new(edge, -height / 2.0), 1.0, height, letters(height, color(d.color)), &text);
        ink.text(on, Vec2::new(-edge, -height / 2.0), -1.0, height * 0.8, letters(height * 0.8, SOFT), &d.label);
    } else {
        let height = h.y.min(edge * 2.0 / longest);
        ink.text(on, Vec2::new(edge, -h.y * 0.8), 1.0, height, letters(height, color(d.color)), &text);
        let height = (h.y * 0.42).min(edge * 2.0 / width(&d.label));
        ink.text(on, Vec2::new(-edge, h.y * 0.42), -1.0, height, letters(height, SOFT), &d.label);
    }
}

pub fn lamps(ink: &mut Ink, on: &Surface, l: &Lamps, cabin: &Cabin) {
    let columns = l.columns as usize;
    let rows = l.lamps.len().div_ceil(columns).max(1);
    let cell = on.half * 2.0 / Vec2::new(columns as f32, rows as f32);
    // All texts have the size of the longest one.
    let longest = l.lamps.values().map(|lamp| width(&lamp.text)).fold(0.1, f32::max);
    let height = (cell.y * 0.40).min(cell.x * 0.80 / longest);
    for (i, lamp) in l.lamps.values().enumerate() {
        let (x, y) = ((i % columns) as f32 + 0.5, (i / columns) as f32 + 0.5);
        let at = Vec2::new(x * cell.x - on.half.x, on.half.y - y * cell.y);
        let half = cell / 2.0 - cell.min_element() * 0.04;
        let lit = cabin.holds(&lamp.when);
        // Lamps that demand attention light up as a whole, and the others only with their letters.
        let urgent = matches!(lamp.color, Paint::Amber | Paint::Red);
        let (face, letters, share) = match (lit, urgent) {
            (true, true) => (color(lamp.color), Color::BLACK, 0.17),
            (true, false) => (DARK, color(lamp.color), 0.15),
            (false, _) => (DARK, UNLIT, 0.10),
        };
        ink.area(on, &[Vec2::new(-half.x, -half.y), Vec2::new(half.x, -half.y), half, Vec2::new(-half.x, half.y)].map(|c| at + c), face);
        ink.text(on, at - Vec2::Y * height / 2.0, 0.0, height, crate::ink::Pen::new(height * share, letters), &lamp.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::tests::surface;
    use kazakiri_data::instrument::Instrument;

    #[test]
    fn needles_follow_the_value_within_the_scale() {
        let text = "at = [0, 0, 0]\nsize = '0.2m'\ntype = 'gauge'\ninput = 'fuel'\nunit = 't'\nlabel = 'FUEL'\nrange = [0, 8]\nstep = 2";
        let Instrument::Gauge(g) = toml::from_str(text).unwrap() else { panic!() };
        let on = surface(true);
        let tip = |value: Option<f64>| {
            let mut ink = Ink::default();
            gauge(&mut ink, &on, &g, value);
            assert!(ink.places(&on).iter().all(|p| on.holds(*p, -0.001)));
            ink.colored(AMBER).into_iter().map(|p| p.truncate()).max_by(|a, b| a.length().total_cmp(&b.length()))
        };
        assert!(tip(Some(4000.0)).unwrap().normalize().distance(Vec2::Y) < 0.05, "half of the scale is at the top");
        assert!(tip(Some(1000.0)).unwrap().x < 0.0 && tip(Some(7000.0)).unwrap().x > 0.0);
        assert_eq!(tip(Some(9000.0)), tip(Some(8000.0)), "the needle stops at the end");
        assert_eq!(tip(None), None, "a missing component leaves the scale without a needle");
    }

    #[test]
    fn numbers_are_written_as_their_input_demands() {
        let written = |entries: &str, value: Option<f64>| {
            let Instrument::Digits(d) = toml::from_str(&format!("type = 'digits'\nat = [0, 0, 0]\nsize = ['0.1m', '0.02m']\n{entries}")).unwrap() else { panic!() };
            let mut ink = Ink::default();
            digits(&mut ink, &surface(false), &d, value);
            ink.texts[0].0.clone()
        };
        assert_eq!(written("input = 'clock'", Some(754.9)), "12:34");
        assert_eq!(written("input = 'fuel'\nunit = 't'\ndecimals = 1", Some(3460.0)), "3.5");
        assert_eq!([written("input = 'climb'", Some(-0.3)), written("input = 'climb'", Some(-0.6))], ["0", "-1"]);
        assert_eq!(written("input = 'gun.count'", None), "---");
    }

    #[test]
    fn numbers_have_the_digits_that_the_step_needs() {
        assert_eq!([2.0, 0.5, 0.25, 10.0, 0.1].map(decimals), [0, 1, 2, 0, 1]);
    }

    #[test]
    fn radars_from_one_direction_have_marks_of_their_own() {
        let roles = [RadarRole::Search, RadarRole::Fire, RadarRole::Seeker].map(|r| mark(r).2);
        assert!(roles.windows(2).all(|w| w[0] - w[1] > MARK * 1.35 && w[0] > w[1]), "the frame of one mark would cover the next letter");
        // Two search radars that do not share a mark stand beside each other.
        assert!(2.0 * roles[0] * (SHARED.to_radians() as f32 / 2.0).sin() > MARK * 0.7 * 1.05);
    }

    #[test]
    fn the_ground_fills_the_side_below_the_horizon() {
        let r = 0.1;
        let size = |corners: &[Vec2]| (0..corners.len()).map(|i| corners[i].perp_dot(corners[(i + 1) % corners.len()])).sum::<f32>().abs() / 2.0;
        let whole = size(&circle(r));
        let half = half_of(&circle(r), |p| -p.y);
        assert!((size(&half) / whole - 0.5).abs() < 0.01 && half.iter().all(|p| p.y < 1e-6));
        assert!(half_of(&circle(r), |_| -1.0).is_empty() && half_of(&circle(r), |_| 1.0).len() == 40);
    }
}
