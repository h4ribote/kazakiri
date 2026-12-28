//! Speed, altitude, attitude and the state of the aircraft. Symbols lie in the direction in the world that they stand for.

use super::combat::{ROW, Row, equipment, stick_place};
use super::sight::{barrel, gunsight};
use super::warnings::{Urgency, Warning};
use super::{AMBER, DIM, Frame, GREEN, OUTSIDE, RED, Show, WHITE, beside_map, by_itself, glide, helicopter};
use crate::canvas::{Align, Canvas, turned, width};
use crate::hands::Handling;
use crate::words::bearing;
use bevy::prelude::{Color, Vec2};
use kazakiri_sim::glam::{DQuat, DVec2, DVec3};
use kazakiri_sim::pilot::{Approach, Field, Landing};
use kazakiri_sim::{Aircraft, State, UnitId};
use kazakiri_terrain::layout::NameKind;

pub const KNOTS: f64 = 3600.0 / 1852.0;
/// Place of the landing lamp beside the altitude.
const LAMP: Vec2 = Vec2::new(-44.0, 40.0);
/// Share of the fuel capacity that counts as little.
const LITTLE_FUEL: f64 = 0.15;

/// Height of the wheels above ground, water or a deck.
pub fn height(frame: &Frame, state: &State, craft: &Aircraft) -> f64 {
    let wheels = state.position - DVec3::Y * craft.spec.center.y;
    (wheels.y - frame.session.world.floor(wheels).surface(wheels.x, wheels.z)).max(0.0)
}

pub fn is_thirsty(state: &State, craft: &Aircraft) -> bool {
    state.fuel < LITTLE_FUEL * *craft.spec.mass.fuel
}

/// Upper ends of the speed on the left and of the altitude on the right. They stand below the haze of the horizon, and higher while the help needs the room. The altitude stays beside the large map.
pub fn columns(canvas: &Canvas, show: &Show) -> [Vec2; 2] {
    let y = canvas.size.y * if show.help { 0.35 } else { 0.56 };
    [Vec2::new(canvas.size.x / 2.0 - 345.0, y), Vec2::new(beside_map(canvas, Handling::Aircraft, show, 345.0, 130.0), y)]
}

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let unit = frame.unit;
    let (Some(state), Some(craft)) = (unit.flight(), &unit.kind.aircraft) else { return };
    glide::draw(canvas, frame, state, craft, columns(canvas, frame.show)[1] + LAMP);
    symbols(canvas, frame, state, frame.session.shown(unit).1);
    gunsight(canvas, frame);
    bombsight(canvas, frame, state);
    let (at, half) = (Vec2::new(canvas.size.x / 2.0, 14.0), Vec2::new(width("000", 26.0) / 2.0, 0.0));
    canvas.plate(at - half, at + half + Vec2::Y * 28.0, 1.0);
    canvas.text(at, Align::Center, 26.0, GREEN, bearing(state.forward()));

    let flow = state.flow();
    let height = height(frame, state, craft);
    let [left, right] = columns(canvas, frame.show);
    let mut beside = vec![format!("M {:.2}", flow.mach), format!("G {:4.1}", state.load.y)];
    if is_steep(state, craft) {
        beside.push(format!("A {:4}", flow.alpha.to_degrees().round() as i32));
    }
    let wanted = glide::wanted(state, craft);
    if let Some(wanted) = wanted {
        beside.insert(0, format!("{} {:.0}", frame.words.approach, wanted * KNOTS));
    }
    column(canvas, left, Align::Right, format!("{:.0} kt", state.indicated_speed() * KNOTS), glide::speed_shade(state.indicated_speed(), wanted), &beside);
    let mut beside = vec![format!("{:+} m/s", state.velocity.y.round() as i32)];
    if height < LOW {
        beside.push(format!("AGL {height:.0}"));
    }
    column(canvas, right, Align::Left, format!("{:.0} m", state.position.y), GREEN, &beside);

    block(canvas, frame, state, craft);
    stick(canvas, frame);
    if let Some(text) = held(frame) {
        by_itself(canvas, &text, OUTSIDE);
    }
}

/// The most urgent danger to a unit in the air.
pub fn warning(frame: &Frame) -> Option<Warning> {
    let unit = frame.unit;
    let dangers = if let (Some(state), Some(craft)) = (unit.flight(), &unit.kind.aircraft) {
        dangers(state, craft, height(frame, state, craft), unit.controls.gear)
    } else if let (Some(state), Some(craft)) = (unit.hover(), &unit.kind.helicopter) {
        helicopter::dangers(state, craft, &helicopter::floor(frame, craft), unit.controls.wish.gear)
    } else {
        vec![]
    };
    dangers.first().map(|d| Warning::new(if *d == Danger::PullUp { Urgency::Crash } else { Urgency::Danger }, 32.0, AMBER, frame.words.danger(*d)))
}

