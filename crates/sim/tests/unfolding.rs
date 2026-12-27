//! Vehicles that stand still and set up before some of their components work.

mod land;
mod support;

use kazakiri_data::Library;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Drive, Event, Order, UnitId, World};
use land::*;
use support::*;

/// Tank whose raised gun and whose radar work only while it is set up. Neither limit of the gun allows its rest position.
const BATTERY: &str = r#"
name = "Battery"
class = "vehicle"
health = 100
model = "test:battery"
signature = { front = "10m2", side = "20m2", rear = "10m2" }
[motion]
type = "vehicle"
length = "7m"
width = "3.6m"
height = "2.4m"
center = [0.0, 1.0, 3.5]
contacts = [[-1.4, 0.0, 0.8], [1.4, 0.0, 0.8], [-1.4, 0.0, 6.2], [1.4, 0.0, 6.2]]
max_speed = "18m/s"
reverse_speed = "6m/s"
response = "14s"
steering = { pivot = "40deg/s" }
climb = "30deg"
ford = "1.2m"
[setup]
stages = { legs = "4s", mast = "6s" }
needs = ["radar", "rail"]
packing = 0.5
mounts = { radar = "radar_up" }
[components.radar]
type = "radar"
mount = "radar"
band = "S"
range = "60km"
detects = ["aircraft"]
[components.eyes]
type = "optic"
mount = "radar"
range = "50m"
[components.rail]
type = "launcher"
unit = "test:dart"
count = 8
interval = "1s"
range = ["500m", "20km"]
speed = "40m/s"
against = ["aircraft", "vehicle"]
turret = { rate = "30deg/s", elevation = ["45deg", "60deg"] }
[components.crew]
type = "fire_control"
weapons = ["rail"]
engages = ["aircraft", "vehicle"]
reaction = "1s"
"#;

const MODEL: &str = "file = 'none.glb'\nmounts = { radar = { at = [0.0, 1.5, 3.5] }, radar_up = { at = [0.0, 9.0, 4.0], direction = [0.0, 1.0, 0.0] } }";

/// Time in seconds for setting the battery up and for packing it.
const UP: f64 = 10.0;
const DOWN: f64 = 5.0;

fn armory() -> Library {
    let mut library = land_library();
    add_unit(&mut library, "test:unfolding", BATTERY);
    add_model(&mut library, "test:battery", MODEL);
    // A wave of the ground a little higher than a vehicle.
    add_map(
        &mut library,
        "test:crest",
        "name = 'Crest'\nsize = '20km'\nground = { tree_line = '-1km' }\nlayers.land = { type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }\nlayers.crest = { type = 'plateau', at = [0, 60], radius = '5m', height = '53.5m', blend = '35m' }",
    );
    library
}

/// World with one battery, or another unit, of the player on a map.
fn alone(map: &str, kind: &str, at: [f64; 2], more: &str) -> (World, UnitId) {
    let world = try_world(armory(), map, &format!("[units.player]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = [{}, {}] }}\n{more}\n", at[0], at[1]), 1).unwrap();
    let unit = id(&world, "player");
    (world, unit)
}

fn order(world: &mut World, unit: UnitId, order: Order) -> Vec<Event> {
    world.step(&[Command { unit, order }]);
    world.events().to_vec()
}

fn out(world: &World, unit: UnitId, component: &str) -> f64 {
    world.get(unit).unwrap().input(&format!("{component}.out")).unwrap()
}

fn stages(world: &World, unit: UnitId) -> [f64; 2] {
    ["setup.legs", "setup.mast"].map(|name| world.get(unit).unwrap().input(name).unwrap())
}

fn speed(world: &World, unit: UnitId) -> f64 {
    let MotionState::Vehicle(state) = &world.get(unit).unwrap().motion else { panic!("not a vehicle") };
    state.speed
}

/// Runs with the same controls of a human in every step, and collects the refusals.
fn drive(world: &mut World, unit: UnitId, drive: Drive, seconds: f64) -> Vec<Refusal> {
    let mut refused = vec![];
    let end = world.time() + seconds;
    while world.time() < end {
        let events = order(world, unit, Order::Drive(drive));
        refused.extend(events.iter().filter_map(|e| if let Event::Refused { reason, .. } = e { Some(*reason) } else { None }));
    }
    refused
}

