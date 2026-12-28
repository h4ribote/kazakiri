//! Units that others carry: into a hold, inside of it, and out again.

mod land;
mod support;

use kazakiri_data::Library;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Command, Drive, Event, Order, UnitId, World};
use land::*;
use support::*;

/// Vehicle of the carriers, without its name and its hold.
const CHASSIS: &str = r#"
class = "vehicle"
health = 100
model = "test:carrier"
signature = { front = "10m2", side = "20m2", rear = "10m2" }
[motion]
type = "vehicle"
length = "7m"
width = "3m"
height = "2.4m"
center = [0.0, 1.0, 3.5]
contacts = [[-1.2, 0.0, 0.8], [1.2, 0.0, 0.8], [-1.2, 0.0, 6.2], [1.2, 0.0, 6.2]]
max_speed = "18m/s"
reverse_speed = "6m/s"
response = "14s"
steering = { pivot = "40deg/s" }
climb = "30deg"
"#;

/// Position of a small crew with a launcher.
const POST: &str = r#"
name = "Post"
class = "vehicle"
health = 35
signature = { front = "1m2", side = "1m2", rear = "1m2" }
motion = { type = "fixed", body = ["4m", "1.2m", "4m"] }
carried = ["1.6m", "1.6m", "2m"]
[components.rail]
type = "launcher"
unit = "test:dart"
count = 4
"#;

/// Time in which the doors of the van open, and for one unit after that.
const DOORS: f64 = 3.0;
const PASS: f64 = 2.0;

fn depot() -> Library {
    let mut library = land_library();
    add_model(&mut library, "test:carrier", "file = 'none.glb'\nmounts.ramp = { at = [0.0, 0.5, 7.2], direction = [0.0, 0.0, 1.0] }");
    // The van carries two posts, the hauler two cars or one tank, and the barge swims.
    let van = "type = 'hold'\nmounts = ['ramp']\nlength = '5m'\nopening = ['1.7m', '1.7m']\ninterval = '2s'\nsetup = '3s'";
    let hauler = "type = 'hold'\nmounts = ['ramp']\nramp = '3m'\nlength = '14m'\nopening = ['4m', '3m']\ninterval = '4s'\nreach = '30m'";
    for (name, hold) in [("test:van", van), ("test:hauler", hauler)] {
        add_unit(&mut library, name, &format!("name = 'Carrier'\n{CHASSIS}\n[components.hold]\n{hold}"));
    }
    add_unit(&mut library, "test:post", POST);
    add_unit(&mut library, "test:boat", &format!("name = 'Boat'\n{}", CHASSIS.replace("climb", "swims = { speed = '3m/s', draft = '1m' }\nclimb").replace("width = \"3m\"", "width = \"2.8m\"")));
    library
}

fn placed(name: &str, kind: &str, at: [f64; 2], more: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = [{}, {}] }}\n{more}\n", at[0], at[1])
}

/// World with a carrier of the player, which looks to the north, and other units.
fn world_with(map: &str, carrier: &str, at: [f64; 2], others: &str) -> (World, UnitId) {
    let world = try_world(depot(), map, &format!("{}{others}", placed("player", carrier, at, "")), 1).unwrap();
    let carrier = id(&world, "player");
    (world, carrier)
}

const REST: Drive = Drive { throttle: 0.0, turn: 0.0, brake: true };
const AHEAD: Drive = Drive { throttle: 1.0, turn: 0.0, brake: false };

/// Gives an order in the first step and the controls of a human in all others, and returns what happened.
fn act(world: &mut World, carrier: UnitId, order: Option<Order>, drive: Drive, seconds: f64) -> Vec<Event> {
    let end = world.time() + seconds;
    let mut first = order;
    let mut events = vec![];
    while world.time() < end {
        let orders = [Some(Order::Drive(drive)), first.take()];
        world.step(&orders.into_iter().flatten().map(|order| Command { unit: carrier, order }).collect::<Vec<_>>());
        events.extend_from_slice(world.events());
    }
    events
}

fn refusals(events: &[Event]) -> Vec<Refusal> {
    events.iter().filter_map(|e| if let Event::Refused { reason, .. } = e { Some(*reason) } else { None }).collect()
}

fn doors(world: &World, carrier: UnitId) -> f64 {
    world.get(carrier).unwrap().input("hold.out").unwrap()
}

