//! Vehicles that swim: into the water, through it and out again.

mod land;
mod support;

use kazakiri_data::Library;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::vehicle::VehicleState;
use kazakiri_sim::{Command, Drive, Event, Order, UnitId, World};
use land::*;
use support::*;

/// Speed and draft of the carriers in the tests.
const SPEED: f64 = 2.0;
const DRAFT: f64 = 1.1;

/// The vehicles of the tests, on tracks and on wheels, with the ability to swim.
fn library_of_swimmers() -> Library {
    let mut library = land_library();
    for (from, name) in [("test:tank", "test:otter"), ("test:car", "test:duck")] {
        let mut entry = library.units[&from.into()].clone();
        let mut unit = (*entry.value).clone();
        let kazakiri_data::unit::Motion::Vehicle(v) = &mut unit.motion else { panic!("not a vehicle") };
        v.swims = Some(toml::from_str(&format!("speed = '{SPEED}m/s'\ndraft = '{DRAFT}m'")).unwrap());
        unit.setup = Some(toml::from_str("stages = { mast = '5s' }\nneeds = ['eyes']").unwrap());
        unit.components.insert("eyes".into(), toml::from_str("type = 'optic'\nrange = '1km'").unwrap());
        entry.value = unit.into();
        library.units.insert(name.into(), entry);
    }
    let lake = |name: &str, more: &str| format!("name = '{name}'\nsize = '20km'\nground = {{ tree_line = '-1km' }}\n{more}");
    // Two islands, whose shores lie 590 m from each other, and a bay between two capes that a road of land leads around.
    add_map(&mut library, "test:strait", &lake("Strait", "layers.south = { type = 'plateau', at = [0, -900], radius = '500m', height = '5m', blend = '600m' }\nlayers.north = { type = 'plateau', at = [0, 900], radius = '500m', height = '5m', blend = '600m' }"));
    add_map(
        &mut library,
        "test:bay",
        &lake(
            "Bay",
            "layers.west = { type = 'plateau', at = [-300, 0], radius = '150m', height = '5m', blend = '100m' }\nlayers.east = { type = 'plateau', at = [300, 0], radius = '150m', height = '5m', blend = '100m' }\nlayers.link = { type = 'plateau', at = [0, 260], radius = '180m', height = '5m', blend = '100m' }",
        ),
    );
    library
}

fn alone(map: &str, kind: &str, at: [f64; 2], heading: f64, more: &str) -> (World, UnitId) {
    let world = try_world(library_of_swimmers(), map, &format!("[units.player]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = [{}, {}], heading = '{heading}deg' }}\n{more}", at[0], at[1]), 1).unwrap();
    let unit = id(&world, "player");
    (world, unit)
}

fn state(world: &World, unit: UnitId) -> &VehicleState {
    let MotionState::Vehicle(state) = &world.get(unit).unwrap().motion else { panic!("not a vehicle") };
    state
}

fn drive(world: &mut World, unit: UnitId, drive: Drive, seconds: f64, mut each: impl FnMut(&World)) {
    let end = world.time() + seconds;
    while world.time() < end {
        world.step(&[Command { unit, order: Order::Drive(drive) }]);
        each(world);
    }
}

/// Drives ahead through the water until the vehicle stands on dry land behind it, and returns the times at which the water began and ceased to carry it.
fn cross(world: &mut World, unit: UnitId, most: f64, mut each: impl FnMut(&World)) -> (f64, f64) {
    let mut entered = None;
    while world.time() < most {
        world.step(&[Command { unit, order: Order::Drive(AHEAD) }]);
        each(world);
        let at = world.get(unit).unwrap().position;
        if state(world, unit).is_afloat() {
            entered.get_or_insert(world.time());
        } else if let Some(entered) = entered.filter(|_| world.terrain.ground(at.x, at.z) > 1.0) {
            return (entered, world.time());
        }
    }
    panic!("it does not come ashore, but is at {}", world.get(unit).unwrap().position);
}

const AHEAD: Drive = Drive { throttle: 1.0, turn: 0.0, brake: false };
const IDLE: Drive = Drive { throttle: 0.0, turn: 0.0, brake: false };