/// Height above ground in metres below which it is of interest.
pub const LOW: f64 = 1500.0;

/// Whether the angle of attack is of interest: during an approach, and near the stall.
pub fn is_steep(state: &State, craft: &Aircraft) -> bool {
    (state.gear > 0.5 && !state.on_wheels) || state.flow().alpha > craft.spec.wing.stall * 0.6
}

/// Large number with small ones below it.
fn column(canvas: &mut Canvas, at: Vec2, align: Align, large: String, color: Color, small: &[String]) {
    let across = small.iter().map(|t| width(t, 17.0)).fold(width(&large, 26.0), f32::max) * if align == Align::Right { -1.0 } else { 1.0 };
    let (a, b) = (at + Vec2::Y * 3.0, at + Vec2::new(across, 32.0 + small.len() as f32 * 20.4));
    canvas.plate(a.min(b), a.max(b), 1.0);
    canvas.text(at, align, 26.0, color, large);
    canvas.text(at + Vec2::Y * 32.0, align, 17.0, GREEN, small.join("\n"));
}

/// What the automatic pilot does with the aircraft while the player has not the stick.
pub fn held(frame: &Frame) -> Option<String> {
    let crew = frame.session.world.held_on_deck(frame.unit).and_then(|c| frame.words.crew(c));
    crew.or_else(|| landing(frame)).or_else(|| frame.hands.held.map(|_| frame.words.held.into()))
}

/// Landing that the automatic pilot carries out for the player.
pub fn landing(frame: &Frame) -> Option<String> {
    let layout = frame.session.world.terrain.layout();
    let by_ship = |ship: UnitId| frame.session.world.get(ship).map(|s| (s.label.get(frame.language), (s.position - frame.position).with_y(0.0).length()));
    let goal = match frame.unit.controls.landing.as_ref()? {
        Landing::Runway(approach) => {
            match approach.field() {
                Field::Strip(i) => {
                    let center = frame.session.world.terrain.strips[i].center;
                    let far = |at: DVec2| at.distance(DVec2::new(center.x, center.z));
                    let name = layout.names.iter().filter(|n| n.kind == NameKind::Airfield).min_by(|a, b| far(a.at).total_cmp(&far(b.at)));
                    name.map(|n| (n.text.get(frame.language), (center - frame.position).with_y(0.0).length()))
                }
                Field::Ship(ship) => by_ship(ship),
            }
        }
        Landing::Deck(ship, _) => by_ship(*ship),
        Landing::Place(_) => None,
    };
    let blocked = frame.unit.approach().is_some_and(Approach::is_blocked);
    Some(frame.words.lands(goal, blocked, frame.handling.has_stick(frame.piloting)))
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
        // Only the part of the ladder near the nose is of interest, and the middle belongs to the own aircraft.
        if middle.angle_between(nose) > if degrees == 0 { 0.36 } else { 0.19 } {
            continue;
        }
        let (near, far) = if degrees == 0 { (0.13, 0.24) } else { (0.10, 0.13) };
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
    // The cross of a gun takes the place of the mark of the nose.
    if barrel(frame).is_none()
        && let (Some(at), Some(right), Some(up)) = (lens.direction(nose), lens.direction(nose + attitude * DVec3::X * 0.01), lens.direction(nose + attitude * DVec3::Y * 0.01))
    {
        let (right, up) = ((right - at).normalize_or(Vec2::X) * size, (up - at).normalize_or(Vec2::NEG_Y) * size);
        canvas.path(&[at - right * 3.0, at - right, at - up, at + right, at + right * 3.0], 1.8, GREEN);
    }
    if state.velocity.length() > 15.0
        && let Some(path) = lens.direction(state.velocity)
    {
        canvas.reserve(path - size * 2.1, path + size * 2.1);
        canvas.circle(path, size, 1.8, GREEN);
        for d in [Vec2::X, Vec2::NEG_X, Vec2::NEG_Y] {
            canvas.line(path + d * size, path + d * size * 2.1, 1.8, GREEN);
        }
    }
}

/// Radius of the mark of the impact, and the room that it keeps to the edge of the picture. At the lower one the stick has its place.
const IMPACT: f32 = 8.0;
const EDGE: f32 = 26.0;
const LOWER_EDGE: f32 = 76.0;