const AHEAD: Drive = Drive { throttle: 1.0, turn: 0.3, brake: false };
const REST: Drive = Drive { throttle: 0.0, turn: 0.0, brake: false };

#[test]
fn stages_run_one_after_the_other_and_back() {
    let (mut world, unit) = alone("test:meadow", "test:unfolding", [0.0, 0.0], "");
    drive(&mut world, unit, REST, 1.0);
    assert_eq!((stages(&world, unit), out(&world, unit, "radar"), out(&world, unit, "eyes")), ([0.0, 0.0], 0.0, 1.0));
    order(&mut world, unit, Order::SetUp(true));
    let mut course = vec![];
    for _ in 0..11 {
        course.push((stages(&world, unit).map(|s| (s * 10.0).round() / 10.0), out(&world, unit, "radar")));
        drive(&mut world, unit, REST, 1.0);
    }
    println!("{course:?}");
    assert_eq!((course[2].0, course[4].0, course[7].0), ([0.5, 0.0], [1.0, 0.0], [1.0, 0.5]));
    assert!(course[..10].iter().all(|c| c.1 == 0.0) && out(&world, unit, "radar") == 1.0 && world.get(unit).unwrap().is_set_up());
    // Nothing works any more from the first moment of packing.
    order(&mut world, unit, Order::SetUp(false));
    drive(&mut world, unit, REST, 0.1);
    assert!(out(&world, unit, "radar") == 0.0 && stages(&world, unit)[1] > 0.0);
    // The rail comes down first, which takes 1.5 s from 45 degrees.
    drive(&mut world, unit, REST, 1.5 + DOWN);
    assert!(world.get(unit).unwrap().is_packed() && stages(&world, unit) == [0.0, 0.0]);
}

#[test]
fn a_vehicle_that_is_not_packed_stands_still() {
    let (mut world, unit) = alone("test:meadow", "test:unfolding", [0.0, 0.0], "");
    drive(&mut world, unit, AHEAD, 8.0);
    assert!(speed(&world, unit) > 5.0);
    // The order brakes a moving vehicle, which unfolds once it stands.
    order(&mut world, unit, Order::SetUp(true));
    let begun = world.time();
    while speed(&world, unit) > 0.3 {
        assert!(stages(&world, unit) == [0.0, 0.0] && world.time() - begun < 5.0);
        drive(&mut world, unit, AHEAD, 0.1);
    }
    drive(&mut world, unit, AHEAD, 1.0);
    let place = world.get(unit).unwrap().position;
    drive(&mut world, unit, AHEAD, UP + 1.0);
    order(&mut world, unit, Order::SetUp(false));
    drive(&mut world, unit, AHEAD, 0.7 * DOWN);
    let u = world.get(unit).unwrap();
    assert!(u.position.distance(place) < 0.01 && !u.is_packed(), "moved by {:.2} m", u.position.distance(place));
    drive(&mut world, unit, AHEAD, 10.0);
    assert!(world.get(unit).unwrap().position.distance(place) > 20.0);
}

#[test]
fn half_done_work_is_turned_around() {
    let (mut world, unit) = alone("test:meadow", "test:unfolding", [0.0, 0.0], "");
    order(&mut world, unit, Order::SetUp(true));
    drive(&mut world, unit, REST, 4.0);
    order(&mut world, unit, Order::SetUp(false));
    drive(&mut world, unit, REST, 2.2);
    assert!(world.get(unit).unwrap().is_packed(), "{:?}", stages(&world, unit));
    order(&mut world, unit, Order::SetUp(true));
    drive(&mut world, unit, REST, UP + 0.2);
    assert!(world.get(unit).unwrap().is_set_up());
}