#[test]
fn a_swimmer_crosses_a_strait_and_comes_ashore() {
    for kind in ["test:otter", "test:duck"] {
        let (mut world, unit) = alone("test:strait", kind, [0.0, -500.0], 0.0, "");
        let input = |w: &World, name: &str| w.get(unit).unwrap().input(name).unwrap();
        assert_eq!((input(&world, "swim"), input(&world, "screw")), (0.0, 0.0));
        let (mut lowest, mut jolt) = (f64::MAX, 0.0f64);
        let mut before = world.get(unit).unwrap().velocity;
        let (entered, left) = cross(&mut world, unit, 380.0, |w| {
            let u = w.get(unit).unwrap();
            lowest = lowest.min(u.position.y - u.kind.center.y);
            jolt = jolt.max((u.velocity.y - before.y).abs() * 120.0);
            before = u.velocity;
        });
        println!("{kind}: afloat from {entered:.0} s to {left:.0} s, {lowest:.2} m deep, {jolt:.1} m/s2");
        assert!((lowest + DRAFT).abs() < 0.15 && jolt < 40.0);
        assert!((input(&world, "screw") / SPEED / (left - entered) - 1.0).abs() < 0.15, "swam {:.0} m", input(&world, "screw"));
        drive(&mut world, unit, Drive { brake: true, ..IDLE }, 3.0, |_| {});
        assert!(world.get(unit).unwrap().position.z < -250.0 && input(&world, "swim") == 0.0);
    }
}

#[test]
fn the_water_sets_the_speed() {
    let (mut world, unit) = alone("test:strait", "test:otter", [0.0, 0.0], 0.0, "");
    let height = world.get(unit).unwrap().position.y;
    drive(&mut world, unit, IDLE, 2.5, |_| {});
    let u = world.get(unit).unwrap();
    assert!(state(&world, unit).is_afloat() && u.input("swim") == Some(1.0) && (u.position.y - height).abs() < 0.01 && u.forward().y.abs() < 1e-6, "floats level: {}", u.position);
    // It needs about 5 s to gain most of the speed, and to lose it with or without the brake.
    drive(&mut world, unit, AHEAD, 5.0, |_| {});
    assert!((0.85..0.97).contains(&(state(&world, unit).speed / SPEED)), "{:.2} m/s", state(&world, unit).speed);
    drive(&mut world, unit, AHEAD, 20.0, |_| {});
    let speed = state(&world, unit).speed;
    assert!((speed / SPEED - 1.0).abs() < 0.02);
    drive(&mut world, unit, Drive { brake: true, ..IDLE }, 2.0, |_| {});
    assert!(state(&world, unit).speed > 0.25 * speed, "water does not brake like the ground");
    drive(&mut world, unit, Drive { throttle: -1.0, ..IDLE }, 20.0, |_| {});
    assert!((state(&world, unit).speed / SPEED + 1.0).abs() < 0.02);
    // Tracks still turn it on the spot, but slowly.
    drive(&mut world, unit, IDLE, 15.0, |_| {});
    let from = state(&world, unit).heading;
    drive(&mut world, unit, Drive { turn: 1.0, ..IDLE }, 5.0, |_| {});
    let turned = (state(&world, unit).heading - from).to_degrees();
    assert!((60.0..90.0).contains(&turned), "{turned:.0} degrees");
}

#[test]
fn others_still_stop_at_the_shore() {
    let (mut world, unit) = alone("test:strait", "test:tank", [0.0, -500.0], 0.0, "");
    drive(&mut world, unit, AHEAD, 60.0, |w| assert!(!state(w, unit).is_afloat()));
    assert!(state(&world, unit).speed.abs() < 0.2 && world.get(unit).unwrap().position.z > 200.0);
}

