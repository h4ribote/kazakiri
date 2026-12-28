//! What automatic drivers make of their orders.

mod land;
mod support;

use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Command, Event, Order, STEP, UnitId, World};
use land::*;
use std::fmt::Write;
use support::*;

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Place on the map from east and north.
fn place(at: [f64; 2]) -> DVec2 {
    DVec2::new(at[0], -at[1])
}

fn unit(name: &str, kind: &str, side: &str, at: [f64; 2], heading: f64, orders: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = '{side}'\nstart = {{ at = [{}, {}], heading = '{heading}deg' }}\norders = {{ {orders} }}\n", at[0], at[1])
}

fn route(name: &str, points: &[[f64; 2]], speed: f64, repeat: bool) -> String {
    format!("[routes.{name}]\npoints = {points:?}\nspeed = '{speed}m/s'\nrepeat = {repeat}\n")
}

/// Whether the hulls of two units touch or overlap, seen from the corners and the middles of the sides of the first one.
fn touch(w: &World, a: UnitId, b: UnitId) -> bool {
    let (Some(a), Some(b)) = (w.get(a), w.get(b)) else { return false };
    let hull = a.kind.hull;
    let points = [0.0, 0.5, 1.0].iter().flat_map(|x| [0.0, 0.25, 0.5, 0.75, 1.0].map(|z| hull.low + (hull.high - hull.low) * DVec3::new(*x, 0.5, z)));
    points.into_iter().any(|p| b.distance(a.place(p)) < 0.01)
}

/// Runs until a condition holds, and returns the time that it took.
fn until(world: &mut World, limit: f64, mut each: impl FnMut(&World), done: impl Fn(&World) -> bool) -> f64 {
    let start = world.time();
    while !done(world) {
        assert!(world.time() - start < limit, "not done after {limit} s");
        world.step(&[]);
        each(world);
    }
    world.time() - start
}

fn left(w: &World, unit: UnitId, to: [f64; 2]) -> f64 {
    flat(w.get(unit).unwrap().position).distance(place(to))
}

#[test]
fn a_route_leads_around_a_mountain() {
    // From the airfield to the other coast of the main island, whose middle no vehicle can cross.
    let end = [14_800.0, -400.0];
    for (kind, speed) in [("test:tank", 15.0), ("test:car", 20.0)] {
        let text = route("trip", &[[600.0, -900.0], end], speed, false) + &unit("traveller", kind, "blue", [400.0, 500.0], 0.0, "route = 'trip'");
        let mut world = land_world("test:archipelago", &text);
        let traveller = id(&world, "traveller");
        let (mut way, mut steepest, mut lowest) = (0.0, 0.0f64, f64::MAX);
        let time = until(
            &mut world,
            3600.0,
            |w| {
                let u = w.get(traveller).unwrap();
                way += u.velocity.length() * STEP;
                steepest = steepest.max((u.attitude * DVec3::Y).y.acos().to_degrees());
                lowest = lowest.min(w.terrain.ground(u.position.x, u.position.z));
            },
            |w| left(w, traveller, end) < 12.0,
        );
        println!("{kind}: {way:.0} m in {time:.0} s, slopes up to {steepest:.0} degrees, ground down to {lowest:.1} m");
        assert!(way > 18_000.0 && way < 30_000.0 && way / time > 0.6 * speed);
        assert!(steepest < 28.5 && lowest > -1.2);
        // It stays at the end.
        run(&mut world, 20.0, |_| {});
        assert!(left(&world, traveller, end) < 12.0 && world.get(traveller).unwrap().velocity.length() < 0.01);
    }
}