#[test]
fn slopes_and_water_are_refused() {
    // On the slope of the hill, and in shallow water before the coast.
    for (map, at, reason) in [("test:hill", [0.0, -1000.0], Refusal::Steep), ("test:coast", [0.0, 648.0], Refusal::Wet)] {
        let (mut world, unit) = alone(map, "test:unfolding", at, "");
        drive(&mut world, unit, Drive { brake: true, ..REST }, 0.02);
        order(&mut world, unit, Order::SetUp(true));
        assert_eq!(drive(&mut world, unit, Drive { brake: true, ..REST }, 1.0), [reason], "{map}");
        assert!(world.get(unit).unwrap().is_packed());
    }
    let (mut world, unit) = alone("test:meadow", "test:tank", [0.0, 0.0], "");
    let events = order(&mut world, unit, Order::SetUp(true));
    assert!(matches!(&events[..], [Event::Refused { reason: Refusal::Unknown, .. }]), "{events:?}");
}

#[test]
fn turrets_rest_before_anything_folds() {
    let (mut world, unit) = alone("test:meadow", "test:unfolding", [0.0, 0.0], "set_up = true");
    let elevation = |w: &World| w.get(unit).unwrap().input("rail.elevation").unwrap().to_degrees();
    let side = world.side("blue").unwrap();
    let target = world.insert(&"test:target".into(), world.side("red"), DVec3::new(9000.0, 3000.0, 100.0), DVec3::ZERO).unwrap();
    world.get_mut(target).unwrap().health = 1e9;
    let contact = world.observe(side, target).unwrap();
    order(&mut world, unit, Order::Target(Some(contact)));
    drive(&mut world, unit, REST, 4.0);
    let turned = |w: &World| w.get(unit).unwrap().input("rail.azimuth").unwrap().to_degrees();
    assert!(elevation(&world) > 44.0 && turned(&world) > 80.0, "{:.0} {:.0}", elevation(&world), turned(&world));
    order(&mut world, unit, Order::SetUp(false));
    drive(&mut world, unit, REST, 2.0);
    assert!((20.0..40.0).contains(&turned(&world)) && stages(&world, unit) == [1.0, 1.0], "the turret still comes back");
    drive(&mut world, unit, REST, 2.0);
    assert!(turned(&world).abs() < 0.1 && elevation(&world).abs() < 0.1 && stages(&world, unit)[1] < 1.0);
    // A turret that is broken cannot come back, and the crew folds the rest around it.
    let (mut world, unit) = alone("test:meadow", "test:unfolding", [0.0, 0.0], "set_up = true");
    drive(&mut world, unit, REST, 3.0);
    let rail = part(&world, unit, "rail");
    world.get_mut(unit).unwrap().equipment[rail].working = false;
    order(&mut world, unit, Order::SetUp(false));
    drive(&mut world, unit, REST, DOWN + 0.3);
    assert!(world.get(unit).unwrap().is_packed() && world.get(unit).unwrap().equipment[rail].elevation > 0.7);
}

#[test]
fn a_radar_is_raised_with_the_vehicle() {
    let (mut world, unit) = alone("test:meadow", "test:unfolding", [0.0, 0.0], "");
    let radar = part(&world, unit, "radar");
    let muzzle = |w: &World| w.get(unit).unwrap().muzzle(radar);
    let ground = world.terrain.ground(0.0, 0.0);
    drive(&mut world, unit, REST, 0.5);
    assert!((muzzle(&world).0.y - ground - 1.5).abs() < 0.01 && muzzle(&world).1.distance(DVec3::NEG_Z) < 0.01);
    order(&mut world, unit, Order::SetUp(true));
    drive(&mut world, unit, REST, UP + 0.2);
    let (place, direction) = muzzle(&world);
    assert!((place.y - ground - 9.0).abs() < 0.01 && direction.distance(DVec3::Y) < 0.01, "{place} {direction}");
}

/// Contacts of vehicles that a unit has seen within the last second.
fn seen(world: &World, unit: UnitId) -> usize {
    world.known(unit).iter().filter(|c| world.time() - c.seen < 1.0).count()
}

