//! State of a helicopter: speed, height, power and fuel, a figure that shows the drift over the ground, and what the pilot must act on.

use super::flight::{Danger, KNOTS, grade, landing, stick};
use super::{AMBER, DENSE, DIM, Frame, GREEN, OUTSIDE, RED, WHITE, by_itself, left_column, right_column, sight, state_rows, warning_place};
use crate::canvas::{Align, Canvas, turned};
use crate::settings::Piloting;
use crate::words::degrees;
use bevy::prelude::{Alpha, Color, Vec2};
use kazakiri_sim::deck::Floor;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::rotor::{Helicopter, OVER_WATER, SLOPE, State};

/// Share of the fuel capacity that counts as little, and share of the thrust that counts as much.
const LITTLE_FUEL: f64 = 0.15;
const STRAINED: f64 = 0.9;
/// Speed in m/s at which the arrow of the drift reaches the rim of the figure.
const DRIFT: f64 = 20.0;
/// Time in seconds that the warning about land ahead looks forward, and speed in m/s below which the pilot sees by himself where he goes.
const FORESIGHT: f64 = 4.0;
const SLOW: f64 = 15.0;
/// Height in metres and sink rate in m/s of an approach, in which the gear must be out and the ground below matters.
const APPROACH: f64 = 40.0;
const SINKS: f64 = 0.5;

pub fn is_thirsty(state: &State, craft: &Helicopter) -> bool {
    state.fuel < LITTLE_FUEL * *craft.spec.mass.fuel
}

/// Ground, water or deck below a helicopter.
pub fn floor<'a>(frame: &'a Frame, craft: &Helicopter) -> Floor<'a> {
    frame.session.world.floor(frame.unit.position - DVec3::Y * craft.spec.center.y)
}

/// Height of the wheels above that.
pub fn height(floor: &Floor, position: DVec3, craft: &Helicopter) -> f64 {
    (position.y - floor.surface(position.x, position.z) - craft.spec.center.y).max(0.0)
}

/// Dangers to a flying helicopter, the most urgent one first.
pub fn dangers(state: &State, craft: &Helicopter, terrain: &Floor, gear: bool) -> Vec<Danger> {
    if state.on_ground {
        return vec![];
    }
    let (v, height) = (state.velocity, height(terrain, state.position, craft));
    let ahead = (1..=8).map(|i| state.position + v * (FORESIGHT * i as f64 / 8.0));
    let hits = v.with_y(0.0).length() > SLOW && ahead.into_iter().any(|p| p.y - craft.spec.center.y < terrain.surface(p.x, p.z));
    // Under power nobody comes down on water.
    let lands = height < APPROACH && -v.y > SINKS && (!state.driven() || terrain.ground(state.position.x, state.position.z) >= 0.0);
    let slope = || terrain.normal(state.position.x, state.position.z).angle_between(DVec3::Y);
    let all = [
        (Danger::PullUp, hits),
        (Danger::NoFuel, state.fuel <= 0.0),
        (Danger::Engine, state.broken),
        (Danger::GearUp, lands && craft.spec.gear.is_some() && !gear),
        (Danger::Steep, lands && state.driven() && slope() > SLOPE),
    ];
    all.into_iter().filter(|(_, present)| *present).map(|(danger, _)| danger).collect()
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let unit = frame.unit;
    let (Some(state), Some(craft)) = (unit.hover(), &unit.kind.helicopter) else { return };
    let floor = floor(frame, craft);
    sight::draw(canvas, frame);
    path(canvas, frame, state.velocity);
    numbers(canvas, frame, state, height(&floor, frame.position, craft));
    figure(canvas, frame, state.velocity - floor.frame(state.position));
    block(canvas, frame, state, craft);
    if frame.piloting == Piloting::Stick {
        stick(canvas, frame.hands.stick);
    }
    if let Some(danger) = dangers(state, craft, &floor, unit.controls.wish.gear).first() {
        canvas.notice(warning_place(canvas), Align::Center, 32.0, AMBER, frame.words.danger(*danger));
    }
}

/// Mark in the picture toward which the unit moves, as soon as it is under way.
pub fn path(canvas: &mut Canvas, frame: &Frame, velocity: DVec3) {
    let Some(at) = frame.lens.direction(velocity).filter(|_| velocity.length() > SLOW) else { return };
    let size = 7.0;
    canvas.reserve(at - size * 2.0, at + size * 2.0);
    canvas.circle(at, size, 1.6, GREEN);
    for d in [Vec2::X, Vec2::NEG_X, Vec2::NEG_Y] {
        canvas.line(at + d * size, at + d * size * 2.0, 1.6, GREEN);
    }
}