#[test]
fn points_are_passed_at_the_speed_of_the_route() {
    let points = [[0.0, 1000.0], [1000.0, 1000.0], [1000.0, 0.0]];
    for (kind, speed) in [("test:tank", 10.0), ("test:car", 12.0)] {
        let text = route("trip", &points, speed, false) + &unit("traveller", kind, "blue", [0.0, 0.0], 0.0, "route = 'trip'");
        let mut world = land_world("test:meadow", &text);
        let traveller = id(&world, "traveller");
        let mut nearest = [f64::MAX; 3];
        let mut slowest = f64::MAX;
        let time = until(
            &mut world,
            400.0,
            |w| {
                for (n, p) in nearest.iter_mut().zip(points) {
                    *n = n.min(left(w, traveller, p));
                }
                if w.time() > 15.0 && left(w, traveller, points[2]) > 100.0 {
                    slowest = slowest.min(w.get(traveller).unwrap().velocity.length());
                }
            },
            |w| left(w, traveller, points[2]) < 12.0,
        );
        println!("{kind}: {time:.0} s, slowest {slowest:.1} m/s");
        assert!(nearest.iter().all(|n| *n < 35.0), "{nearest:?}");
        assert!((time - 3000.0 / speed).abs() < 0.12 * 3000.0 / speed);
    }
}

#[test]
fn a_repeated_route_goes_on() {
    let points = [[0.0, 400.0], [300.0, 0.0]];
    let text = route("patrol", &points, 12.0, true) + &unit("guard", "test:tank", "blue", [0.0, 0.0], 0.0, "route = 'patrol'");
    let mut world = land_world("test:meadow", &text);
    let guard = id(&world, "guard");
    for _ in 0..3 {
        until(&mut world, 120.0, |_| {}, |w| left(w, guard, points[0]) < 40.0);
        until(&mut world, 120.0, |_| {}, |w| left(w, guard, points[1]) < 40.0);
    }
}

#[test]
fn unreachable_points_are_left_out() {
    // One point lies in the sea, another on top of the cliff.
    let points = [[0.0, 9500.0], [0.0, 0.0], [900.0, -900.0]];
    let text = route("trip", &points, 15.0, false) + &unit("traveller", "test:tank", "blue", [-900.0, -900.0], 0.0, "route = 'trip'");
    let mut world = land_world("test:cliff", &text);
    let traveller = id(&world, "traveller");
    until(&mut world, 600.0, |w| assert!(w.get(traveller).unwrap().position.y < 100.0), |w| left(w, traveller, points[2]) < 12.0);
}

/// Column of vehicles one behind the other, whose front goes to the north.
fn column(kinds: &[&str], from: [f64; 2]) -> String {
    let mut text = String::new();
    for (i, kind) in kinds.iter().enumerate() {
        write!(text, "{}", unit(&format!("v{i}"), kind, "blue", [from[0], from[1] - 20.0 * i as f64], 0.0, "route = 'trip'")).unwrap();
    }
    text
}

/// Lets a column arrive and checks that nobody touches anybody. Returns the time and the smallest distance between two centers on the way.
fn arrive(world: &mut World, count: usize, end: [f64; 2], limit: f64) -> (f64, f64) {
    let ids: Vec<UnitId> = (0..count).map(|i| id(world, &format!("v{i}"))).collect();
    let mut closest = f64::MAX;
    let time = until(
        world,
        limit,
        |w| {
            for (n, a) in ids.iter().enumerate() {
                for b in &ids[n + 1..] {
                    let distance = w.get(*a).unwrap().position.distance(w.get(*b).unwrap().position);
                    closest = closest.min(distance);
                    assert!(distance > 10.0 || !(touch(w, *a, *b) || touch(w, *b, *a)), "{a:?} touches {b:?} at {:.0} s", w.time());
                }
            }
        },
        |w| ids.iter().all(|i| left(w, *i, end) < 25.0 * count as f64 && w.get(*i).unwrap().velocity.length() < 0.05),
    );
    (time, closest)
}