#[test]
fn a_carried_unit_keeps_its_state() {
    let (mut world, van) = world_with("test:meadow", "test:van", [0.0, 0.0], &placed("post", "test:post", [0.0, -12.0], ""));
    let post = id(&world, "post");
    let unit = world.get_mut(post).unwrap();
    (unit.health, unit.equipment[0].count) = (20.0, 3);
    let events = act(&mut world, van, Some(Order::Load(post)), REST, DOORS + PASS - 0.3);
    assert!(events.is_empty() && world.get(post).is_some() && doors(&world, van) == 1.0);
    let share = world.get(van).unwrap().transfer.unwrap().share();
    assert!((0.7..1.0).contains(&share), "{share}");
    let events = act(&mut world, van, None, REST, 0.6);
    assert!(matches!(events[..], [Event::Loaded { unit, by }] if (unit, by) == (post, van)), "{events:?}");
    assert!(world.get(post).is_none() && world.carried(post).is_some() && world.carrier_of(post).unwrap().id == van);
    // The doors close on the way.
    act(&mut world, van, None, AHEAD, 12.0);
    assert_eq!(doors(&world, van), 0.0);
    act(&mut world, van, None, REST, 6.0);
    let events = act(&mut world, van, Some(Order::Unload(None)), REST, DOORS + PASS + 0.3);
    assert!(matches!(events[..], [Event::Unloaded { unit, by }] if (unit, by) == (post, van)), "{events:?}");
    let (own, van) = (world.get(post).unwrap(), world.get(van).unwrap());
    assert_eq!((own.health, own.equipment[0].count, own.name.as_str()), (20.0, 3, "post"));
    // It stands behind the ramp on the ground and looks away from the carrier.
    let way = van.local(own.position);
    assert!(way.x.abs() < 0.1 && (5.7..7.0).contains(&way.z) && own.forward().distance(DVec3::Z) < 1e-6, "{way} {}", own.forward());
    assert!((own.position.y - world.terrain.ground(own.position.x, own.position.z)).abs() < 0.01 && van.position.z < -50.0);
    assert!(world.units().is_sorted_by_key(|u| u.id));
}

#[test]
fn what_cannot_be_carried_is_refused() {
    let others = [
        placed("a", "test:post", [0.0, -12.0], ""),
        placed("b", "test:post", [6.0, -12.0], ""),
        placed("c", "test:post", [-6.0, -12.0], ""),
        placed("far", "test:post", [0.0, -60.0], ""),
        placed("tank", "test:tank", [12.0, -12.0], ""),
        placed("foe", "test:post", [-12.0, -12.0], "").replace("side = 'blue'", "side = 'red'"),
    ];
    let (mut world, van) = world_with("test:meadow", "test:van", [0.0, 0.0], &others.concat());
    act(&mut world, van, None, REST, 0.2);
    let load = |w: &mut World, name: &str| {
        let unit = id(w, name);
        refusals(&act(w, van, Some(Order::Load(unit)), REST, DOORS + PASS + 0.3))
    };
    assert_eq!(refusals(&act(&mut world, van, Some(Order::Unload(None)), REST, 0.1)), [Refusal::Empty]);
    assert_eq!([load(&mut world, "tank"), load(&mut world, "foe"), load(&mut world, "far")], [[Refusal::NoRoom], [Refusal::Unknown], [Refusal::TooFar]]);
    assert!(load(&mut world, "a").is_empty() && load(&mut world, "b").is_empty());
    assert_eq!(load(&mut world, "c"), [Refusal::NoRoom], "both places are taken");
    // While one unit passes, there is no way for another one.
    act(&mut world, van, Some(Order::Unload(None)), REST, 0.5);
    assert_eq!(refusals(&act(&mut world, van, Some(Order::Unload(None)), REST, 0.1)), [Refusal::NotReady]);
    // A broken hold keeps what it has.
    act(&mut world, van, None, REST, DOORS + PASS);
    let hold = part(&world, van, "hold");
    world.get_mut(van).unwrap().equipment[hold].working = false;
    assert_eq!(refusals(&act(&mut world, van, Some(Order::Unload(None)), REST, 0.1)), [Refusal::Broken]);
    let tank = id(&world, "tank");
    assert_eq!(world.can_load(tank, van), Err(Refusal::Unknown), "a tank carries nothing");
}

#[test]
fn a_unit_takes_part_in_one_loading_at_a_time() {
    let others = [placed("van", "test:van", [0.0, -20.0], ""), placed("post", "test:post", [0.0, -34.0], "")].concat();
    // The van stands behind the hauler, and the post behind the van.
    let begin = |first: &str, second: &str| {
        let (mut world, hauler) = world_with("test:meadow", "test:hauler", [0.0, 0.0], &others);
        let [van, post] = ["van", "post"].map(|n| id(&world, n));
        let order = |by: &str| if by == "van" { (van, Order::Load(post)) } else { (hauler, Order::Load(van)) };
        let mut refused = vec![];
        for (unit, order) in [first, second].map(order) {
            refused = refusals(&act(&mut world, unit, Some(order), REST, 0.5));
        }
        let events = act(&mut world, hauler, None, REST, 8.0);
        let loaded: Vec<UnitId> = events.iter().filter_map(|e| if let Event::Loaded { unit, .. } = e { Some(*unit) } else { None }).collect();
        (refused, loaded, van, post)
    };
    let (refused, loaded, _, post) = begin("van", "player");
    assert_eq!((refused, loaded), (vec![Refusal::NotReady], vec![post]), "a carrier that loads stays outside");
    let (refused, loaded, van, _) = begin("player", "van");
    assert_eq!((refused, loaded), (vec![Refusal::NotReady], vec![van]), "a carrier that gets in loads nothing");

    // Without humans it is the same, whichever unit comes first in the mission.
    let hauler = placed("hauler", "test:hauler", [0.0, 0.0], "");
    let van = placed("van", "test:van", [0.0, -20.0], "orders = { board = 'hauler' }");
    let post = placed("post", "test:post", [0.0, -34.0], "orders = { board = 'van' }");
    for list in [[&hauler, &van, &post], [&van, &hauler, &post], [&post, &van, &hauler]] {
        let (mut world, _) = world_with("test:meadow", "test:tank", [800.0, 0.0], &list.map(String::as_str).concat());
        run(&mut world, 30.0, |w| {
            let inside = w.units().iter().map(|u| u.cargo.len()).sum::<usize>();
            assert_eq!(w.units().len() + inside, 4);
        });
        assert_eq!(world.units().len(), 3, "one of them has got in");
    }
}