#[test]
fn a_mast_sees_over_the_crest_that_hides_the_car() {
    let text = "[units.enemy]\nunit = 'test:tank'\nside = 'red'\nstart = { at = [0, 1500], heading = '90deg' }";
    let (mut world, unit) = alone("test:crest", "std:scout_car", [0.0, 0.0], text);
    let enemy = id(&world, "enemy");
    drive(&mut world, unit, REST, 3.0);
    assert_eq!((seen(&world, unit), seen(&world, enemy)), (0, 0));
    order(&mut world, unit, Order::SetUp(true));
    drive(&mut world, unit, REST, 11.5);
    assert_eq!(seen(&world, unit), 0, "the head still comes out of the mast");
    drive(&mut world, unit, REST, 1.5);
    assert_eq!(seen(&world, unit), 1);
    // The line of sight of the player begins at the head of the mast.
    let place = |w: &World| w.get(unit).unwrap().lookout().y;
    let raised = place(&world);
    order(&mut world, unit, Order::SetUp(false));
    drive(&mut world, unit, REST, 1.0);
    assert!(raised - place(&world) > 2.0);
    drive(&mut world, unit, REST, 8.0);
    assert_eq!(seen(&world, unit), 0);
}

/// World in which the battery stands under an automatic crew beside a lonely post of the player.
fn automatic(more: &str, text: &str) -> (World, UnitId) {
    let world = try_world(armory(), "test:meadow", &format!("[units.battery]\nunit = 'test:unfolding'\nside = 'blue'\nstart = {{ at = [0, 0] }}\n{more}\n{text}\n"), 1).unwrap();
    let unit = id(&world, "battery");
    (world, unit)
}

#[test]
fn an_automatic_crew_sets_up_where_it_stays() {
    // Without a route it does so at once, and with one at its end.
    let (mut world, unit) = automatic("", "");
    run(&mut world, UP + 2.0, |_| {});
    assert!(world.get(unit).unwrap().is_set_up());
    let route = "[routes.way]\npoints = [[0, 300]]\nspeed = '15m/s'";
    let (mut world, unit) = automatic("orders = { route = 'way' }", route);
    run(&mut world, 15.0, |w| assert!(w.get(unit).unwrap().is_packed()));
    run(&mut world, 40.0, |_| {});
    let u = world.get(unit).unwrap();
    assert!(u.is_set_up() && (u.position.z + 300.0).abs() < 20.0, "{}", u.position);
}

#[test]
fn a_new_order_packs_the_vehicle_and_an_enemy_does_not() {
    let text = "[units.enemy]\nunit = 'test:strong_tank'\nside = 'red'\nstart = { at = [600, 600] }\n[routes.way]\npoints = [[0, 300]]\nspeed = '15m/s'\n[triggers.go]\nwhen = { time = '30s' }\ndo = [{ order = { unit = 'battery', orders = { route = 'way' } } }]";
    let (mut world, unit) = automatic("set_up = true", text);
    let place = world.get(unit).unwrap().position;
    let mut up = 0.0;
    run(&mut world, 29.0, |w| {
        show_all(w, "blue");
        assert!(w.get(unit).unwrap().is_set_up() && w.get(unit).unwrap().position.distance(place) < 0.1);
        up = w.time();
    });
    assert!(up > 28.0 && world.get(unit).unwrap().equipment[part(&world, unit, "rail")].count < 8, "it fights from where it stands");
    run(&mut world, 50.0, |w| show_all(w, "blue"));
    let u = world.get(unit).unwrap();
    assert!(u.position.distance(place) > 250.0 && u.is_set_up(), "{:.0} m", u.position.distance(place));
}

#[test]
fn a_vehicle_set_up_by_the_player_stays_after_the_player_has_left() {
    let text = "orders = { route = 'way' }\n[units.other]\nunit = 'test:tank'\nside = 'blue'\nplayable = true\nstart = { at = [100, 0] }\n[routes.way]\npoints = [[0, 800]]\nspeed = '15m/s'";
    for sets_up in [true, false] {
        let (mut world, unit) = alone("test:meadow", "test:unfolding", [0.0, 0.0], text);
        let other = id(&world, "other");
        order(&mut world, unit, Order::SetUp(sets_up));
        drive(&mut world, unit, REST, 1.0);
        order(&mut world, other, Order::Board);
        let place = world.get(unit).unwrap().position;
        run(&mut world, 30.0, |_| {});
        let u = world.get(unit).unwrap();
        assert_eq!((u.is_set_up(), u.position.distance(place) < 1.0), (sets_up, sets_up));
    }
}