#[test]
fn a_column_arrives_without_jams() {
    let kinds = ["test:tank", "test:tank", "test:car", "test:tank", "test:car", "test:car", "test:tank", "test:car"];
    // Around the end of the ridge, with a sharp turn at the end.
    let points = [[0.0, -400.0], [0.0, 500.0], [-300.0, 500.0]];
    let text = route("trip", &points, 12.0, false) + &column(&kinds, [0.0, -700.0]);
    let mut world = land_world("test:ridge", &text);
    let (time, closest) = arrive(&mut world, kinds.len(), points[2], 400.0);
    println!("{time:.0} s, at least {closest:.1} m between the centers");
    assert!(closest > 8.0 && time < 200.0);
}

#[test]
fn a_town_is_crossed_between_the_houses() {
    let mut text = route("trip", &[[0.0, 300.0]], 10.0, false) + &column(&["test:tank", "test:car", "test:tank"], [3.0, -250.0]);
    // Houses of 12 m with streets of 14 m between them.
    for i in 0..9 {
        for k in 0..9 {
            write!(text, "{}", unit(&format!("house_{i}_{k}"), "test:house", "red", [(i as f64 - 4.0) * 26.0 + if k % 2 == 0 { 0.0 } else { 9.0 }, (k as f64 - 4.0) * 26.0], 0.0, "")).unwrap();
        }
    }
    let mut world = land_world("test:meadow", &text);
    let houses: Vec<UnitId> = world.units().iter().filter(|u| u.class() == Class::Structure).map(|u| u.id).collect();
    let cars: Vec<UnitId> = (0..3).map(|i| id(&world, &format!("v{i}"))).collect();
    // Steps in which the tanks and the car touch a house.
    let mut touched = [0, 0];
    let mut check = |w: &World| {
        for car in &cars {
            let at = w.get(*car).unwrap().position;
            let touches = houses.iter().any(|h| w.get(*h).unwrap().position.distance(at) < 15.0 && touch(w, *car, *h));
            touched[usize::from(*car == cars[1])] += touches as usize;
        }
    };
    let time = until(&mut world, 400.0, &mut check, |w| cars.iter().all(|c| left(w, *c, [0.0, 300.0]) < 70.0 && w.get(*c).unwrap().velocity.length() < 0.05));
    println!("{time:.0} s through the town, {touched:?} steps in touch with a house");
    // The wide turns of the car may scrape along a wall for a moment.
    assert!(time < 200.0 && touched[0] == 0 && (touched[1] as f64) < 1.0 / STEP);
}

#[test]
fn a_way_prefers_open_ground_to_a_wood() {
    // The straight way leads through the edge of the wood, which has a radius of 500 m.
    for (kind, aside) in [("test:tank", 340.0), ("test:car", 400.0)] {
        let text = route("trip", &[[260.0, 900.0]], 12.0, false) + &unit("traveller", kind, "blue", [260.0, -900.0], 0.0, "route = 'trip'");
        let mut world = land_world("test:wood", &text);
        let traveller = id(&world, "traveller");
        let mut farthest = 0.0f64;
        let time = until(&mut world, 400.0, |w| farthest = farthest.max(w.get(traveller).unwrap().position.x), |w| left(w, traveller, [260.0, 900.0]) < 12.0);
        println!("{kind}: up to {farthest:.0} m to the east, {time:.0} s, {} trees felled", world.felled().falls().len());
        assert!(farthest > aside && farthest < 700.0 && time < 250.0);
    }
    // In the middle of the wood the way out of it is short enough.
    let text = route("trip", &[[0.0, 900.0]], 12.0, false) + &unit("traveller", "test:car", "blue", [0.0, 0.0], 0.0, "route = 'trip'");
    let mut world = land_world("test:wood", &text);
    let traveller = id(&world, "traveller");
    until(&mut world, 200.0, |_| {}, |w| left(w, traveller, [0.0, 900.0]) < 12.0);
}