#[test]
fn a_unit_that_gets_over_is_not_set_down() {
    let text = "[units.load]\nunit = 'test:car'\nside = 'blue'\nstart = { aboard = 'ship' }\n[units.ship]\nunit = 'test:hauler'\nside = 'blue'\nstart = { at = [0, -20], heading = '180deg' }";
    let (mut world, craft) = world_with("test:meadow", "test:hauler", [0.0, 0.0], text);
    let (ship, load) = (id(&world, "ship"), world.find("ship").unwrap().cargo[0].unit.id);
    act(&mut world, craft, Some(Order::Load(load)), REST, 1.0);
    assert_eq!(world.can_unload(ship, None), Err(Refusal::NotReady));
    assert_eq!(refusals(&act(&mut world, ship, Some(Order::Unload(Some(load))), REST, 1.0)), [Refusal::NotReady]);
    act(&mut world, craft, None, REST, 20.0);
    assert_eq!(world.carrier_of(load).unwrap().id, craft);
}

#[test]
fn an_order_to_board_the_own_carrier_is_fulfilled() {
    let text = [
        placed("hauler", "test:hauler", [0.0, 0.0], ""),
        "[units.car]\nunit = 'test:car'\nside = 'blue'\nstart = { aboard = 'hauler' }\n[routes.east]\npoints = [[400, 600]]\nspeed = '15m/s'\n".into(),
        "[triggers.go]\nwhen = { time = '2s' }\ndo = [{ order = { unit = 'car', orders = { board = 'hauler', route = 'east' } } }, { order = { unit = 'hauler', orders = { unload = true } } }]\n".into(),
    ];
    let (mut world, _) = world_with("test:meadow", "test:tank", [800.0, 0.0], &text.concat());
    let events = run(&mut world, 90.0, |_| {});
    let passed: Vec<bool> = events.iter().filter_map(|(_, e)| match e {
        Event::Loaded { .. } => Some(true),
        Event::Unloaded { .. } => Some(false),
        _ => None,
    }).collect();
    assert_eq!(passed, [false], "it gets out once and does not come back");
    let at = world.find("car").unwrap().position;
    assert!(at.distance(DVec3::new(400.0, at.y, -600.0)) < 25.0, "{at}");
}

#[test]
fn driving_off_ends_the_loading() {
    let (mut world, van) = world_with("test:meadow", "test:van", [0.0, 0.0], &placed("post", "test:post", [0.0, -12.0], ""));
    let post = id(&world, "post");
    act(&mut world, van, Some(Order::Load(post)), REST, DOORS + 0.5);
    let events = act(&mut world, van, None, AHEAD, 1.5);
    assert_eq!(refusals(&events), [Refusal::Moving]);
    assert!(world.get(post).is_some() && world.get(van).unwrap().transfer.is_none());
    assert_eq!(refusals(&act(&mut world, van, Some(Order::Load(post)), AHEAD, 0.1)), [Refusal::Moving]);
}

#[test]
fn only_firm_and_free_ground_is_an_exit() {
    // The hauler stands on the beach with its ramp toward the sea in the south.
    let inside = |kind: &str| format!("[units.load]\nunit = '{kind}'\nside = 'blue'\nstart = {{ aboard = 'player' }}\n");
    let unload = |map: &str, at: [f64; 2], others: &str| {
        let (mut world, hauler) = world_with(map, "test:hauler", at, others);
        act(&mut world, hauler, None, REST, 1.0);
        let events = act(&mut world, hauler, Some(Order::Unload(None)), REST, 5.0);
        (refusals(&events), world.find("load").map(|u| u.position))
    };
    let (sea, land) = ([0.0, -650.0], [0.0, 0.0]);
    assert_eq!(unload("test:coast", sea, &inside("test:tank")), (vec![Refusal::NoExit], None));
    let (refused, place) = unload("test:coast", sea, &inside("test:boat"));
    assert!(refused.is_empty() && place.unwrap().z > 655.0, "a vehicle that swims leaves into the water");
    // A wall of posts leaves no room until the reach of the hold ends, and a single one is passed.
    let post = |i: usize, north: f64| placed(&format!("p{i}"), "test:post", [0.0, north], "");
    let wall: String = (0..5).map(|i| post(i, -11.0 - 7.0 * i as f64)).collect();
    assert_eq!(unload("test:meadow", land, &(inside("test:tank") + &wall)).0, [Refusal::NoExit]);
    let (refused, place) = unload("test:meadow", land, &(inside("test:tank") + &post(0, -11.0)));
    assert!(refused.is_empty() && place.unwrap().z > 16.0, "{place:?}");
}

