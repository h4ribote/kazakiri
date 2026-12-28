//! How vehicles move over land, and what stops them.

mod land;
mod support;

use kazakiri_sim::glam::{DQuat, DVec2, DVec3};
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::vehicle::VehicleState;
use kazakiri_sim::{Command, Drive, Order, STEP, UnitId, World};
use kazakiri_terrain::Tree;
use land::*;
use support::*;

fn state(world: &World, unit: UnitId) -> &VehicleState {
    let MotionState::Vehicle(state) = &world.get(unit).unwrap().motion else { panic!("not a vehicle") };
    state
}

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Lets a human drive a unit for a time and looks at the world after every step.
fn drive(world: &mut World, unit: UnitId, drive: Drive, seconds: f64, mut each: impl FnMut(&World)) {
    let order = Command { unit, order: Order::Drive(drive) };
    for _ in 0..(seconds / STEP).round() as usize {
        world.step(std::slice::from_ref(&order));
        each(world);
    }
}

const AHEAD: Drive = Drive { throttle: 1.0, turn: 0.0, brake: false };
const BACK: Drive = Drive { throttle: -1.0, turn: 0.0, brake: false };
const STOP: Drive = Drive { throttle: 0.0, turn: 0.0, brake: true };

/// World with one vehicle of the player.
fn alone(map: &str, kind: &str, at: [f64; 2], heading: f64) -> (World, UnitId) {
    let world = land_world(map, &format!("{}\n", placed("player", kind, "blue", at, heading, "")));
    let unit = id(&world, "player");
    (world, unit)
}

fn placed(name: &str, kind: &str, side: &str, at: [f64; 2], heading: f64, more: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = '{side}'\nstart = {{ at = [{}, {}], heading = '{heading}deg' }}\n{more}\n", at[0], at[1])
}

#[test]
fn stated_speeds_are_reached_on_firm_ground() {
    for (kind, top, back, time) in [("test:tank", 18.0, 6.0, 14.0), ("test:car", 25.0, 5.0, 14.0)] {
        // The runway of the airfield, which leads to the north.
        let (mut world, unit) = alone("test:archipelago", kind, [0.0, -1200.0], 0.0);
        let mut reached = None;
        drive(&mut world, unit, AHEAD, 60.0, |w| {
            if state(w, unit).speed > 0.9 * top {
                reached.get_or_insert(w.time());
            }
        });
        let (speed, reached) = (state(&world, unit).speed, reached.unwrap());
        println!("{kind}: {speed:.2} m/s, nine tenths after {reached:.1} s");
        assert!((speed / top - 1.0).abs() < 0.03 && (reached / time - 1.0).abs() < 0.03);
        assert!((world.get(unit).unwrap().velocity.length() - speed).abs() < 0.01);
        // Half of the throttle gives half of the speed.
        drive(&mut world, unit, Drive { throttle: 0.5, ..AHEAD }, 20.0, |_| {});
        assert!((state(&world, unit).speed / top - 0.5).abs() < 0.02);
        // Opposite throttle brakes first and then drives backward.
        let before = world.time();
        let mut stood = None;
        drive(&mut world, unit, BACK, 15.0, |w| {
            if state(w, unit).speed <= 0.0 {
                stood.get_or_insert(w.time() - before);
            }
        });
        assert!(stood.unwrap() < top / 2.0 / 5.0, "needs {stood:?} s to stop");
        assert!((state(&world, unit).speed / back + 1.0).abs() < 0.03, "{} m/s backward", state(&world, unit).speed);
    }
}