#[test]
fn vehicles_pass_each_other_and_a_wreck() {
    let text = route("there", &[[0.0, 400.0]], 12.0, false)
        + &route("back", &[[0.0, -400.0]], 12.0, false)
        + &unit("a", "test:tank", "blue", [0.0, -400.0], 0.0, "route = 'there'")
        + &unit("b", "test:car", "blue", [1.0, 400.0], 180.0, "route = 'back'")
        + &unit("parked", "test:car", "blue", [0.0, -100.0], 90.0, "");
    let mut world = land_world("test:meadow", &text);
    let [a, b, parked] = ["a", "b", "parked"].map(|n| id(&world, n));
    let time = until(&mut world, 200.0, |w| assert!(!touch(w, a, b) && !touch(w, a, parked) && !touch(w, b, parked), "touched at {:.0} s", w.time()), |w| left(w, a, [0.0, 400.0]) < 12.0 && left(w, b, [0.0, -400.0]) < 12.0);
    assert!(time < 110.0, "{time:.0} s");
}

#[test]
fn without_orders_vehicles_stand_still() {
    let mut world = land_world("test:meadow", &(unit("idler", "test:hunter", "blue", [0.0, 0.0], 0.0, "") + &unit("enemy", "test:tank", "red", [700.0, 0.0], 0.0, "")));
    let idler = id(&world, "idler");
    let events = run(&mut world, 40.0, |_| {});
    let u = world.get(idler).unwrap();
    assert!(u.position.with_y(0.0).length() < 0.1);
    // It defends itself and shows its front to the enemy in the east.
    assert!(u.forward().x > 0.98, "looks to {}", u.forward());
    assert!(events.iter().any(|(_, e)| matches!(e, Event::Fired { by, .. } if *by == idler)));
}

#[test]
fn an_attack_finds_halts_and_goes_on() {
    // The target stands behind the ridge, not far from the route.
    let points = [[600.0, -700.0], [600.0, 900.0], [0.0, 900.0]];
    let text = route("trip", &points, 14.0, false) + &unit("hunter", "test:hunter", "blue", [0.0, -700.0], 0.0, "route = 'trip', attack = ['target']") + &unit("target", "test:strong_tank", "red", [-200.0, 400.0], 90.0, "");
    let mut world = land_world("test:ridge", &text);
    let (hunter, target) = (id(&world, "hunter"), id(&world, "target"));
    let distance = |w: &World| w.get(hunter).unwrap().position.distance(w.get(target).unwrap().position);
    run(&mut world, 20.0, |_| {});
    assert!(world.known(hunter).is_empty(), "sees through the ridge");
    until(&mut world, 200.0, |_| {}, |w| !w.known(hunter).is_empty());
    let seen = distance(&world);
    let mut halted = None;
    let time = until(
        &mut world,
        200.0,
        |w| {
            if w.get(hunter).unwrap().velocity.length() < 0.1 {
                halted.get_or_insert(distance(w));
            }
        },
        |w| !w.get(target).is_some_and(|t| t.alive()),
    );
    let halted = halted.expect("shoots without a halt");
    println!("seen at {seen:.0} m, halt at {halted:.0} m, destroyed after {time:.0} s");
    assert!(halted < 0.76 * 800.0 && halted > 300.0);
    until(&mut world, 200.0, |_| {}, |w| left(w, hunter, points[2]) < 12.0);
}

#[test]
fn points_that_a_fight_has_led_past_are_left_out() {
    // The target draws the hunter away from the first point and closer to the second one.
    let end = [900.0, 900.0];
    let text = route("trip", &[[-800.0, 0.0], end], 14.0, false) + &unit("hunter", "test:hunter", "blue", [0.0, 0.0], 90.0, "route = 'trip', attack = ['target']") + &unit("target", "test:tank", "red", [900.0, 300.0], 0.0, "");
    let mut world = land_world("test:meadow", &text);
    let (hunter, target) = (id(&world, "hunter"), id(&world, "target"));
    let mut west = 0.0f64;
    until(&mut world, 300.0, |w| west = west.min(w.get(hunter).unwrap().position.x), |w| left(w, hunter, end) < 12.0);
    assert!(!world.get(target).is_some_and(|t| t.alive()) && west > -30.0, "turned back to {west:.0}");
}