#[test]
fn cargo_is_lost_with_its_carrier() {
    let text = "[units.load]\nunit = 'test:post'\nside = 'red'\nstart = { aboard = 'van' }\n[units.van]\nunit = 'test:van'\nside = 'red'\nstart = { at = [0, 300] }\n[triggers.gone]\nwhen = { destroyed = ['load'] }\ndo = [{ message = { text = 'gone' } }]\n[triggers.none]\nwhen = { side_destroyed = 'red' }\ndo = [{ message = { text = 'none' } }]\n[triggers.near]\nwhen = { inside = { unit = 'load', zone = 'yard' } }\ndo = [{ message = { text = 'near' } }]\n[zones.yard]\nat = [0, 300]\nradius = '20m'";
    let (mut world, _) = world_with("test:meadow", "test:tank", [0.0, 0.0], text);
    let van = id(&world, "van");
    let load = world.get(van).unwrap().cargo[0].unit.id;
    let messages = |events: &[(f64, Event)]| events.iter().filter_map(|(_, e)| if let Event::Message { text, .. } = e { Some(text.get("en").to_string()) } else { None }).collect::<Vec<_>>();
    // A carried unit is where its carrier is, and not lost.
    assert_eq!(messages(&run(&mut world, 1.0, |_| {})), ["near"]);
    let place = world.get(van).unwrap().position;
    world.release(&"test:charge".into(), van, place + DVec3::Y * 4.0, DVec3::NEG_Y * 60.0, None).unwrap();
    let events = run(&mut world, 1.0, |_| {});
    let lost: Vec<UnitId> = events.iter().filter_map(|(_, e)| if let Event::Destroyed { unit, .. } = e { Some(*unit) } else { None }).collect();
    assert_eq!((lost, messages(&events)), (vec![van, load], vec!["gone".into(), "none".into()]));
    assert!(world.carried(load).is_none());
}

#[test]
fn carriers_wait_for_those_who_board_and_unload_at_the_end() {
    // Two cars get in, ride to the north, and drive on along their own route.
    let text = [
        placed("hauler", "test:hauler", [0.0, 0.0], "orders = { route = 'north', unload = true }"),
        placed("a", "test:car", [60.0, -80.0], "orders = { board = 'hauler', route = 'east' }"),
        placed("b", "test:car", [-40.0, -120.0], "orders = { board = 'hauler', route = 'east' }"),
        "[routes.north]\npoints = [[0, 600]]\nspeed = '15m/s'\n[routes.east]\npoints = [[400, 600]]\nspeed = '15m/s'\n".to_string(),
    ];
    let (mut world, _) = world_with("test:meadow", "test:tank", [800.0, 0.0], &text.concat());
    let [hauler, a, b] = ["hauler", "a", "b"].map(|n| id(&world, n));
    let events = run(&mut world, 200.0, |w| {
        let north = -w.get(hauler).unwrap().position.z;
        assert!(north < 5.0 || w.get(hauler).unwrap().cargo.len() == 2 || north > 560.0, "it leaves with {} at {north:.0} m", w.get(hauler).unwrap().cargo.len());
    });
    let order: Vec<(bool, UnitId, f64)> = events.iter().filter_map(|(t, e)| match e {
        Event::Loaded { unit, .. } => Some((true, *unit, *t)),
        Event::Unloaded { unit, .. } => Some((false, *unit, *t)),
        _ => None,
    }).collect();
    println!("{order:?}");
    assert!(order.len() == 4 && order[0].0 && order[1].0 && !order[2].0 && !order[3].0 && order[2].1 == order[0].1, "who comes in first leaves first");
    for car in [a, b] {
        let at = world.get(car).unwrap().position;
        assert!(at.distance(DVec3::new(400.0, at.y, -600.0)) < 25.0, "{at}");
    }
}

#[test]
fn carriers_beside_each_other_hand_units_over() {
    // The craft backs up to the ramp of the ship, which here is a hauler as well.
    let text = "[units.load]\nunit = 'test:car'\nside = 'blue'\nstart = { aboard = 'ship' }\n[units.ship]\nunit = 'test:hauler'\nside = 'blue'\nstart = { at = [0, -20], heading = '180deg' }\n[units.far]\nunit = 'test:hauler'\nside = 'blue'\nstart = { at = [100, -20], heading = '180deg' }";
    let (mut world, craft) = world_with("test:meadow", "test:hauler", [0.0, 0.0], text);
    let (ship, load) = (id(&world, "ship"), world.find("ship").unwrap().cargo[0].unit.id);
    assert_eq!(world.can_load(id(&world, "far"), load), Err(Refusal::TooFar));
    let events = act(&mut world, craft, Some(Order::Load(load)), REST, 19.5);
    assert!(events.is_empty() && world.carrier_of(load).unwrap().id == ship, "{events:?}");
    act(&mut world, craft, None, REST, 1.0);
    assert!(world.carrier_of(load).unwrap().id == craft && world.get(ship).unwrap().cargo.is_empty());

    // Without a human the unit gets over by its order.
    let text = text.replace("start = { aboard = 'ship' }", "start = { aboard = 'ship' }\norders = { board = 'craft' }") + "\n[units.craft]\nunit = 'test:hauler'\nside = 'blue'\nstart = { at = [0, 0] }";
    let (mut world, _) = world_with("test:meadow", "test:tank", [800.0, 0.0], &text);
    let (craft, ship) = (id(&world, "craft"), id(&world, "ship"));
    run(&mut world, 23.0, |_| {});
    assert!(world.get(craft).unwrap().cargo.len() == 1 && world.get(ship).unwrap().cargo.is_empty());
}