#[test]
fn natural_ground_and_slopes_cost_speed() {
    for (kind, firm) in [("test:tank", 18.0), ("test:car", 25.0)] {
        let (mut world, unit) = alone("test:meadow", kind, [0.0, 0.0], 0.0);
        drive(&mut world, unit, AHEAD, 40.0, |_| {});
        let meadow = state(&world, unit).speed;
        // From the foot of the hill over its steepest part to the top.
        let (mut world, unit) = alone("test:hill", kind, [0.0, -1500.0], 0.0);
        let mut slowest = (f64::MAX, 0.0);
        drive(&mut world, unit, AHEAD, 200.0, |w| {
            let speed = state(w, unit).speed;
            if w.time() > 20.0 && speed < slowest.0 {
                slowest = (speed, w.get(unit).unwrap().forward().y.asin().to_degrees());
            }
        });
        let (uphill, steep) = slowest;
        println!("{kind}: {firm} m/s on firm ground, {meadow:.1} on natural ground, {uphill:.1} up a slope of {steep:.0} degrees");
        assert!(meadow > 0.65 * firm && meadow < 0.95 * firm);
        assert!((14.0..18.0).contains(&steep) && uphill > 0.15 * firm && uphill < 0.6 * meadow);
        assert!(world.get(unit).unwrap().position.z < 0.0, "has not come over the hill");
    }
}

#[test]
fn slopes_that_are_too_steep_stop_vehicles() {
    for kind in ["test:tank", "test:car"] {
        // The cliff rises by 48 degrees in its middle, 300 m high.
        let (mut world, unit) = alone("test:cliff", kind, [0.0, -700.0], 0.0);
        let mut highest = 0.0f64;
        drive(&mut world, unit, AHEAD, 120.0, |w| highest = highest.max(w.get(unit).unwrap().position.y));
        assert!(highest < 170.0, "{kind} climbs to {highest:.0} m");
        // It stands still there with the brakes on, and gets down again.
        drive(&mut world, unit, STOP, 5.0, |_| {});
        let place = world.get(unit).unwrap().position;
        drive(&mut world, unit, STOP, 10.0, |_| {});
        assert!(world.get(unit).unwrap().position.distance(place) < 0.01);
        drive(&mut world, unit, BACK, 60.0, |_| {});
        let y = world.get(unit).unwrap().position.y;
        assert!(y < 55.0 && highest > 65.0, "{kind} comes from {highest:.0} m down to {y:.0} m");
    }
    // In the steepest part nothing holds, and across the slope vehicles slide sideways.
    for heading in [0.0, 90.0] {
        let (mut world, unit) = alone("test:cliff", "test:tank", [0.0, -500.0], heading);
        let place = world.get(unit).unwrap().position;
        drive(&mut world, unit, STOP, 6.0, |_| {});
        let slid = world.get(unit).unwrap().position - place;
        assert!(slid.y < -5.0 && slid.z > 5.0 && slid.x.abs() < 1.0, "{slid}");
    }
}

#[test]
fn deep_water_is_a_wall() {
    for (kind, contact) in [("test:tank", 2.7), ("test:car", 2.1)] {
        let (mut world, unit) = alone("test:coast", kind, [0.0, 550.0], 0.0);
        let mut deepest = 0.0f64;
        let look = |w: &World, deepest: &mut f64| {
            let u = w.get(unit).unwrap();
            for z in [-contact, contact] {
                let p = u.place(DVec3::Z * z);
                *deepest = deepest.max(-w.terrain.ground(p.x, p.z));
            }
        };
        drive(&mut world, unit, AHEAD, 60.0, |w| look(w, &mut deepest));
        println!("{kind}: in {deepest:.2} m of water");
        // It wades as far as it can and then stands.
        assert!(deepest > 0.8 && deepest < 1.25 && state(&world, unit).speed.abs() < 0.2);
        let shore = world.get(unit).unwrap().position;
        // A turn does not lead in either, and the way back is free.
        drive(&mut world, unit, Drive { turn: 1.0, ..AHEAD }, 5.0, |w| look(w, &mut deepest));
        assert!(deepest < 1.25);
        drive(&mut world, unit, BACK, 20.0, |_| {});
        assert!(world.get(unit).unwrap().position.distance(shore) > 40.0);
    }
}