#[test]
fn an_attack_with_missiles_needs_no_fire_control() {
    let text = unit("hunter", "test:lancer", "blue", [0.0, -1500.0], 0.0, "attack = ['target']") + &unit("target", "test:strong_tank", "red", [300.0, 1000.0], 90.0, "");
    let mut world = land_world("test:meadow", &text);
    let (hunter, target) = (id(&world, "hunter"), id(&world, "target"));
    let mut first = None;
    until(
        &mut world,
        300.0,
        |w| {
            if w.events().iter().any(|e| matches!(e, Event::Launched { by, .. } if *by == hunter)) {
                first.get_or_insert(w.get(hunter).unwrap().position.distance(w.get(target).unwrap().position));
            }
        },
        |w| !w.get(target).is_some_and(|t| t.alive()),
    );
    assert!(first.unwrap() < 2000.0, "{first:?}");
}

#[test]
fn a_weapon_without_its_fire_control_does_not_hold_up_an_attack() {
    // The missiles reach farther than the gun, and have a fire control of their own.
    let mut library = land_library();
    let taken = |unit: &str, name: &str| library.units[&unit.into()].value.components[name].clone();
    let (rail, mut guide) = (taken("test:lancer", "rail"), taken("test:hunter", "gunner"));
    if let Component::FireControl(f) = &mut guide {
        f.weapons = vec!["rail".into()];
    }
    let entry = library.units.get_mut(&"test:hunter".into()).unwrap();
    let mut both = (*entry.value).clone();
    both.components.extend([("rail".to_string(), rail), ("guide".to_string(), guide)]);
    entry.value = both.into();
    let text = unit("hunter", "test:hunter", "blue", [0.0, -1500.0], 0.0, "attack = ['target']") + &unit("target", "test:strong_tank", "red", [0.0, 300.0], 90.0, "");
    let mut world = try_world(library, "test:meadow", &text, 1).unwrap();
    let (hunter, target) = (id(&world, "hunter"), id(&world, "target"));
    let guide = part(&world, hunter, "guide");
    world.get_mut(hunter).unwrap().equipment[guide].working = false;
    let mut halted = None;
    let halts = |w: &World| {
        assert!(!w.events().iter().any(|e| matches!(e, Event::Launched { .. })));
        let unit = w.get(hunter).unwrap();
        if w.time() > 10.0 && unit.velocity.length() < 0.1 {
            halted.get_or_insert(unit.position.distance(w.get(target).unwrap().position));
        }
    };
    until(&mut world, 300.0, halts, |w| !w.get(target).is_some_and(|t| t.alive()));
    assert!(halted.unwrap() < 800.0, "it halts at {halted:?}, where only the missiles would reach");
}

#[test]
fn a_released_vehicle_returns_to_its_route() {
    let end = [0.0, 600.0];
    let text = route("trip", &[end], 12.0, false) + &unit("player", "test:car", "blue", [0.0, 0.0], 0.0, "route = 'trip'");
    let mut world = land_world("test:meadow", &text);
    let player = id(&world, "player");
    let away = Order::Drive(kazakiri_sim::Drive { throttle: 0.8, turn: 0.3, brake: false });
    for _ in 0..(20.0 / STEP) as usize {
        world.step(&[Command { unit: player, order: away.clone() }]);
    }
    world.step(&[Command { unit: player, order: Order::Release }]);
    until(&mut world, 200.0, |_| {}, |w| left(w, player, end) < 12.0);
}

#[test]
fn a_vehicle_leaves_ground_that_is_too_steep() {
    // Between the limit of the vehicles and the steepest part of the cliff, with the front uphill, downhill and across.
    let end = [0.0, -1500.0];
    for kind in ["test:tank", "test:car"] {
        for (north, heading) in [(-655.0, 180.0), (-645.0, 0.0), (-630.0, 90.0), (-610.0, 0.0)] {
            let text = route("trip", &[end], 12.0, false) + &unit("traveller", kind, "blue", [0.0, north], heading, "route = 'trip'");
            let mut world = land_world("test:cliff", &text);
            let traveller = id(&world, "traveller");
            let time = until(&mut world, 200.0, |_| {}, |w| left(w, traveller, end) < 12.0);
            println!("{kind} from {north} with the front to {heading}: {time:.0} s");
        }
    }
}