#[test]
fn helicopters_load_close_to_the_ground() {
    let text = format!("{}{}[units.lifter]\nunit = 'std:red_helicopter'\nside = 'blue'\nstart = {{ at = [0, 0], altitude = '100m' }}\n", placed("player", "test:tank", [90.0, 0.0], ""), placed("post", "test:post", [-12.0, 0.0], ""));
    let mut world = try_world(depot(), "test:meadow", &text, 1).unwrap();
    let (lifter, post) = (id(&world, "lifter"), id(&world, "post"));
    let on_wheels = world.terrain.ground(0.0, 0.0) + world.get(lifter).unwrap().kind.center.y;
    let mut at_height = |height: f64, speed: f64| {
        put(&mut world, lifter, DVec3::Y * (on_wheels + height), DVec3::X * speed);
        world.can_load(lifter, post)
    };
    assert!(at_height(1.5, 0.0).is_ok());
    assert_eq!([at_height(1.5, 3.0), at_height(8.0, 0.0)], [Err(Refusal::Moving), Err(Refusal::TooHigh)]);
}

#[test]
fn automatic_helicopters_wait_for_a_team_and_set_it_down_where_they_land() {
    let text = [
        "[units.lifter]\nunit = 'std:red_helicopter'\nside = 'blue'\nstart = { at = [0, 0] }\norders = { route = 'over', unload = true }\n".to_string(),
        placed("team", "std:red_team_lance", [-100.0, 0.0], "orders = { board = 'lifter' }"),
        "[units.watchers]\nunit = 'std:red_team_watch'\nside = 'blue'\nstart = { aboard = 'lifter' }\n[routes.over]\npoints = [[0, 1500]]\nspeed = '50m/s'\n".to_string(),
    ];
    let (mut world, _) = world_with("test:meadow", "test:tank", [800.0, 0.0], &text.concat());
    let (lifter, team) = (id(&world, "lifter"), id(&world, "team"));
    run(&mut world, 60.0, |_| {});
    assert!(world.get(lifter).unwrap().grounded(), "it waits for the team, which is still too far away");
    let place = world.get(team).unwrap().position;
    put(&mut world, team, place + DVec3::X * 86.0, DVec3::ZERO);
    let mut left_with = None;
    let events = run(&mut world, 200.0, |w| {
        let unit = w.get(lifter).unwrap();
        if unit.flies() && left_with.is_none() {
            left_with = Some(unit.cargo.len());
        }
    });
    let order: Vec<(bool, UnitId)> = events.iter().filter_map(|(_, e)| match e {
        Event::Loaded { unit, .. } if *unit == team => Some((true, *unit)),
        Event::Unloaded { unit, .. } => Some((false, *unit)),
        _ => None,
    }).collect();
    assert_eq!(left_with, Some(2), "it does not leave without the team");
    assert!(order.len() == 3 && order[0].0 && !order[1].0 && order[2] == (false, team), "{order:?}");
    for name in ["team", "watchers"] {
        let at = world.find(name).unwrap().position;
        assert!(at.distance(DVec3::new(0.0, at.y, -1500.0)) < 60.0 && (at.y - world.terrain.ground(at.x, at.z)).abs() < 0.1, "{name} at {at}");
    }
}

#[test]
fn the_player_goes_along() {
    let hauler = |more: &str| placed("hauler", "test:hauler", [0.0, 12.0], more);
    let (mut world, car) = world_with("test:meadow", "test:car", [0.0, 0.0], &hauler("playable = true"));
    let hauler_id = id(&world, "hauler");
    act(&mut world, hauler_id, Some(Order::Load(car)), REST, 4.3);
    assert!(world.player() == hauler_id && world.carried(car).is_some() && world.get(hauler_id).unwrap().manned);
    assert!(world.mission().outcome.is_none() && world.seats() == [hauler_id]);
    // Its seat is free again as soon as it is outside.
    act(&mut world, hauler_id, Some(Order::Unload(Some(car))), REST, 4.3);
    assert_eq!(world.seats().len(), 2);
    // A carrier that the player cannot take over does not take the player either.
    let (world, car) = world_with("test:meadow", "test:car", [0.0, 0.0], &hauler(""));
    assert_eq!(world.can_load(id(&world, "hauler"), car), Err(Refusal::Unknown));
}