#[test]
fn vehicles_stand_on_the_ground_and_ride_smoothly() {
    let (mut world, unit) = alone("test:archipelago", "test:tank", [2600.0, 1500.0], 30.0);
    // Height of the contacts above the ground.
    let gaps = |w: &World| {
        let u = w.get(unit).unwrap();
        [(-1.4, -2.7), (1.4, -2.7), (-1.4, 2.7), (1.4, 2.7)].map(|(x, z)| {
            let p = u.place(DVec3::new(x, -1.0, z));
            p.y - w.terrain.ground(p.x, p.z)
        })
    };
    let check = |w: &World, most: f64| {
        let all = gaps(w);
        assert!(all.iter().all(|g| g.abs() < most), "{all:.3?} at {:.1} s", w.time());
    };
    check(&world, 0.03);
    drive(&mut world, unit, Drive { throttle: 0.0, turn: 0.0, brake: false }, 2.0, |w| check(w, 0.03));
    let (mut before, mut worst) = (world.get(unit).unwrap().velocity, 0.0f64);
    drive(&mut world, unit, Drive { throttle: 0.6, turn: 0.1, brake: false }, 30.0, |w| {
        check(w, 0.12);
        let velocity = w.get(unit).unwrap().velocity;
        worst = worst.max((velocity.y - before.y).abs() / STEP);
        before = velocity;
    });
    // The body follows the ground without shaking.
    assert!(worst < 12.0, "vertical acceleration of {worst:.1} m/s2");
    drive(&mut world, unit, STOP, 8.0, |_| {});
    check(&world, 0.03);
    let rest = world.get(unit).unwrap().position;
    drive(&mut world, unit, STOP, 5.0, |w| assert!(w.get(unit).unwrap().position.distance(rest) < 0.002));
}

#[test]
fn tracks_turn_on_the_spot_and_wheels_in_a_circle() {
    let turn = Drive { throttle: 0.0, turn: 1.0, brake: false };
    let (mut world, unit) = alone("test:meadow", "test:tank", [0.0, 0.0], 0.0);
    drive(&mut world, unit, turn, 3.0, |_| {});
    let (turned, moved) = (state(&world, unit).heading.to_degrees(), flat(world.get(unit).unwrap().position).length());
    // 40 degrees per second, after a moment to begin.
    assert!((110.0..120.0).contains(&turned) && moved < 0.05, "turned by {turned:.0} degrees and moved by {moved:.2} m");
    let [left, right] = state(&world, unit).travel;
    assert!((left - turned.to_radians() * 1.4).abs() < 0.01 && (left + right).abs() < 1e-9);

    // The circle of the car has the stated radius of 8 m at walking speed.
    let (mut world, unit) = alone("test:meadow", "test:car", [0.0, 0.0], 0.0);
    drive(&mut world, unit, turn, 2.0, |_| {});
    assert_eq!((state(&world, unit).heading, state(&world, unit).steer), (0.0, 1.0), "wheels turn, but not the car at rest");
    let mut wide = [f64::MAX, f64::MIN];
    drive(&mut world, unit, Drive { throttle: 0.15, ..turn }, 20.0, |w| {
        let x = w.get(unit).unwrap().position.x;
        wide = [wide[0].min(x), wide[1].max(x)];
    });
    assert!((wide[1] - wide[0] - 16.0).abs() < 0.3 && wide[0] > -0.3, "{wide:.1?}");
    // Backward with the wheels to the right the front turns to the left.
    drive(&mut world, unit, STOP, 2.0, |_| {});
    let before = state(&world, unit).heading;
    drive(&mut world, unit, Drive { throttle: -0.5, ..turn }, 2.5, |_| {});
    let turned = kazakiri_sim::ship::wrap(state(&world, unit).heading - before).to_degrees();
    assert!((-60.0..-5.0).contains(&turned), "turned by {turned:.0} degrees");

    // At speed neither turns so sharply that it tips over, and the path follows the nose.
    for (kind, top) in [("test:tank", 13.0), ("test:car", 16.0)] {
        let (mut world, unit) = alone("test:meadow", kind, [0.0, 0.0], 0.0);
        drive(&mut world, unit, AHEAD, 25.0, |_| {});
        assert!(state(&world, unit).speed > top);
        let mut heading = state(&world, unit).heading;
        drive(&mut world, unit, Drive { turn: 1.0, ..AHEAD }, 6.0, |w| {
            let s = state(w, unit);
            let rate = (s.heading - heading).rem_euclid(std::f64::consts::TAU) / STEP;
            assert!(rate < 5.01 / s.speed.max(1.0) + 1e-6 || rate < 1e-6, "{rate:.2} rad/s at {:.1} m/s", s.speed);
            heading = s.heading;
            let u = w.get(unit).unwrap();
            assert!(flat(u.velocity).normalize().dot(flat(u.forward()).normalize()) > 0.999);
        });
        assert!(state(&world, unit).heading.abs() > 0.8);
    }
}