#[test]
fn a_human_leaves_a_vehicle_on_a_slope_and_it_goes_on() {
    let end = [0.0, -2000.0];
    let text = route("trip", &[end], 12.0, false) + &unit("player", "test:tank", "blue", [0.0, -900.0], 0.0, "route = 'trip'");
    let mut world = land_world("test:cliff", &text);
    let player = id(&world, "player");
    let uphill = kazakiri_sim::Drive { throttle: 1.0, turn: 0.0, brake: false };
    for _ in 0..(50.0 / STEP) as usize {
        world.step(&[Command { unit: player, order: Order::Drive(uphill) }]);
    }
    let tilt = (world.get(player).unwrap().attitude * DVec3::Y).y.acos().to_degrees();
    assert!(tilt > 28.0, "only {tilt:.0} degrees");
    world.step(&[Command { unit: player, order: Order::Release }]);
    until(&mut world, 250.0, |_| {}, |w| left(w, player, end) < 12.0);
}

#[test]
fn a_human_leaves_a_vehicle_elsewhere_and_it_takes_the_sensible_way() {
    // The way led around the eastern end of the ridge, but the human has taken the vehicle beyond the ridge and past the first point.
    let points = [[-900.0, -300.0], [0.0, 1200.0]];
    let text = route("trip", &points, 12.0, false) + &unit("player", "test:car", "blue", [-100.0, -700.0], 0.0, "route = 'trip'");
    let mut world = land_world("test:ridge", &text);
    let player = id(&world, "player");
    world.step(&[Command { unit: player, order: Order::Release }]);
    run(&mut world, 20.0, |_| {});
    world.step(&[Command { unit: player, order: Order::Drive(kazakiri_sim::Drive { throttle: 0.0, turn: 0.0, brake: true }) }]);
    run(&mut world, 5.0, |_| {});
    let y = world.terrain.ground(-600.0, -300.0) + 1.0;
    put(&mut world, player, DVec3::new(-600.0, y, -300.0), DVec3::ZERO);
    run(&mut world, 1.0, |_| {});
    world.step(&[Command { unit: player, order: Order::Release }]);
    let mut back = f64::MIN;
    let time = until(&mut world, 200.0, |w| back = back.max(w.get(player).unwrap().position.z), |w| left(w, player, points[1]) < 12.0);
    assert!(time < 130.0 && back < -200.0, "{time:.0} s, back to {back:.0}");
}

#[test]
fn vehicles_beside_each_other_go_on() {
    let routes = route("there", &[[600.0, 0.0]], 12.0, false) + &route("back", &[[-600.0, 0.0]], 12.0, false);
    for kind in ["std:truck", "std:tank"] {
        for (beside, ahead) in [(2.6, 2.0), (3.6, 4.5), (-3.0, 6.0), (-3.6, 2.0)] {
            // One that comes the other way, and one that stands there for good.
            for orders in ["route = 'back'", ""] {
                let beside = if kind == "std:tank" { beside + f64::signum(beside) } else { beside };
                let text = routes.clone() + &unit("a", kind, "blue", [0.0, 0.0], 90.0, "route = 'there'") + &unit("b", kind, "blue", [ahead, -beside], 270.0, orders);
                let mut world = land_world("test:meadow", &text);
                let [a, b] = ["a", "b"].map(|n| id(&world, n));
                until(&mut world, 200.0, |_| {}, |w| left(w, a, [600.0, 0.0]) < 12.0 && (orders.is_empty() || left(w, b, [-600.0, 0.0]) < 12.0));
            }
        }
    }
}

