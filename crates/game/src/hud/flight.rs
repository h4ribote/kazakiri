//! Speed, altitude, attitude and the state of the aircraft. Symbols lie in the direction in the world that they stand for.

use super::{AMBER, DIM, Frame, GREEN, RED, WHITE, left_column, right_column};
use crate::canvas::{Align, Canvas, turned, width};
use crate::pilot::Hands;
use crate::words::{Words, bearing};
use bevy::prelude::{Color, Vec2};
use kazakiri_data::unit::component::RadarRole;
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::{Aircraft, State, air};

pub const KNOTS: f64 = 3600.0 / 1852.0;
/// Share of the fuel capacity that counts as little.
const LITTLE_FUEL: f64 = 0.15;

/// Approach speed near the sea in metres per second, at which the aircraft also takes off.
pub fn landing_speed(craft: &Aircraft) -> f64 {
    craft.spec.performance.landing_speed.at(air::at(0.0).sound)
}

pub fn draw(canvas: &mut Canvas, frame: &Frame, hands: &Hands) {
    let unit = frame.unit;
    let (Some(state), Some(craft)) = (unit.flight(), &unit.kind.aircraft) else { return };
    let size = canvas.size;
    let middle = size.x / 2.0;
    symbols(canvas, frame, state, frame.session.shown(unit).1);
    canvas.notice(Vec2::new(middle, 14.0), Align::Center, 26.0, GREEN, bearing(state.forward()));

    let flow = state.flow();
    let ground = frame.session.world.terrain.surface(state.position.x, state.position.z);
    let height = (state.position.y - ground - craft.spec.center.y).max(0.0);
    let Vec2 { x: left, y: top } = left_column(canvas);
    canvas.plate(Vec2::new(left - 94.0, top - 22.0), Vec2::new(left, top + 95.0), 1.0);
    canvas.text(Vec2::new(left, top - 22.0), Align::Right, 14.0, DIM, frame.words.speed);
    canvas.text(Vec2::new(left, top), Align::Right, 26.0, GREEN, format!("{:.0} kt", state.indicated_speed() * KNOTS));
    canvas.text(Vec2::new(left, top + 34.0), Align::Right, 17.0, GREEN, format!("M {:.2}\nG {:4.1}\nA {:4}", flow.mach, state.load.y, flow.alpha.to_degrees().round() as i32));
    let right = right_column(canvas, frame.show);
    canvas.plate(right - Vec2::Y * 22.0, right + Vec2::new(110.0, 74.0), 1.0);
    canvas.text(right - Vec2::Y * 22.0, Align::Left, 14.0, DIM, frame.words.altitude);
    canvas.text(right, Align::Left, 26.0, GREEN, format!("{:.0} m", state.position.y));
    canvas.text(right + Vec2::Y * 34.0, Align::Left, 17.0, GREEN, format!("{:+} m/s\nAGL {height:.0}", state.velocity.y.round() as i32));

    status(canvas, frame.words, state, state.fuel < LITTLE_FUEL * *craft.spec.mass.fuel, unit.controls.lever, (unit.controls.gear, unit.controls.flaps, unit.controls.brake));
    stick(canvas, hands.stick);

    let incoming = frame.session.world.threats(unit.id).iter().any(|t| t.role == RadarRole::Seeker);
    let at = Vec2::new(middle, size.y * 0.25);
    if let Some(text) = warning(frame.words, state, craft, height, unit.controls.gear) {
        canvas.notice(at, Align::Center, 32.0, AMBER, text);
    }
    if incoming {
        // The room stays reserved in both halves of the beat, so that captions do not jump.
        canvas.reserve(at + Vec2::new(-130.0, -44.0), at + Vec2::new(130.0, -4.0));
        if frame.blink() {
            canvas.text(at - Vec2::Y * 42.0, Align::Center, 32.0, RED, frame.words.missile_warning);
        }
    }
}