#[test]
fn travel_counts_the_way_of_both_sides() {
    let (mut world, unit) = alone("test:meadow", "test:tank", [0.0, 0.0], 0.0);
    drive(&mut world, unit, AHEAD, 10.0, |_| {});
    let way = flat(world.get(unit).unwrap().position).length();
    let u = world.get(unit).unwrap();
    assert!(way > 50.0 && ["travel_l", "travel_r"].iter().all(|side| (u.input(side).unwrap() - way).abs() < 0.01));
    drive(&mut world, unit, STOP, 5.0, |_| {});
    let before = state(&world, unit).travel;
    drive(&mut world, unit, BACK, 5.0, |_| {});
    assert!(state(&world, unit).travel[0] < before[0] - 10.0);
}

#[test]
fn units_provide_the_inputs_that_models_may_use() {
    let mut world = land_world("test:meadow", "");
    let kinds = ["std:interceptor", "std:helicopter", "std:destroyer", "std:submarine", "std:red_landing_craft", "std:tank", "test:charge"];
    let units = kinds.map(|kind| world.insert(&kind.into(), None, DVec3::Y * 900.0, DVec3::NEG_Z * 200.0).unwrap());
    let provided = |name: &str| units.iter().any(|u| world.get(*u).unwrap().input(name).is_some());
    for name in kazakiri_data::model::INPUTS {
        assert!(provided(name), "no unit provides \"{name}\"");
    }
    for part in kazakiri_data::model::COMPONENT_INPUTS {
        assert!(provided(&format!("gun.{part}")), "no component provides \"{part}\"");
    }
}

#[test]
fn attitudes_have_the_signs_of_instruments() {
    let mut world = land_world("test:meadow", "");
    let unit = world.insert(&"std:interceptor".into(), None, DVec3::Y * 900.0, DVec3::NEG_Z * 200.0).unwrap();
    // Toward the east, climbing, with the right wing down.
    let climb = DVec3::new(20f64.to_radians().cos(), 20f64.to_radians().sin(), 0.0);
    world.get_mut(unit).unwrap().attitude = kazakiri_sim::flight::facing(climb) * DQuat::from_rotation_z(-30f64.to_radians());
    let degrees = |name: &str| world.get(unit).unwrap().input(name).unwrap().to_degrees().round();
    assert_eq!(["heading", "pitch", "bank"].map(degrees), [90.0, 20.0, 30.0]);
    let value = |name: &str| world.get(unit).unwrap().input(name).unwrap();
    assert_eq!((value("altitude"), value("health"), value("chaff.count")), (900.0, 1.0, 40.0));
    assert!((value("fuel") - 7000.0).abs() < 1.0 && (value("airspeed") - 192.0).abs() < 8.0 && (value("mach") - 0.6).abs() < 0.03, "{} {} {}", value("fuel"), value("airspeed"), value("mach"));
    assert_eq!(world.get(unit).unwrap().input("nothing.count"), None);

    // The levers are where the pilot holds them, before the surfaces and the engine have followed.
    let still = ["stick_x", "stick_y", "elevator", "power"].map(value);
    let u = world.get_mut(unit).unwrap();
    (u.controls.roll, u.controls.pitch, u.controls.lever) = (Some(-0.5), Some(1.0), 1.1);
    let value = |name: &str| world.get(unit).unwrap().input(name).unwrap();
    assert_eq!(["stick_x", "stick_y", "throttle"].map(value), [-0.5, 1.0, 1.1]);
    assert_eq!(["elevator", "power"].map(value), [still[2], still[3]]);
}