#[test]
fn a_target_that_comes_down_is_pursued_again() {
    // Nobody gets to the top of the cliff, where the target stands at first.
    let text = unit("hunter", "test:hunter", "blue", [0.0, -2000.0], 0.0, "attack = ['prey']") + &unit("prey", "test:strong_tank", "red", [0.0, 0.0], 90.0, "");
    let mut world = land_world("test:cliff", &text);
    let (hunter, prey, blue) = (id(&world, "hunter"), id(&world, "prey"), world.side("blue").unwrap());
    run(&mut world, 200.0, |w| _ = w.observe(blue, prey));
    let y = world.terrain.ground(2000.0, 1500.0) + 1.0;
    put(&mut world, prey, DVec3::new(2000.0, y, 1500.0), DVec3::ZERO);
    let start = world.time();
    while world.get(prey).is_some_and(|p| p.alive()) {
        assert!(world.time() - start < 400.0, "stands at {:.0}", world.get(hunter).unwrap().position);
        world.observe(blue, prey);
        world.step(&[]);
    }
}

#[test]
fn a_building_in_the_line_of_fire_needs_another_place() {
    let mut library = land_library();
    let map = "name = 'Farm'\nsize = '20km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }\nground = { tree_line = '-1km' }\nobjects.pier = { unit = 'std:pier', at = [0, 125], heading = '90deg' }\nobjects.hall = { unit = 'test:hall', at = [0, 100] }";
    add_map(&mut library, "test:farm", map);
    let text = unit("hunter", "test:lancer", "blue", [0.0, 0.0], 0.0, "attack = ['prey']") + &unit("prey", "test:strong_tank", "red", [0.0, 900.0], 90.0, "");
    let mut world = try_world(library, "test:farm", &text, 1).unwrap();
    let (hunter, prey, blue) = (id(&world, "hunter"), id(&world, "prey"), world.side("blue").unwrap());
    let mut from = None;
    for _ in 0..(200.0 / STEP) as usize {
        world.observe(blue, prey);
        world.step(&[]);
        if world.events().iter().any(|e| matches!(e, Event::Launched { by, .. } if *by == hunter)) {
            from.get_or_insert(world.get(hunter).unwrap().position);
        }
    }
    let from = from.expect("never fires");
    assert!(from.x.abs() > 25.0 || from.z < -130.0, "fires from {from:.0}");
    assert!(!world.get(prey).is_some_and(|p| p.alive()));
}

#[test]
fn drivers_see_enemies_where_their_contacts_are() {
    // Speed after some seconds of a car that drives to the north. The enemy is reported at one place and really is at another one.
    let speed = |reported: Option<f64>, real: DVec3| {
        let text = route("trip", &[[0.0, 1500.0]], 15.0, false) + &unit("traveller", "test:car", "blue", [0.0, 0.0], 0.0, "route = 'trip'") + &unit("foe", "test:tank", "red", [reported.unwrap_or(900.0), 24.0], 90.0, "");
        let mut world = land_world("test:meadow", &text);
        let (traveller, foe, blue) = (id(&world, "traveller"), id(&world, "foe"), world.side("blue").unwrap());
        if reported.is_some() {
            world.observe(blue, foe);
        }
        put(&mut world, foe, real.with_y(51.0), DVec3::ZERO);
        run(&mut world, 3.0, |_| {});
        world.get(traveller).unwrap().velocity.length()
    };
    let far = DVec3::new(900.0, 0.0, -24.0);
    let (free, before, hidden) = (speed(None, far), speed(Some(0.0), far), speed(None, DVec3::new(0.0, 0.0, -24.0)));
    println!("{free:.1} m/s on a free way, {before:.1} m/s before a contact, {hidden:.1} m/s before an enemy that nobody has seen");
    assert!(before < free - 1.0 && (hidden - free).abs() < 0.1);
}