/// Names of the units in the world, each with those inside of it, in the order of the names.
fn roster(world: &World) -> Vec<(String, Vec<String>)> {
    let mut all: Vec<_> = world.units().iter().map(|u| (u.name.clone(), u.cargo.iter().map(|c| c.unit.name.clone()).collect())).collect();
    all.sort();
    all
}

fn listed(all: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    all.iter().map(|(name, inside)| (name.to_string(), inside.iter().map(|n| n.to_string()).collect())).collect()
}

#[test]
fn units_go_back_to_their_start_from_wherever_they_are() {
    let again = |list: &str| format!("[triggers.again]\nwhen = {{ time = '20s' }}\ndo = [{{ restart = [{list}] }}]\n");
    // The load starts inside of the van, and the guest gets in.
    let units = [
        "[units.load]\nunit = 'test:post'\nside = 'blue'\nstart = { aboard = 'van' }\n".to_string(),
        placed("van", "test:van", [0.0, 0.0], ""),
        placed("guest", "test:post", [0.0, -14.0], "orders = { board = 'van' }"),
    ];
    let full: &[(&str, &[&str])] = &[("player", &[]), ("van", &["load", "guest"])];
    let outside: &[(&str, &[&str])] = &[("guest", &[]), ("player", &[]), ("van", &["load"])];
    for (list, after) in [("'load'", full), ("'load', 'van'", full), ("'van', 'load'", full), ("'guest', 'load', 'van'", outside), ("'guest'", outside)] {
        let (mut world, _) = world_with("test:meadow", "test:tank", [800.0, 0.0], &(units.concat() + &again(list)));
        run(&mut world, 19.0, |_| {});
        assert_eq!(roster(&world), listed(full));
        let van = world.find("van").unwrap().id;
        world.get_mut(van).unwrap().cargo.iter_mut().for_each(|c| c.unit.health = 5.0);
        let old: Vec<UnitId> = world.get(van).unwrap().cargo.iter().map(|c| c.unit.id).chain([van]).collect();
        let events = run(&mut world, 1.1, |_| {});
        let mut found = roster(&world);
        found.iter_mut().for_each(|(_, inside)| inside.sort_by_key(|name| name != "load"));
        assert_eq!(found, listed(after), "{list}");
        // All of them are new, and nothing else is.
        let units: Vec<_> = world.units().iter().flat_map(|u| u.cargo.iter().map(|c| &c.unit).chain([u])).filter(|u| u.name != "player").collect();
        for unit in units {
            let is_new = list.contains(&format!("'{}'", unit.name));
            assert_eq!((is_new, unit.health > 5.0), (!old.contains(&unit.id), is_new || unit.id == van), "{} after {list}", unit.name);
        }
        assert_eq!(events.iter().filter(|(_, e)| matches!(e, Event::Gone { .. })).count(), list.split(',').count());
    }
}

#[test]
fn a_carrier_that_goes_back_into_another_one_hands_over_what_it_has() {
    let text = [
        placed("hauler", "test:hauler", [0.0, 0.0], ""),
        "[units.van]\nunit = 'test:van'\nside = 'blue'\nstart = { aboard = 'hauler' }\n".into(),
        placed("guest", "test:post", [12.0, -12.0], "orders = { board = 'van' }"),
        "[triggers.out]\nwhen = 'start'\ndo = [{ order = { unit = 'hauler', orders = { unload = true } } }]\n[triggers.back]\nwhen = { carried = 'guest' }\ndelay = '1s'\ndo = [{ restart = ['van'] }]\n".into(),
    ];
    let (mut world, _) = world_with("test:meadow", "test:tank", [800.0, 0.0], &text.concat());
    let mut gone = false;
    run(&mut world, 90.0, |w| {
        gone |= w.events().iter().any(|e| matches!(e, Event::Gone { .. }));
        if gone {
            let inside = w.units().iter().map(|u| u.cargo.iter().map(|c| 1 + c.unit.cargo.len()).sum::<usize>()).sum::<usize>();
            assert!(w.units().len() + inside == 4 && w.units().iter().all(|u| u.cargo.iter().all(|c| c.unit.cargo.is_empty())));
        }
    });
    assert!(gone, "{:?}", roster(&world));
}

#[test]
fn a_restart_gives_the_player_the_carrier_of_a_unit_that_starts_inside() {
    let text = [placed("hauler", "test:hauler", [0.0, 0.0], "playable = true"), "[units.spare]\nunit = 'test:car'\nside = 'blue'\nplayable = true\nstart = { aboard = 'hauler' }\n[triggers.again]\nwhen = { manned = 'spare' }\ndelay = '1s'\ndo = [{ restart = ['spare', 'hauler'] }]\n".into()];
    let (mut world, own) = world_with("test:meadow", "test:car", [40.0, 0.0], &text.concat());
    let hauler = id(&world, "hauler");
    act(&mut world, own, None, REST, 0.1);
    act(&mut world, hauler, Some(Order::Board), REST, 0.1);
    act(&mut world, hauler, Some(Order::Unload(None)), REST, 5.0);
    let spare = id(&world, "spare");
    act(&mut world, spare, Some(Order::Board), REST, 0.5);
    assert_eq!(world.player(), spare);
    act(&mut world, spare, None, REST, 1.0);
    let new = world.find("hauler").unwrap();
    assert!(new.id != hauler && world.player() == new.id && new.manned && new.cargo.len() == 1 && world.find("spare").is_none());
}