/// Highest tree of the wood that stands alone, so that a vehicle can approach it from the south.
fn lonely_tree(world: &World) -> Tree {
    let all: Vec<Tree> = world.terrain.trees_near(0.0, 0.0, 400.0).collect();
    let alone = |t: &&Tree| all.iter().all(|o| o.id == t.id || (o.foot.x - t.foot.x).abs() > 4.0 || !(-15.0..60.0).contains(&(o.foot.z - t.foot.z)));
    *all.iter().filter(alone).max_by(|a, b| a.height.total_cmp(&b.height)).expect("a tree stands alone")
}

/// Drives against a lonely tree from the south at a speed. Returns the world, the vehicle and the tree with the speeds before and after the contact.
fn hit_tree(kind: &str, speed: f64) -> (World, UnitId, Tree, [f64; 2]) {
    let tree = lonely_tree(&alone("test:wood", kind, [0.0, 0.0], 0.0).0);
    let (mut world, unit) = alone("test:wood", kind, [tree.foot.x, -tree.foot.z - 8.0], 0.0);
    let top = if kind == "test:tank" { 18.0 } else { 25.0 };
    let order = Drive { throttle: speed / top, ..AHEAD };
    let MotionState::Vehicle(state) = &mut world.get_mut(unit).unwrap().motion else { panic!("not a vehicle") };
    state.speed = speed;
    let mut speeds = vec![];
    drive(&mut world, unit, order, 6.0 / speed, |w| speeds.push(self::state(w, unit).speed));
    let least = speeds.iter().copied().fold(f64::MAX, f64::min);
    (world, unit, tree, [speeds[0], least])
}

#[test]
fn trees_fall_before_vehicles_that_are_fast_enough() {
    let mut losses = vec![];
    for (kind, speed, falls) in [("test:tank", 8.0, true), ("test:tank", 0.4, false), ("test:car", 8.0, true), ("test:car", 1.5, false)] {
        let (mut world, unit, tree, [before, least]) = hit_tree(kind, speed);
        let fall = world.felled().get(tree.id).copied();
        println!("{kind} with {before:.1} m/s, down to {least:.2} m/s before a tree of {:.0} m", tree.height);
        assert_eq!(fall.is_some(), falls, "{kind} at {speed} m/s");
        let Some(fall) = fall else {
            assert!(least < 0.1 && flat(world.get(unit).unwrap().position).y > tree.foot.z + 2.9, "passes the trunk");
            continue;
        };
        losses.push((before - least) / tree.height);
        assert!(fall.heading.abs() < 0.05 && world.felled().falls().len() == 1);
        // The lying tree holds nobody up, not even at a walk.
        drive(&mut world, unit, STOP, 3.0, |_| {});
        drive(&mut world, unit, Drive { throttle: -0.1, ..AHEAD }, 60.0, |_| {});
        assert!(world.get(unit).unwrap().position.z > tree.foot.z + 10.0);
    }
    assert!((0.02..0.05).contains(&losses[0]) && (0.2..0.3).contains(&losses[1]), "loss per metre of height: {losses:?}");
}

#[test]
fn equal_drives_fell_equal_trees() {
    let trace = || {
        let (mut world, unit) = alone("test:wood", "test:tank", [40.0, -450.0], 0.0);
        drive(&mut world, unit, Drive { turn: 0.02, ..AHEAD }, 80.0, |_| {});
        let falls: Vec<_> = world.felled().falls().iter().map(|f| (f.tree.id, f.heading.to_bits())).collect();
        (falls, world.get(unit).unwrap().position.to_array().map(f64::to_bits))
    };
    let first = trace();
    println!("{} trees", first.0.len());
    assert!(first.0.len() > 4 && first == trace());
}

/// Smallest distance between the hulls of two units, measured from points around the first one.
fn gap(world: &World, a: UnitId, b: UnitId) -> f64 {
    let (a, b) = (world.get(a).unwrap(), world.get(b).unwrap());
    let hull = a.kind.hull;
    let rim = |x: f64, z: f64| b.distance(a.place(DVec3::new(x, 0.0, z)).with_y(b.position.y));
    let steps = (0..=20).map(|i| i as f64 / 20.0);
    steps.flat_map(|s| [rim(hull.low.x + (hull.high.x - hull.low.x) * s, hull.low.z), rim(hull.low.x, hull.low.z + (hull.high.z - hull.low.z) * s), rim(hull.high.x, hull.low.z + (hull.high.z - hull.low.z) * s)]).fold(f64::MAX, f64::min)
}