/// Level places on the main island at the crossings of a grid, in an order that jumps over the island.
fn level_places(terrain: &kazakiri_terrain::Terrain, from: [f64; 2], step: f64, side: usize) -> Vec<[f64; 2]> {
    let count = side * side;
    let all = (0..count).map(|i| (i * 7919) % count).map(|i| [from[0] + step * (i % side) as f64, from[1] + step * (i / side) as f64]);
    all.filter(|p| terrain.ground(p[0], -p[1]) > 5.0 && kazakiri_sim::vehicle::slope(terrain, 40.0, p[0], -p[1]) < 0.12).collect()
}

#[test]
fn many_vehicles_with_goals_of_their_own_set_out_soon() {
    let terrain = land_world("test:archipelago", "").terrain.clone();
    let (starts, goals) = (level_places(&terrain, [-1500.0, -1500.0], 60.0, 50), level_places(&terrain, [0.0, -6000.0], 450.0, 30));
    let mut text = String::new();
    for i in 0..100 {
        let kind = if i % 2 == 0 { "test:tank" } else { "test:car" };
        write!(text, "{}{}", route(&format!("r{i}"), &[goals[i]], 15.0, false), unit(&format!("v{i}"), kind, "blue", starts[i], 0.0, &format!("route = 'r{i}'"))).unwrap();
    }
    let mut world = land_world("test:archipelago", &text);
    let ids: Vec<UnitId> = (0..100).map(|i| id(&world, &format!("v{i}"))).collect();
    let (mut standing, mut longest, mut slowest) = (vec![0.0f64; 100], vec![0.0f64; 100], 0.0f64);
    let begin = std::time::Instant::now();
    while world.time() < 200.0 {
        let before = std::time::Instant::now();
        for _ in 0..6 {
            world.step(&[]);
        }
        slowest = slowest.max(before.elapsed().as_secs_f64());
        for (n, i) in ids.iter().enumerate() {
            // Goals in the mountains that no way leads to are given up.
            let u = world.get(*i).unwrap();
            let rests = u.velocity.length() < 0.2 && u.orders.next == 0;
            standing[n] = if rests { standing[n] + 0.05 } else { 0.0 };
            longest[n] = longest[n].max(standing[n]);
        }
    }
    longest.sort_by(f64::total_cmp);
    println!("stood for {:.0} s in the middle, {:.0} s at nine of ten and {:.0} s at most; {:.1} ms per tick, {:.1} ms at most", longest[50], longest[90], longest[99], begin.elapsed().as_secs_f64() / 4000.0 * 1000.0, slowest * 1000.0);
    assert!(longest[90] < 20.0);
}

/// Two platoons that meet among houses.
fn battle(seed: u64) -> World {
    let mut text = route("trip", &[[0.0, 1500.0]], 14.0, false) + &route("back", &[[0.0, -1500.0]], 14.0, false);
    for i in 0..6 {
        let x = 60.0 * i as f64 - 150.0;
        write!(text, "{}", unit(&format!("blue_{i}"), "test:hunter", "blue", [x, -1500.0], 0.0, "route = 'trip', attack = ['red_0', 'red_1', 'red_2']")).unwrap();
        write!(text, "{}", unit(&format!("red_{i}"), "test:hunter", "red", [x + 20.0, 1500.0], 180.0, "route = 'back'")).unwrap();
        write!(text, "{}", unit(&format!("house_{i}"), "test:house", "red", [x, 40.0 * i as f64 - 100.0], 30.0, "")).unwrap();
    }
    try_world(land_library(), "test:meadow", &text, seed).unwrap()
}

#[test]
fn equal_seeds_give_equal_battles() {
    let trace = |seed: u64| {
        let mut world = battle(seed);
        let mut all = vec![];
        for _ in 0..12 {
            run(&mut world, 15.0, |_| {});
            all.extend(world.units().iter().flat_map(|u| [u.position.x, u.position.y, u.position.z, u.velocity.x, u.health]).map(f64::to_bits));
        }
        all
    };
    let first = trace(1);
    assert!(first == trace(1) && first != trace(2));
}