#[test]
fn a_folded_launcher_leaves_the_target_to_others() {
    // The battery on the move comes first in the order of the units, and both know the target.
    let text = "[units.other]\nunit = 'test:battery'\nside = 'blue'\nstart = { at = [200, 0] }\n[routes.way]\npoints = [[0, 3000]]\nspeed = '15m/s'\n[units.enemy]\nunit = 'test:target'\nside = 'red'\nstart = { at = [0, 9000] }";
    let (mut world, unit) = automatic("orders = { route = 'way' }", text);
    let (other, enemy) = (id(&world, "other"), id(&world, "enemy"));
    put(&mut world, enemy, DVec3::new(0.0, 4000.0, -9000.0), DVec3::ZERO);
    let events = run(&mut world, 15.0, |w| show_all(w, "blue"));
    let launches = |from: UnitId| events.iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == from)).count();
    assert!(launches(unit) == 0 && launches(other) > 0);
}

#[test]
fn artillery_fires_only_after_it_has_set_up() {
    // The machine gun on the roof of the howitzers always works.
    for (kind, weapon, far, always) in [("std:howitzer", "gun", 3000.0, Some("roof_gun")), ("std:red_howitzer", "gun", 3000.0, Some("roof_gun")), ("std:red_rocket_launcher", "launcher", 6000.0, None)] {
        let (mut world, unit) = alone("test:meadow", kind, [0.0, 0.0], "");
        drive(&mut world, unit, REST, 1.0);
        assert_eq!(out(&world, unit, weapon), 0.0);
        assert!(always.is_none_or(|name| out(&world, unit, name) == 1.0));
        order(&mut world, unit, Order::Spot(Some(DVec2::new(0.0, -far - 500.0))));
        let events = order(&mut world, unit, Order::Launch(weapon.into()));
        assert!(events.iter().any(|e| matches!(e, Event::Refused { reason: Refusal::Folded, .. })), "{events:?}");
        // An automatic crew that is to bombard a zone sets up by itself.
        let text = format!("[units.battery]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = [0, 0] }}\norders = {{ bombard = 'woods' }}\n[zones.woods]\nat = [0, {far}]\nradius = '300m'");
        let mut world = try_world(armory(), "test:meadow", &text, 1).unwrap();
        let battery = id(&world, "battery");
        let mut raised = None;
        let events = run(&mut world, 60.0, |w| {
            if w.get(battery).unwrap().is_set_up() {
                raised.get_or_insert(w.time());
            }
        });
        let first = events.iter().find(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == battery)).expect("it does not fire").0;
        let raised = raised.unwrap();
        assert!((raised - 20.0).abs() < 2.0 && first > raised, "{kind}: set up after {raised:.1} s, fires after {first:.1} s");
    }
}

#[test]
fn missions_can_wait_for_a_vehicle_to_be_set_up() {
    let text = "[triggers.up]\nwhen = { set_up = 'battery' }\ndo = [{ message = { text = 'ready' } }]\n[triggers.down]\nwhen = { all = [{ done = 'up' }, { not = { set_up = 'battery' } }] }\ndo = [{ message = { text = 'gone' } }]";
    let told = |more: &str| {
        let (mut world, _) = automatic(more, text);
        let events = run(&mut world, UP + 2.0, |_| {});
        events.iter().filter(|(_, e)| matches!(e, Event::Message { .. })).map(|(t, _)| *t).collect::<Vec<_>>()
    };
    let (later, at_once) = (told(""), told("set_up = true"));
    assert!(later.len() == 1 && (later[0] - UP).abs() < 1.0 && at_once.len() == 1 && at_once[0] < 0.1, "{later:?} {at_once:?}");
}

#[test]
fn equal_orders_unfold_equally() {
    let trace = || {
        let (mut world, unit) = alone("test:meadow", "test:unfolding", [0.0, 0.0], "");
        drive(&mut world, unit, AHEAD, 3.0);
        order(&mut world, unit, Order::SetUp(true));
        (0..160).map(|_| {
            drive(&mut world, unit, AHEAD, 0.1);
            stages(&world, unit).map(f64::to_bits)
        }).collect::<Vec<_>>()
    };
    assert_eq!(trace(), trace());
}