fn symbols(canvas: &mut Canvas, frame: &Frame, state: &State, attitude: DQuat) {
    let lens = &frame.lens;
    let nose = attitude * DVec3::NEG_Z;

    // Horizon and pitch ladder around the heading of the aircraft.
    let heading = nose.with_y(0.0).normalize_or(DVec3::NEG_Z);
    let side = heading.cross(DVec3::Y);
    for degrees in (-80..=80).step_by(10) {
        let angle = (degrees as f64).to_radians();
        let middle = heading * angle.cos() + DVec3::Y * angle.sin();
        // Only the part of the ladder near the nose is of interest.
        if middle.angle_between(nose) > 0.36 {
            continue;
        }
        let (near, far) = if degrees == 0 { (0.05, 0.42) } else { (0.05, 0.13) };
        for s in [-1.0, 1.0] {
            let (Some(a), Some(b)) = (lens.direction(middle + side * s * near), lens.direction(middle + side * s * far)) else { continue };
            if degrees < 0 {
                let gap = (b - a) / 5.0;
                [0.0, 2.0, 4.0].iter().for_each(|k| canvas.line(a + gap * *k, a + gap * (*k + 1.0), 1.4, DIM));
            } else {
                canvas.line(a, b, 1.4, if degrees == 0 { GREEN } else { DIM });
            }
            let tick = DVec3::Y * -0.018 * (degrees as f64).signum();
            if degrees != 0
                && let Some(c) = lens.direction(middle + side * s * far + tick)
            {
                canvas.line(b, c, 1.4, DIM);
            }
        }
    }

    let size = 8.0;
    if let (Some(at), Some(right), Some(up)) = (lens.direction(nose), lens.direction(nose + attitude * DVec3::X * 0.01), lens.direction(nose + attitude * DVec3::Y * 0.01)) {
        let (right, up) = ((right - at).normalize_or(Vec2::X) * size, (up - at).normalize_or(Vec2::NEG_Y) * size);
        canvas.path(&[at - right * 3.0, at - right, at - up, at + right, at + right * 3.0], 1.8, GREEN);
    }
    if state.velocity.length() > 15.0
        && let Some(path) = lens.direction(state.velocity)
    {
        canvas.circle(path, size, 1.8, GREEN);
        for d in [Vec2::X, Vec2::NEG_X, Vec2::NEG_Y] {
            canvas.line(path + d * size, path + d * size * 2.1, 1.8, GREEN);
        }
    }
}

/// Position of the stick within its travel, at the lower edge.
fn stick(canvas: &mut Canvas, stick: Vec2) {
    let (middle, radius) = (Vec2::new(canvas.size.x / 2.0, canvas.size.y - 62.0), 44.0);
    canvas.reserve(middle - radius, middle + radius);
    canvas.circle(middle, radius, 1.4, DIM);
    for i in 0..4 {
        let d = turned(i as f32 * std::f32::consts::FRAC_PI_2);
        canvas.line(middle + d * (radius - 5.0), middle + d * radius, 1.4, DIM);
    }
    let tip = middle + stick * radius;
    canvas.line(middle, tip, 1.6, AMBER);
    canvas.circle(tip, 5.0, 2.0, AMBER);
}

/// Upper left corner of the power, the fuel and what is extended.
pub fn status_corner(canvas: &Canvas) -> Vec2 {
    Vec2::new(20.0, canvas.size.y - 108.0)
}

fn status(canvas: &mut Canvas, words: &Words, state: &State, thirsty: bool, lever: f64, (gear, flaps, brake): (bool, bool, bool)) {
    let corner = status_corner(canvas);
    canvas.plate(corner - Vec2::Y * 4.0, corner + Vec2::new(176.0, 76.0), 1.0);
    let power = if lever > 1.0 { words.reheat.to_string() } else { format!("{:.0} %", lever * 100.0) };
    canvas.text(corner, Align::Left, 14.0, DIM, words.power);
    canvas.text(corner + Vec2::new(78.0, -3.0), Align::Left, 18.0, if lever > 1.0 { AMBER } else { GREEN }, power);
    canvas.text(corner + Vec2::Y * 26.0, Align::Left, 14.0, DIM, words.fuel);
    canvas.text(corner + Vec2::new(78.0, 23.0), Align::Left, 18.0, if thirsty { AMBER } else { GREEN }, format!("{:.1} t", state.fuel / 1000.0));
    let mut x = 0.0;
    for (name, wanted, now) in [(words.gear, gear, state.gear), (words.flaps, flaps, state.flaps), (words.brake, brake, 1.0)] {
        if wanted || (now > 0.01 && now < 1.0) {
            let moving = (now - wanted as u8 as f64).abs() > 0.02;
            canvas.text(corner + Vec2::new(x, 54.0), Align::Left, 16.0, if moving { AMBER } else { WHITE }, name);
            x += width(name, 16.0) + 10.0;
        }
    }
}