#[test]
fn buildings_and_vehicles_stop_the_way() {
    for obstacle in ["test:house", "test:tank"] {
        for heading in [0.0f64, 20.0, 40.0] {
            let along = [-60.0 * heading.to_radians().sin(), -60.0 * heading.to_radians().cos()];
            let text = placed("player", "test:car", "blue", along, heading, "") + &placed("wall", obstacle, "blue", [0.0, 0.0], 90.0, "");
            let mut world = land_world("test:meadow", &text);
            let (unit, wall) = (id(&world, "player"), id(&world, "wall"));
            let mut nearest = f64::MAX;
            drive(&mut world, unit, AHEAD, 15.0, |w| {
                nearest = nearest.min(gap(w, unit, wall));
                let (u, o) = (w.get(unit).unwrap(), w.get(wall).unwrap());
                assert!(o.distance(u.position.with_y(o.position.y)) > 0.5, "{obstacle} at {heading} degrees: passed through");
                assert!(u.health == u.kind.def.health && o.health == o.kind.def.health);
            });
            assert!(nearest < 0.1, "{obstacle} at {heading} degrees: never touched, {nearest:.1} m away");
            if heading == 0.0 {
                assert!(state(&world, unit).speed.abs() < 0.5, "drives on against {obstacle}");
            }
            // Whoever has hit a wall gets away from it.
            let before = world.get(unit).unwrap().position;
            drive(&mut world, unit, Drive { throttle: -1.0, turn: 0.0, brake: false }, 8.0, |_| {});
            assert!(world.get(unit).unwrap().position.distance(before) > 15.0, "caught at {obstacle}, {heading} degrees");
        }
    }
}

#[test]
fn a_flat_angle_leads_along_a_wall() {
    let text = placed("player", "test:tank", "blue", [-35.0, -24.0], 75.0, "") + &placed("wall", "test:hall", "blue", [0.0, 21.0], 0.0, "");
    let mut world = land_world("test:meadow", &text);
    let unit = id(&world, "player");
    drive(&mut world, unit, AHEAD, 20.0, |_| {});
    let u = world.get(unit).unwrap();
    assert!(u.position.x > 60.0 && state(&world, unit).speed > 8.0, "stuck at {:.0} with {:.1} m/s", u.position.x, state(&world, unit).speed);
}

#[test]
fn wrecks_roll_out_and_block_the_way() {
    let text = placed("player", "test:car", "blue", [0.0, -120.0], 0.0, "") + &placed("victim", "test:tank", "red", [0.0, 0.0], 0.0, "");
    let mut world = land_world("test:meadow", &text);
    let (unit, victim) = (id(&world, "player"), id(&world, "victim"));
    drive(&mut world, victim, AHEAD, 10.0, |_| {});
    let (speed, place) = (state(&world, victim).speed, world.get(victim).unwrap().position);
    // The car stops behind it.
    world.release(&"test:charge".into(), unit, place + DVec3::Y * 2.0, DVec3::NEG_Y * 60.0, None).unwrap();
    run(&mut world, 0.5, |_| {});
    let wreck = world.get(victim).unwrap();
    assert!(!wreck.alive() && speed > 10.0, "alive with {speed:.1} m/s");
    drive(&mut world, unit, AHEAD, 40.0, |_| {});
    let rolled = world.get(victim).unwrap().position.distance(place);
    assert!((5.0..speed * speed / 2.0).contains(&rolled), "rolls {rolled:.0} m from {speed:.1} m/s");
    let (car, wreck) = (world.get(unit).unwrap(), world.get(victim).unwrap());
    assert!(car.position.z > wreck.position.z && gap(&world, unit, victim) < 0.1);
    // It disappears after a minute, and the way is free.
    drive(&mut world, unit, AHEAD, 30.0, |_| {});
    assert!(world.get(victim).is_none() && state(&world, unit).speed > 10.0);
}