#[test]
fn a_team_starts_inside_of_a_helicopter_on_a_deck() {
    // The mission names the team first.
    let text = "[units.team]\nunit = 'std:red_team_lance'\nside = 'blue'\nstart = { aboard = 'lifter' }\n[units.lifter]\nunit = 'std:red_helicopter'\nside = 'blue'\nstart = { deck = { ship = 'player', place = 'pad_1' } }\n";
    let (world, _) = world_with("test:coast", "std:carrier", [0.0, -3000.0], text);
    assert_eq!(world.find("lifter").unwrap().cargo.len(), 1);
}

#[test]
fn a_mission_goes_on_while_the_last_seat_is_carried() {
    let text = [placed("hauler", "test:hauler", [0.0, 12.0], ""), "[units.spare]\nunit = 'test:car'\nside = 'blue'\nplayable = true\nstart = { aboard = 'hauler' }\n".into()];
    let (mut world, own) = world_with("test:meadow", "test:car", [40.0, 0.0], &text.concat());
    let place = world.get(own).unwrap().position;
    world.release(&"test:charge".into(), own, place + DVec3::Y * 4.0, DVec3::NEG_Y * 60.0, None).unwrap();
    run(&mut world, 1.0, |_| {});
    assert!(!world.get(own).unwrap().alive() && world.mission().outcome.is_none());
    let hauler = id(&world, "hauler");
    let place = world.get(hauler).unwrap().position;
    world.release(&"test:charge".into(), hauler, place + DVec3::Y * 4.0, DVec3::NEG_Y * 60.0, None).unwrap();
    run(&mut world, 1.0, |_| {});
    assert_eq!(world.mission().outcome, Some(false));
}

#[test]
fn a_side_holds_a_zone_with_vehicles_alone() {
    let text = "[units.load]\nunit = 'test:post'\nside = 'blue'\nstart = { aboard = 'player' }\n[units.foe]\nunit = 'test:tank'\nside = 'red'\nstart = { at = [0, 320] }\n[zones.hill]\nat = [0, 300]\nradius = '50m'\n[triggers.taken]\nwhen = { held = { zone = 'hill', side = 'blue' } }\nrepeat = true\ndo = [{ message = { text = 'taken' } }]\n[triggers.theirs]\nwhen = { held = { zone = 'hill', side = 'red' } }\ndo = [{ message = { text = 'theirs' } }]";
    let (mut world, van) = world_with("test:meadow", "test:van", [0.0, 0.0], text);
    let told = |events: Vec<(f64, Event)>| events.into_iter().filter_map(|(_, e)| if let Event::Message { text, .. } = e { Some(text.get("en").to_string()) } else { None }).collect::<Vec<_>>();
    assert_eq!(told(run(&mut world, 0.5, |_| {})), ["theirs"]);
    // Both sides inside: nobody holds it.
    put(&mut world, van, DVec3::new(20.0, 51.0, -290.0), DVec3::ZERO);
    assert!(told(run(&mut world, 0.5, |_| {})).is_empty());
    let foe = id(&world, "foe");
    put(&mut world, foe, DVec3::new(0.0, 51.0, -500.0), DVec3::ZERO);
    assert_eq!(told(run(&mut world, 0.5, |_| {})), ["taken"]);
    // Whoever leaves with everything on board gives it up, although one unit was inside of another.
    put(&mut world, van, DVec3::new(0.0, 51.0, 0.0), DVec3::ZERO);
    run(&mut world, 0.5, |_| {});
    put(&mut world, van, DVec3::new(20.0, 51.0, -290.0), DVec3::ZERO);
    assert_eq!(told(run(&mut world, 0.5, |_| {})), ["taken"]);
}

#[test]
fn the_carriers_of_the_pack_bring_teams_into_a_fight() {
    // Each carrier drives two teams within range of a tank, and leaves them there.
    for (carrier, hunters, watchers) in [("std:apc", "std:team_lance", "std:team_watch"), ("std:red_apc", "std:red_team_lance", "std:red_team_watch")] {
        let inside = |name: &str, unit: &str| format!("[units.{name}]\nunit = '{unit}'\nside = 'blue'\nstart = {{ aboard = 'carrier' }}\n");
        let text = [
            placed("carrier", carrier, [0.0, 0.0], "orders = { route = 'way', unload = true, hold_fire = true }"),
            inside("hunters", hunters),
            inside("watchers", watchers),
            "[units.foe]\nunit = 'test:tank'\nside = 'red'\nstart = { at = [0, 2200] }\n[routes.way]\npoints = [[0, 300]]\nspeed = '12m/s'\n".to_string(),
        ];
        let (mut world, _) = world_with("test:meadow", "test:tank", [900.0, -900.0], &text.concat());
        let foe = id(&world, "foe");
        let events = run(&mut world, 150.0, |_| {});
        let first = events.iter().position(|(_, e)| matches!(e, Event::Launched { .. })).expect("nobody fires");
        let out = events[..first].iter().filter(|(_, e)| matches!(e, Event::Unloaded { .. })).count();
        assert!(out >= 1 && events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit, .. } if *unit == foe)), "{carrier}: {out} teams were outside");
        let [hunters, watchers] = ["hunters", "watchers"].map(|n| world.find(n).unwrap());
        assert!(hunters.equipment[hunters.kind.component("lance").unwrap()].count < 5 && watchers.position.distance(hunters.position) > 4.0);
    }
}