/// Lower right corner of the numbers, below which the help with its many lines fits.
pub fn numbers_end(canvas: &Canvas) -> Vec2 {
    left_column(canvas) + Vec2::Y * 42.0
}

/// Width and height of the numbers.
pub const NUMBERS: Vec2 = Vec2::new(112.0, 134.0);

/// Speed, and height above the ground with the rate of climb.
fn numbers(canvas: &mut Canvas, frame: &Frame, state: &State, height: f64) {
    let words = frame.words;
    let end = numbers_end(canvas);
    canvas.plate(end - NUMBERS, end, DENSE);
    let (left, top) = (end.x, end.y - NUMBERS.y + 22.0);
    canvas.text(Vec2::new(left, top - 22.0), Align::Right, 14.0, DIM, words.speed);
    canvas.text(Vec2::new(left, top), Align::Right, 26.0, GREEN, format!("{:.0} kt", state.indicated_speed() * KNOTS));
    canvas.text(Vec2::new(left, top + 36.0), Align::Right, 14.0, DIM, words.height);
    // Low above the ground every half metre counts.
    let shown = if height < 10.0 { format!("{height:.1} m") } else { format!("{height:.0} m") };
    canvas.text(Vec2::new(left, top + 54.0), Align::Right, 26.0, GREEN, shown);
    let climb = state.velocity.y;
    let color = if climb < -5.0 && height < APPROACH { AMBER } else { GREEN };
    canvas.text(Vec2::new(left, top + 90.0), Align::Right, 17.0, color, format!("{:+.0} m/s", climb + 0.0));
}

/// The helicopter from above with the direction of the view at the top: its nose, its drift over the ground or a ship below, and where the gun points.
fn figure(canvas: &mut Canvas, frame: &Frame, drift: DVec3) {
    let radius = 46.0;
    let middle = right_column(canvas, frame.handling, frame.show) + Vec2::new(radius + 2.0, radius - 26.0);
    canvas.disc(middle, radius, Color::srgba(0.0, 0.05, 0.08, 0.55));
    canvas.reserve(middle - radius, middle + radius);
    for share in [0.5, 1.0] {
        canvas.circle(middle, radius * share, 1.2, DIM.with_alpha(0.4));
    }
    let view = degrees(frame.forward());
    let relative = |direction| (degrees(direction) - view).to_radians() as f32;
    let half = frame.lens.half_width();
    for side in [-half, half] {
        canvas.line(middle, middle + turned(side) * radius, 1.0, WHITE.with_alpha(0.3));
    }
    let nose = turned(relative(frame.unit.forward()));
    let side = nose.perp() * 5.0;
    canvas.path(&[middle + nose * 17.0, middle + side + nose * 5.0, middle + side * 0.4 - nose * 17.0, middle - side * 0.4 - nose * 17.0, middle - side + nose * 5.0, middle + nose * 17.0], 1.8, GREEN);
    if let Some(lay) = &frame.lay {
        canvas.line(middle + turned(relative(lay.direction)) * 20.0, middle + turned(relative(lay.direction)) * (radius - 5.0), 2.0, AMBER);
    }
    let drift = drift.with_y(0.0);
    if drift.length() > 0.3 {
        let tip = middle + turned(relative(drift)) * radius * (drift.length() / DRIFT).min(1.0) as f32;
        canvas.line(middle, tip, 2.4, WHITE);
        canvas.disc(tip, 3.5, WHITE);
    }
}

/// Power, fuel, the gear and what the helicopter does by itself, above the condition at the lower left.
fn block(canvas: &mut Canvas, frame: &Frame, state: &State, craft: &Helicopter) {
    let words = frame.words;
    let power = if state.broken {
        (words.broken.to_string(), RED)
    } else if state.on_ground && state.rotor < 0.95 {
        (words.starting.to_string(), AMBER)
    } else {
        (format!("{:.0} %", state.effort * state.power * 100.0), grade(state.effort < STRAINED && state.driven()))
    };
    let mut rows = vec![(words.torque, power), (words.fuel, (format!("{:.0} kg", state.fuel), grade(!is_thirsty(state, craft))))];
    if craft.spec.gear.is_some() {
        let (text, color) = match state.gear {
            g if g >= 1.0 => (words.down, GREEN),
            g if g <= 0.0 => (words.up, DIM),
            _ => (words.moving, AMBER),
        };
        rows.push((words.gear, (text.into(), color)));
    }
    state_rows(canvas, frame, &rows);
    if let Some(text) = doing(frame) {
        by_itself(canvas, &text, OUTSIDE);
    }
}