/// The most urgent thing that the pilot must do.
fn warning(words: &Words, state: &State, craft: &Aircraft, height: f64, gear: bool) -> Option<&'static str> {
    if state.on_wheels {
        return None;
    }
    let flow = state.flow();
    let sink = -state.velocity.y;
    if sink > 8.0 && height / sink < 6.0 {
        Some(words.pull_up)
    } else if flow.alpha > craft.spec.wing.stall * 0.97 {
        Some(words.stall)
    } else if state.fuel <= 0.0 {
        Some(words.no_fuel)
    } else if height < 120.0 && flow.speed < 1.33 * landing_speed(craft) && !gear && sink > 0.0 {
        Some(words.gear_up)
    } else {
        None
    }
}

/// Color of something that is fine, or not.
pub fn grade(good: bool) -> Color {
    if good { GREEN } else { AMBER }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::Library;
    use kazakiri_sim::Kinds;

    #[test]
    fn warnings_name_the_danger() {
        let library = Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        let craft = kinds.get(&"std:interceptor".into()).unwrap().aircraft.as_ref().unwrap();
        let words = Words::of("en");
        let warn = |velocity: DVec3, height: f64, gear: bool, change: fn(&mut State)| {
            let mut s = State::airborne(craft, DVec3::Y * height, velocity);
            change(&mut s);
            warning(&words, &s, craft, height, gear)
        };
        assert_eq!(warn(DVec3::new(0.0, 0.0, -200.0), 100.0, false, |_| {}), None);
        assert_eq!(warn(DVec3::new(0.0, -60.0, -200.0), 300.0, false, |_| {}), Some("PULL UP"));
        assert_eq!(warn(DVec3::new(0.0, -60.0, -200.0), 3000.0, false, |_| {}), None);
        assert_eq!(warn(DVec3::new(0.0, -3.0, -75.0), 90.0, false, |_| {}), Some("GEAR"));
        assert_eq!(warn(DVec3::new(0.0, -3.0, -75.0), 90.0, true, |_| {}), None);
        assert_eq!(warn(DVec3::new(0.0, 0.0, -200.0), 900.0, false, |s| s.fuel = 0.0), Some("NO FUEL"));
        assert_eq!(warn(DVec3::new(0.0, 0.0, -90.0), 900.0, false, |s| s.attitude = DQuat::from_rotation_x(0.5)), Some("STALL"));
    }

    #[test]
    fn limits_follow_from_the_aircraft() {
        let folder = tempfile::tempdir().unwrap();
        let packs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
        let text = std::fs::read_to_string(packs.join("std/units/interceptor.toml")).unwrap().replace("landing_speed = \"138kt\"", "landing_speed = \"100kt\"").replace("area = \"48.5m2\"", "area = \"92m2\"").replace("model = ", "# model = ");
        // Without components and a model the definition stands alone.
        let alone = text.split("[components").next().unwrap();
        std::fs::create_dir_all(folder.path().join("slow/units")).unwrap();
        std::fs::write(folder.path().join("slow/pack.toml"), "name = 'Slow'\nversion = '1'").unwrap();
        std::fs::write(folder.path().join("slow/units/glider.toml"), alone).unwrap();
        let kinds = Kinds::new(&Library::load(folder.path()).unwrap()).unwrap();
        let craft = kinds.get(&"slow:glider".into()).unwrap().aircraft.as_ref().unwrap();
        assert!((landing_speed(craft) * KNOTS - 100.0).abs() < 1e-6);
        let state = State::airborne(craft, DVec3::Y * 90.0, DVec3::new(0.0, -3.0, -75.0));
        assert_eq!(warning(&Words::of("en"), &state, craft, 90.0, false), None, "75 m/s is no landing with this aircraft");
    }
}