#[test]
fn nobody_sets_up_afloat() {
    let (mut world, unit) = alone("test:strait", "test:duck", [0.0, 0.0], 0.0, "");
    drive(&mut world, unit, IDLE, 1.0, |_| {});
    let mut refused = vec![];
    let mut listen = |w: &World| refused.extend(w.events().iter().filter_map(|e| if let Event::Refused { reason, .. } = e { Some(*reason) } else { None }));
    world.step(&[Command { unit, order: Order::SetUp(true) }]);
    listen(&world);
    drive(&mut world, unit, IDLE, 1.0, listen);
    assert_eq!(refused, [Refusal::Wet]);
}

#[test]
fn a_lost_swimmer_sinks_to_the_ground() {
    let (mut world, unit) = alone("test:strait", "test:otter", [0.0, 0.0], 0.0, "");
    drive(&mut world, unit, AHEAD, 10.0, |_| {});
    let place = world.get(unit).unwrap().position;
    assert!(state(&world, unit).is_afloat() && place.y > -DRAFT);
    world.release(&"test:charge".into(), unit, place + DVec3::Y * 4.0, DVec3::NEG_Y * 60.0, None).unwrap();
    run(&mut world, 0.5, |_| {});
    assert!(!world.get(unit).unwrap().alive());
    let bottom = world.terrain.ground(place.x, place.z);
    let mut last = world.get(unit).unwrap().position.y;
    run(&mut world, 40.0, |w| {
        let y = w.get(unit).unwrap().position.y;
        assert!(y - last > -0.02, "it falls by {:.2} m at once", last - y);
        last = y;
    });
    assert!((last - bottom - 1.0).abs() < 0.6, "at {last:.1} m above ground of {bottom:.1} m");
}

#[test]
fn drivers_swim_where_no_land_leads() {
    // From one island to the other and back.
    for kind in ["test:otter", "test:duck"] {
        let text = format!("[units.ferry]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = [100, -900], heading = '90deg' }}\norders = {{ route = 'way' }}\n[routes.way]\npoints = [[0, 900], [0, -900]]\nspeed = '15m/s'");
        let mut world = try_world(library_of_swimmers(), "test:strait", &text, 1).unwrap();
        let unit = id(&world, "ferry");
        let (mut north, mut home) = (None, None);
        run(&mut world, 1200.0, |w| {
            let at = w.get(unit).unwrap().position;
            if at.z < -850.0 {
                north.get_or_insert(w.time());
            }
            if north.is_some() && at.z > 850.0 {
                home.get_or_insert(w.time());
            }
        });
        println!("{kind}: north after {north:?} s, back after {home:?} s");
        assert!(north.is_some_and(|t| t < 480.0) && home.is_some_and(|t| t < 960.0));
    }
}

#[test]
fn a_driver_goes_around_a_bay() {
    // The straight line leads over 300 m of water, and the way by land is a little longer.
    let text = "[units.carrier]\nunit = 'test:otter'\nside = 'blue'\nstart = { at = [-220, 0], heading = '90deg' }\norders = { route = 'way' }\n[routes.way]\npoints = [[220, 0]]\nspeed = '10m/s'";
    let mut world = try_world(library_of_swimmers(), "test:bay", text, 1).unwrap();
    assert!(world.terrain.ground(0.0, 0.0) < -5.0);
    let unit = id(&world, "carrier");
    run(&mut world, 200.0, |w| assert!(!state(w, unit).is_afloat(), "swims at {}", w.get(unit).unwrap().position));
    assert!(world.get(unit).unwrap().position.distance(DVec3::new(220.0, 5.0, 0.0)) < 25.0);
}

#[test]
fn the_vehicles_of_the_pack_swim_as_stated() {
    for (kind, speed) in [("std:apc", 7.0), ("std:red_apc", 10.0), ("std:red_scout_car", 10.0)] {
        let (mut world, unit) = alone("test:strait", kind, [0.0, -500.0], 0.0, "");
        let mut fastest = 0.0f64;
        // The speed of the approach has worn off by then.
        cross(&mut world, unit, 450.0, |w| {
            if w.time() > 100.0 && state(w, unit).is_afloat() {
                fastest = fastest.max(state(w, unit).speed * 3.6);
            }
        });
        assert!((fastest / speed - 1.0).abs() < 0.03, "{kind}: {fastest:.1} km/h");
    }
}