#[test]
fn anti_aircraft_teams_fire_from_where_a_carrier_leaves_them() {
    for (carrier, team) in [("std:apc", "std:team_kite"), ("std:red_apc", "std:red_team_kite")] {
        let text = |height: f64| {
            [
                placed("carrier", carrier, [0.0, 0.0], "orders = { route = 'way', unload = true, hold_fire = true }"),
                format!("[units.team]\nunit = '{team}'\nside = 'blue'\nstart = {{ aboard = 'carrier' }}\n"),
                format!("[units.foe]\nunit = 'std:target_drone'\nside = 'red'\nstart = {{ at = [0, 3000], altitude = '{height}m', heading = '90deg', speed = '45m/s' }}\norders = {{ route = 'sky' }}\n[routes.sky]\npoints = [[900, 3000], [900, 1700], [-900, 1700], [-900, 3000]]\nrepeat = true\nspeed = '45m/s'\naltitude = '{height}m'\n[routes.way]\npoints = [[0, 300]]\nspeed = '12m/s'\n"),
            ]
            .concat()
        };
        let fight = |height: f64| {
            let (mut world, _) = world_with("test:meadow", "test:tank", [900.0, -900.0], &text(height));
            let foe = id(&world, "foe");
            let events = run(&mut world, 200.0, |_| {});
            let at = |what: &dyn Fn(&Event) -> bool| events.iter().position(|(_, e)| what(e));
            let steps = (at(&|e| matches!(e, Event::Unloaded { .. })), at(&|e| matches!(e, Event::Launched { .. })), at(&|e| matches!(e, Event::Destroyed { unit, .. } if *unit == foe)));
            (steps, world.find("team").unwrap().equipment.iter().map(|e| e.count).max().unwrap())
        };
        let ((out, fired, hit), left) = fight(700.0);
        assert!(out.is_some() && out < fired && fired < hit, "{team}: out at {out:?}, fires at {fired:?}, hits at {hit:?}");
        assert!(left > 0, "{team} does not waste its missiles");
        let ((out, fired, _), _) = fight(7000.0);
        assert!(out.is_some() && fired.is_none(), "{team} lets go what flies too high");
    }
}

#[test]
fn units_wait_for_their_carrier_to_appear() {
    let text = "[units.van]\nunit = 'test:van'\nside = 'blue'\nwaits = true\nstart = { at = [0, 300] }\n[units.first]\nunit = 'test:post'\nside = 'blue'\nwaits = true\nstart = { aboard = 'van' }\n[units.late]\nunit = 'test:post'\nside = 'blue'\nwaits = true\nstart = { aboard = 'van' }\n[triggers.go]\nwhen = { time = '1s' }\ndo = [{ spawn = ['first', 'van'] }]\n[triggers.more]\nwhen = { time = '3s' }\ndo = [{ spawn = ['late'] }]";
    let (mut world, _) = world_with("test:meadow", "test:tank", [0.0, 0.0], text);
    run(&mut world, 1.5, |_| {});
    assert_eq!(world.find("van").unwrap().cargo.len(), 1);
    let (van, place) = (id(&world, "van"), world.find("van").unwrap().position);
    world.release(&"test:charge".into(), van, place + DVec3::Y * 4.0, DVec3::NEG_Y * 60.0, None).unwrap();
    run(&mut world, 2.0, |_| {});
    assert!(world.find("late").is_none() && world.units().iter().all(|u| u.cargo.is_empty()), "nothing appears inside of a wreck");
}

#[test]
fn equal_orders_carry_equally() {
    let trace = || {
        let text = [placed("hauler", "test:hauler", [0.0, 0.0], "orders = { route = 'north', unload = true }"), placed("a", "test:car", [60.0, -80.0], "orders = { board = 'hauler' }"), "[routes.north]\npoints = [[0, 200]]\nspeed = '15m/s'\n".into()];
        let (mut world, _) = world_with("test:meadow", "test:tank", [800.0, 0.0], &text.concat());
        let events = run(&mut world, 90.0, |_| {});
        let car = world.find("a").unwrap().position.to_array().map(f64::to_bits);
        (events.iter().filter(|(_, e)| matches!(e, Event::Loaded { .. } | Event::Unloaded { .. })).map(|(t, _)| t.to_bits()).collect::<Vec<_>>(), car)
    };
    let first = trace();
    assert!(first.0.len() == 2 && first == trace());
}