/// Mark where a bomb or a rocket that leaves now would strike, joined to the mark of the flight path by a line. If the place lies outside of the picture, the line is dashed and ends at the edge.
fn bombsight(canvas: &mut Canvas, frame: &Frame, state: &State) {
    let Some(drop) = frame.lay.and_then(|l| l.drop) else { return };
    let lens = &frame.lens;
    let Some(from) = lens.direction(state.velocity) else { return };
    let place = drop.at - lens.eye;
    let color = if drop.too_low { AMBER } else { GREEN };
    let bottom = canvas.size.y - LOWER_EDGE;
    if let Some(at) = lens.inside(place, EDGE).filter(|at| at.y < bottom) {
        let way = at - from;
        if way.length() > 3.0 * IMPACT {
            let along = way.normalize();
            canvas.line(from + along * 17.0, at - along * IMPACT, 1.4, color);
        }
        canvas.reserve(at - IMPACT, at + IMPACT);
        canvas.circle(at, IMPACT, 2.0, color);
        canvas.line(at - 0.7, at + 0.7, 3.0, color);
        return;
    }
    let along = lens.direction(place).map_or(lens.toward(place), |at| (at - from).normalize_or(Vec2::Y));
    // Way to the nearest edge along the line.
    let room = |at: f32, step: f32, end: f32| if step > 0.0 { (end - at) / step } else { (EDGE - at) / step.min(-1e-6) };
    let way = room(from.x, along.x, canvas.size.x - EDGE).min(room(from.y, along.y, bottom)).max(0.0);
    let mut done = 17.0;
    while done < way {
        canvas.line(from + along * done, from + along * (done + 7.0).min(way), 1.4, color);
        done += 14.0;
    }
    let (end, side) = (from + along * way, along.perp() * IMPACT);
    canvas.path(&[end - side - along * IMPACT, end, end + side - along * IMPACT], 2.0, color);
}

/// Position of the stick within its travel, at the lower edge.
pub fn stick(canvas: &mut Canvas, frame: &Frame) {
    let ((middle, radius), stick) = (stick_place(canvas, frame), frame.hands.stick);
    canvas.reserve(middle - radius, middle + radius);
    canvas.circle(middle, radius, 1.4, DIM);
    for i in 0..4 {
        let d = turned(i as f32 * std::f32::consts::FRAC_PI_2);
        canvas.line(middle + d * (radius - 5.0), middle + d * radius, 1.4, DIM);
    }
    let tip = middle + stick * radius;
    canvas.line(middle, tip, 1.6, AMBER);
    canvas.circle(tip, 3.0, 1.6, AMBER);
}

/// Everything about the own aircraft in one block at the lower left: what is extended, damage, power and fuel, and the systems. The help names the keys of the systems itself.
fn block(canvas: &mut Canvas, frame: &Frame, state: &State, craft: &Aircraft) {
    let (words, controls) = (frame.words, &frame.unit.controls);
    let reheat = controls.lever > 1.0;
    let mut all = vec![
        Row { key: String::new(), name: words.power.into(), value: if reheat { words.reheat.into() } else { format!("{:.0} %", controls.lever * 100.0) }, color: if reheat { AMBER } else { GREEN } },
        Row { key: String::new(), name: words.fuel.into(), value: format!("{:.1} t", state.fuel / 1000.0), color: if is_thirsty(state, craft) { AMBER } else { GREEN } },
    ];
    let share = frame.unit.health / frame.unit.kind.def.health;
    if share < 1.0 {
        // A damaged aircraft never seems whole, and one that still flies never seems lost.
        all.insert(0, Row { key: String::new(), name: words.hull(frame.handling).into(), value: format!("{:.0} %", (share * 100.0).floor().max(1.0)), color: if share > 0.6 { AMBER } else { RED } });
    }
    if !frame.show.help {
        all.extend(equipment(frame));
    }
    let extended: Vec<(&str, Color)> = [(words.gear, controls.gear, state.gear), (words.flaps, controls.flaps, state.flaps), (words.hook, state.hook > 0.98, state.hook), (words.brake, controls.brake, 1.0)]
        .into_iter()
        .filter(|(_, wanted, now)| *wanted || (*now > 0.01 && *now < 1.0))
        .map(|(name, wanted, now)| (name, if (now - wanted as u8 as f64).abs() > 0.02 { AMBER } else { WHITE }))
        .collect();

    let across = all.iter().map(|r| 34.0 + width(&r.name, 16.0) + width(&r.value, 16.0)).fold(168.0, f32::max);
    let (left, bottom) = (20.0, canvas.size.y - 16.0);
    let top = bottom - all.len() as f32 * ROW;
    canvas.plate(Vec2::new(left, top - if extended.is_empty() { 0.0 } else { ROW }), Vec2::new(left + across, bottom), 1.0);
    let mut x = left;
    for (name, color) in extended {
        canvas.text(Vec2::new(x, top - ROW), Align::Left, 16.0, color, name);
        x += width(name, 16.0) + 10.0;
    }
    for (i, row) in all.iter().enumerate() {
        row.draw(canvas, Vec2::new(left, top + i as f32 * ROW), across);
    }
}