/// Height in metres above the end of a descent over water from which the display tells why it ends.
const NEAR_THE_END: f64 = 3.0;

/// Whether the pilot asks for a descent that the assistance ends above the water.
fn stops_over_water(frame: &Frame) -> bool {
    let (Some(state), Some(craft)) = (frame.unit.hover(), &frame.unit.kind.helicopter) else { return false };
    let (floor, at) = (floor(frame, craft), state.position);
    frame.unit.controls.wish.climb < 0.0 && state.driven() && floor.ground(at.x, at.z) < 0.0 && at.y - craft.stature(state.gear) < OVER_WATER + NEAR_THE_END
}

/// What the helicopter goes on doing while no key is held, or why it does not follow one.
pub fn doing(frame: &Frame) -> Option<String> {
    let grip = &frame.hands.grip;
    if frame.unit.grounded() {
        return Some(frame.words.climb_to_start.into());
    }
    let kept = match frame.piloting {
        _ if stops_over_water(frame) => Some(frame.words.over_water),
        Piloting::Keys => grip.cruise.map(|_| frame.words.cruises),
        Piloting::Stick => grip.hovers.then_some(frame.words.hovers),
    };
    landing(frame).or(kept.map(String::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kazakiri_data::Library;
    use kazakiri_sim::Kinds;
    use kazakiri_sim::glam::DQuat;

    #[test]
    fn dangers_follow_from_the_flight_and_the_land() {
        let kinds = Kinds::new(&Library::load(&kazakiri_testing::packs()).unwrap()).unwrap();
        let terrain = crate::tests::ready::terrain(&kazakiri_testing::library(), "test:archipelago");
        let craft = |unit: &str| kinds.get(&unit.into()).unwrap().helicopter.clone().unwrap();
        let (blue, red) = (craft("std:helicopter"), craft("std:red_helicopter"));
        let strip = &terrain.strips[0];
        let above = |craft: &Helicopter, place: DVec3, height: f64, velocity: DVec3| State::airborne(craft, place.with_y(terrain.surface(place.x, place.z) + craft.spec.center.y + height), velocity, DQuat::IDENTITY);
        let field = strip.center;
        let found = |craft: &Helicopter, state: &State, gear: bool| dangers(state, craft, &Floor::from(&*terrain), gear);
        assert_eq!(found(&blue, &above(&blue, field, 20.0, DVec3::NEG_Y * 4.0), true), []);
        assert_eq!(found(&red, &above(&red, field, 20.0, DVec3::NEG_Y * 4.0), false), [Danger::GearUp]);
        assert_eq!(found(&red, &above(&red, field, 200.0, DVec3::NEG_Y * 4.0), false), []);
        // Straight at the ground with speed, but not in a steep and slow descent.
        assert_eq!(found(&blue, &above(&blue, field, 30.0, DVec3::new(0.0, -10.0, -50.0)), true), [Danger::PullUp]);
        let mut hurt = above(&blue, field, 200.0, DVec3::NEG_Z * 40.0);
        (hurt.broken, hurt.fuel) = (true, 0.0);
        assert_eq!(found(&blue, &hurt, true), [Danger::NoFuel, Danger::Engine]);
        // Somewhere on the mountains the ground is too steep to stand on.
        let steep = (0..200).map(|i| DVec3::new(-4000.0 + 40.0 * i as f64, 0.0, 0.0)).find(|p| terrain.ground(p.x, p.z) > 50.0 && terrain.normal(p.x, p.z).angle_between(DVec3::Y) > 1.3 * SLOPE).unwrap();
        assert_eq!(found(&blue, &above(&blue, steep, 10.0, DVec3::NEG_Y * 2.0), true), [Danger::Steep]);
        // Over water a descent under power needs no gear, and one without engines ends there.
        let sea = (0..200).map(|i| DVec3::new(-20_000.0 + 200.0 * i as f64, 0.0, 0.0)).find(|p| terrain.ground(p.x, p.z) < -20.0).unwrap();
        let mut low = above(&red, sea, 20.0, DVec3::NEG_Y * 4.0);
        assert_eq!(found(&red, &low, false), []);
        (low.power, low.broken) = (0.0, true);
        assert_eq!(found(&red, &low, false)[..2], [Danger::Engine, Danger::GearUp]);
        hurt.on_ground = true;
        assert_eq!(found(&blue, &hurt, true), []);
    }
}