/// What the pilot must act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Danger {
    PullUp,
    Stall,
    NoFuel,
    GearUp,
    /// The engines of a helicopter have failed.
    Engine,
    /// The ground below a helicopter is too steep to land on.
    Steep,
}

/// Dangers to a flying aircraft, the most urgent one first.
pub fn dangers(state: &State, craft: &Aircraft, height: f64, gear: bool) -> Vec<Danger> {
    if state.on_wheels {
        return vec![];
    }
    let flow = state.flow();
    let sink = -state.velocity.y;
    let all = [
        (Danger::PullUp, sink > 8.0 && height / sink < 6.0),
        (Danger::Stall, flow.alpha > craft.spec.wing.stall * 0.97),
        (Danger::NoFuel, state.fuel <= 0.0),
        (Danger::GearUp, craft.has_gear() && height < 120.0 && flow.speed < 1.33 * craft.approach_speed(state.mass(craft)) && !gear && sink > 0.0),
    ];
    all.into_iter().filter(|(_, present)| *present).map(|(danger, _)| danger).collect()
}

/// Color of something that is fine, or not.
pub fn grade(good: bool) -> Color {
    if good { GREEN } else { AMBER }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Words;
    use kazakiri_data::Library;
    use kazakiri_sim::Kinds;

    #[test]
    fn dangers_are_known_and_named() {
        let library = Library::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
        let kinds = Kinds::new(&library).unwrap();
        let craft = kinds.get(&"std:interceptor".into()).unwrap().aircraft.as_ref().unwrap();
        let words = Words::of("en");
        let warn = |velocity: DVec3, height: f64, gear: bool, change: fn(&mut State)| {
            let mut s = State::airborne(craft, DVec3::Y * height, velocity);
            change(&mut s);
            dangers(&s, craft, height, gear).into_iter().map(|d| words.danger(d)).collect::<Vec<_>>()
        };
        assert!(warn(DVec3::new(0.0, 0.0, -200.0), 100.0, false, |_| {}).is_empty());
        assert_eq!(warn(DVec3::new(0.0, -60.0, -200.0), 300.0, false, |_| {}), ["PULL UP"]);
        assert!(warn(DVec3::new(0.0, -60.0, -200.0), 3000.0, false, |_| {}).is_empty());
        assert_eq!(warn(DVec3::new(0.0, -3.0, -75.0), 90.0, false, |_| {}), ["GEAR"]);
        assert!(warn(DVec3::new(0.0, -3.0, -75.0), 90.0, true, |_| {}).is_empty());
        assert_eq!(warn(DVec3::new(0.0, 0.0, -200.0), 900.0, false, |s| s.fuel = 0.0), ["NO FUEL"]);
        assert_eq!(warn(DVec3::new(0.0, 0.0, -90.0), 900.0, false, |s| s.attitude = DQuat::from_rotation_x(0.5)), ["STALL"]);
        assert_eq!(warn(DVec3::new(0.0, -60.0, -200.0), 300.0, false, |s| s.fuel = 0.0), ["PULL UP", "NO FUEL"], "the most urgent one comes first");
        assert!(warn(DVec3::new(0.0, -60.0, -200.0), 300.0, false, |s| s.on_wheels = true).is_empty());
    }

    #[test]
    fn the_columns_leave_the_middle_and_the_map_free() {
        for size in [Vec2::new(1130.0, 850.0), Vec2::new(1506.0, 847.0), Vec2::new(1536.0, 864.0)] {
            let mut canvas = Canvas::default();
            canvas.size = size;
            let [left, right] = columns(&canvas, &Show::default());
            assert!(left.x > 100.0 && right.x < size.x - 100.0 && left.y > size.y / 2.0, "below the horizon of a level flight");
            assert!(right.y + 100.0 < size.y - 2.0 * 86.0 - 46.0, "above the tactical display at {size}");
            let beside = columns(&canvas, &Show { large_map: true, ..Default::default() });
            let map = crate::atlas::area(size, Handling::Aircraft);
            assert!(beside[0] == left && beside[1].x + 120.0 < map.min.x && beside[1].x > left.x + 100.0, "{beside:?} at {size}");
        }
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
        let mut state = State::airborne(craft, DVec3::Y * 90.0, DVec3::new(0.0, -3.0, -75.0));
        assert_eq!(dangers(&state, craft, 90.0, false), [Danger::GearUp], "with full tanks it lands faster");
        state.fuel = craft.spec.mass.fuel / 4.0;
        assert!((craft.approach_speed(state.mass(craft)) * KNOTS - 100.0).abs() < 1e-6);
        assert_eq!(dangers(&state, craft, 90.0, false), [], "75 m/s is no landing with this aircraft");
    }
}
