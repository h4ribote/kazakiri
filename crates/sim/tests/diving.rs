//! Submarines: depth and its stages, the ground, masts, what others see of them, and collisions above and below other ships.

mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::ship::{Dive, ShipState, Stage};
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Drive, Event, Kinds, Order, UnitId, World, places};
use kazakiri_terrain::Terrain;
use support::*;

const DRAFT: f64 = 8.0;
const PERISCOPE: f64 = 10.0;
const TOP: f64 = 7.0;

/// Boat of 80 m with round numbers. Its watch sits on the bridge, its periscope and its radio on masts of 13 and 12 m, and its missiles in the deck.
const BOAT: &str = r#"
name = "Boat"
class = "submarine"
model = "test:boat"
health = 200
signature = { front = "100m2", side = "1000m2", rear = "100m2" }
[motion]
type = "ship"
length = "80m"
beam = "10m"
draft = "8m"
center = [0, -3, 40]
max_speed = "15kt"
response = "40s"
turning_radius = "300m"
[motion.dive]
periscope = "10m"
limit = "300m"
rate = "1.5m/s"
max_speed = "30kt"
top = "7m"
[components.watch]
type = "optic"
mount = "bridge"
range = "2km"
detects = ["ship"]
[components.periscope]
type = "optic"
mount = "lens"
range = "2km"
setup = "4s"
detects = ["ship"]
[components.link]
type = "datalink"
mount = "antenna"
net = "sea"
range = "50km"
setup = "4s"
[components.tubes]
type = "launcher"
unit = "test:dart"
mounts = ["tube"]
count = 4
against = ["ship"]
range = ["100m", "20km"]
"#;

const BOAT_MODEL: &str = "file = 'boat.glb'\n[mounts]\nbridge = { at = [0, 7, 30] }\nlens = { at = [0, 13, 30] }\nantenna = { at = [0, 12, 32] }\ntube = { at = [0, 1, 20], direction = [0, 1, 0] }\n";

/// Ship with a radar and a lookout that see submarines, a gun and missiles against them, and the net of the boat.
const HUNTER: &str = r#"
name = "Hunter"
class = "ship"
health = 400
signature = { front = "500m2", side = "3000m2", rear = "500m2" }
motion = { type = "ship", length = "120m", beam = "14m", draft = "5m", center = [0, 4, 60], max_speed = "30kt", response = "60s", turning_radius = "450m" }
[components.eyes]
type = "optic"
range = "2km"
detects = ["submarine"]
[components.radar]
type = "radar"
band = "X"
range = "12km"
period = "1s"
detects = ["submarine"]
[components.link]
type = "datalink"
net = "sea"
range = "50km"
[components.gun]
type = "gun"
range = "4km"
rate = 5
rounds = 1000
speed = "900m/s"
lifetime = "8s"
damage = 5
spread = "0.2deg"
turret = { rate = "60deg/s" }
[components.tubes]
type = "launcher"
unit = "test:dart"
count = 8
against = ["submarine"]
range = ["100m", "20km"]
[components.control]
type = "fire_control"
weapons = ["gun", "tubes"]
engages = ["submarine"]
reaction = "1s"
"#;

fn boat(name: &str, side: &str, start: &str, orders: &str) -> String {
    format!("[units.{name}]\nunit = 'test:boat'\nside = '{side}'\nstart = {{ {start} }}\norders = {{ {orders} }}\n")
}

fn hunter(name: &str, side: &str, start: &str, orders: &str) -> String {
    boat(name, side, start, orders).replace("test:boat", "test:hunter")
}

/// The library with the boat and the hunter.
fn boats() -> Library {
    let mut library = library();
    add_model(&mut library, "test:boat", BOAT_MODEL);
    add_unit(&mut library, "test:boat", BOAT);
    add_unit(&mut library, "test:hunter", HUNTER);
    library
}

fn on_map(map: &str, text: &str) -> Result<World, String> {
    let mut library = boats();
    add_map(&mut library, "test:map", map);
    try_world(library, "test:map", text, 1)
}

/// World on water with an even depth in metres.
fn sea(depth: f64, text: &str) -> World {
    on_map(&format!("name = 'Sea'\nsize = '40km'\ndepth = '{depth}m'"), text).unwrap()
}

fn state(w: &World, id: UnitId) -> &ShipState {
    let MotionState::Ship(s) = &w.get(id).unwrap().motion else { panic!("not a ship") };
    s
}

fn dive(w: &World, id: UnitId) -> &Dive {
    state(w, id).dive.as_ref().unwrap()
}

fn stages(w: &World, id: UnitId) -> Vec<(Stage, f64)> {
    let (dive, spec) = w.get(id).unwrap().dive().unwrap();
    dive.stages(spec)
}

fn order(w: &mut World, unit: UnitId, orders: &[Order]) {
    w.step(&orders.iter().map(|o| Command { unit, order: o.clone() }).collect::<Vec<_>>());
}

fn ahead(throttle: f64) -> Order {
    Order::Drive(Drive { throttle, ..Drive::default() })
}

fn damage(events: &[(f64, Event)], id: UnitId) -> f64 {
    events.iter().filter_map(|(_, e)| if let Event::Damaged { unit, damage, .. } = e { (*unit == id).then_some(*damage) } else { None }).sum()
}

/// Least water below the keel on the outline of a boat of 80 m by 10 m.
fn clearance(w: &World, id: UnitId) -> f64 {
    let u = w.get(id).unwrap();
    let (bow, sunk) = (u.forward().with_y(0.0).normalize(), u.position.with_y(0.0));
    let side = DVec3::new(-bow.z, 0.0, bow.x);
    let points = [(40.0, 0.0), (20.0, 5.0), (20.0, -5.0), (0.0, 5.0), (0.0, -5.0), (-20.0, 5.0), (-20.0, -5.0), (-40.0, 0.0)];
    points.map(|(a, r)| sunk + bow * a + side * r).map(|p| -w.terrain.ground(p.x, p.z) - DRAFT - dive(w, id).sunk).into_iter().fold(f64::MAX, f64::min)
}

#[test]
fn a_boat_goes_through_its_stages_and_stays_there() {
    let mut w = sea(200.0, &boat("boat", "red", "at = [0, 0], speed = '8kt'", ""));
    let id = id(&w, "boat");
    order(&mut w, id, &[ahead(0.4)]);
    let bottom = 200.0 - DRAFT;
    assert_eq!(stages(&w, id), [(Stage::Surface, 0.0), (Stage::Periscope, PERISCOPE), (Stage::Deep, bottom - 15.0), (Stage::Bottom, f64::INFINITY)]);
    let mut before = 0.0;
    for (stage, depth) in [(Stage::Periscope, PERISCOPE), (Stage::Deep, bottom - 15.0), (Stage::Periscope, PERISCOPE), (Stage::Surface, 0.0)] {
        order(&mut w, id, &[Order::Dive(depth)]);
        let (mut steepest, mut farthest) = (0.0f64, 0.0f64);
        run(&mut w, 60.0 + (depth - before).abs() / 1.2, |w| {
            let u = w.get(id).unwrap();
            steepest = steepest.max(u.forward().y.abs().asin().to_degrees());
            // The bow points up while the boat rises.
            assert!(u.forward().y * u.velocity.y >= -1e-3, "{} at {}", u.forward().y, u.velocity.y);
            farthest = farthest.max((dive(w, id).sunk - before) * (depth - before).signum());
        });
        let (dive, spec) = w.get(id).unwrap().dive().unwrap();
        assert!((dive.sunk - depth).abs() < 0.3 && dive.stage(spec) == stage, "{stage:?} at {:.1} m", dive.sunk);
        assert!(farthest < (depth - before).abs() + 0.5 && steepest < 15.5, "goes {farthest:.1} m with a trim of {steepest:.0} degrees");
        before = depth;
    }
    // On the surface it lies as it floats.
    let u = w.get(id).unwrap();
    assert!((u.position.y + 3.0).abs() < 1e-9 && dive(&w, id).sunk == 0.0 && u.forward().y.abs() < 0.01);
}

#[test]
fn keys_lead_from_stage_to_stage_also_where_the_depth_of_the_water_has_changed() {
    let mut w = sea(60.0, &boat("boat", "red", "at = [0, 0]", ""));
    let id = id(&w, "boat");
    let mut way = vec![];
    w.step(&[]);
    for deeper in [true, true, true, true, false, false, false, false] {
        let (dive, spec) = w.get(id).unwrap().dive().unwrap();
        let next = dive.next(spec, deeper);
        way.push(next);
        if let Some(depth) = next {
            order(&mut w, id, &[Order::Dive(depth)]);
        }
    }
    let deep = 60.0 - DRAFT - 15.0;
    assert_eq!(way, [Some(PERISCOPE), Some(deep), Some(f64::INFINITY), None, Some(deep), Some(PERISCOPE), Some(0.0), None]);
    // An order from deeper water leads up to what is possible here.
    order(&mut w, id, &[Order::Dive(180.0)]);
    let (dive, spec) = w.get(id).unwrap().dive().unwrap();
    assert_eq!((dive.next(spec, false), dive.next(spec, true)), (Some(deep), Some(f64::INFINITY)));
    // Shallow water leaves only the surface.
    for (depth, expected) in [(20.9, vec![Stage::Surface]), (21.5, vec![Stage::Surface, Stage::Periscope, Stage::Bottom]), (400.0, vec![Stage::Surface, Stage::Periscope, Stage::Deep])] {
        let mut w = sea(depth, &boat("boat", "red", "at = [0, 0]", ""));
        w.step(&[]);
        assert_eq!(stages(&w, id).into_iter().map(|(s, _)| s).collect::<Vec<_>>(), expected, "in {depth} m");
    }
}

#[test]
fn a_boat_under_way_dives_faster_and_runs_faster_under_water() {
    let time = |throttle: f64| {
        let mut w = sea(300.0, &boat("boat", "red", "at = [0, 0]", ""));
        let id = id(&w, "boat");
        order(&mut w, id, &[ahead(throttle)]);
        run(&mut w, 120.0, |_| {});
        let surfaced = state(&w, id).speed;
        order(&mut w, id, &[Order::Dive(100.0)]);
        let start = w.time();
        while dive(&w, id).sunk < 90.0 {
            w.step(&[]);
        }
        let taken = w.time() - start;
        run(&mut w, 200.0, |_| {});
        (taken, surfaced * 3600.0 / 1852.0, state(&w, id).speed * 3600.0 / 1852.0)
    };
    let ((rest, still, _), (way, surfaced, submerged)) = (time(0.0), time(1.0));
    assert!((2.0..3.2).contains(&(rest / way)), "{rest:.0} s at rest and {way:.0} s under way");
    assert!(still == 0.0 && (surfaced - 15.0).abs() < 0.3 && (submerged - 30.0).abs() < 0.5, "{surfaced:.1} and {submerged:.1} kt");
}

/// Water of 200 m that ends at a bank with a given depth and a given width of its slope, whose foot is 3 km to the north.
fn bank(depth: f64, slope: f64) -> String {
    format!("name = 'Bank'\nsize = '40km'\ndepth = '200m'\n[layers.bank]\ntype = 'plateau'\nat = [0, {}]\nradius = '4km'\nheight = '-{depth}m'\nblend = '{slope}m'", 7000.0 + slope)
}

#[test]
fn a_boat_climbs_over_rising_ground_by_itself() {
    let mut w = on_map(&bank(40.0, 2000.0), &boat("boat", "red", "at = [0, 0], speed = '20kt', depth = '170m'", "")).unwrap();
    let id = id(&w, "boat");
    order(&mut w, id, &[ahead(0.7)]);
    let (mut least, mut shallowest) = (f64::MAX, f64::MAX);
    let events = run(&mut w, 1000.0, |w| {
        (least, shallowest) = (least.min(clearance(w, id)), shallowest.min(dive(w, id).sunk));
        assert_eq!(w.shoal(id), None, "no reason to warn at {:.0}", w.get(id).unwrap().position);
    });
    assert!(events.is_empty() && !state(&w, id).aground && w.get(id).unwrap().position.z < -7000.0);
    assert!(least > 3.0 && (15.0..25.0).contains(&shallowest), "{least:.1} m above the ground and {shallowest:.1} m deep");
    // It keeps the order, and goes down again behind the bank.
    order(&mut w, id, &[Order::Drive(Drive { throttle: 0.7, turn: 1.0, brake: false })]);
    run(&mut w, 100.0, |_| {});
    order(&mut w, id, &[ahead(0.7)]);
    run(&mut w, 1000.0, |_| {});
    assert!(dive(&w, id).sunk > 165.0, "{:.0} m", dive(&w, id).sunk);
}

#[test]
fn only_ground_that_rises_too_steeply_stops_a_boat() {
    let mut w = on_map(&bank(5.0, 100.0), &boat("boat", "red", "at = [0, 0], speed = '15kt', depth = '170m'", "")).unwrap();
    let id = id(&w, "boat");
    order(&mut w, id, &[ahead(0.5)]);
    let mut warned = None;
    let events = run(&mut w, 700.0, |w| {
        if let (None, Some(_)) = (warned, w.shoal(id)) {
            warned = Some(-w.get(id).unwrap().position.z);
        }
    });
    let front = 40.0 - w.get(id).unwrap().position.z;
    assert!(state(&w, id).aground && damage(&events, id) > 5.0, "at {front:.0} m");
    assert!(front - warned.unwrap() > 300.0, "warned {:.0} m before", front - warned.unwrap());
}

#[test]
fn no_course_at_any_depth_leads_an_automatic_boat_into_the_ground() {
    // Ways across the archipelago past slopes and islands, which begin at different depths.
    let points = [[-12_000.0, -1000.0], [-17_000.0, 4000.0], [-8000.0, 8000.0], [-3000.0, 14_000.0], [-20_000.0, 1000.0], [-13_000.0, -7000.0]];
    for (i, depth) in [0.0, PERISCOPE, 25.0, 120.0].into_iter().enumerate() {
        let way: Vec<_> = points.iter().cycle().skip(i).take(points.len()).collect();
        let [east, north] = *way[0];
        let water = if depth > 50.0 { "at = [-12000, -1000]".to_string() } else { format!("at = [{east}, {north}]") };
        let text = boat("boat", "red", &format!("{water}, speed = '10kt', depth = '{depth}m'"), "route = 'way'") + &format!("[routes.way]\npoints = {way:?}\nrepeat = true\nspeed = '25kt'\n");
        let mut w = try_world(boats(), "std:archipelago", &text, 1).unwrap();
        let id = id(&w, "boat");
        let (mut least, mut far) = (f64::MAX, 0.0);
        let start = w.get(id).unwrap().position;
        let events = run(&mut w, 2400.0, |w| {
            least = least.min(clearance(w, id));
            far = f64::max(far, w.get(id).unwrap().position.distance(start));
            assert!(!state(w, id).aground);
        });
        assert!(events.iter().all(|(_, e)| !matches!(e, Event::Damaged { .. })) && least > 1.0 && far > 8000.0, "from {depth} m: {least:.1} m above the ground, {far:.0} m away");
        assert!(depth > 0.0 || dive(&w, id).sunk == 0.0, "the automatic pilot keeps the ordered depth");
    }
}

#[test]
fn a_boat_rests_on_the_ground_and_breaks_free_slowly() {
    let mut w = sea(80.0, &boat("boat", "red", "at = [0, 0], speed = '8kt', depth = '40m'", ""));
    let id = id(&w, "boat");
    order(&mut w, id, &[ahead(0.3), Order::Dive(f64::INFINITY)]);
    run(&mut w, 200.0, |_| {});
    assert!(!dive(&w, id).bottomed && (3.0..12.0).contains(&clearance(&w, id)), "under way it stays {:.1} m above the ground", clearance(&w, id));
    order(&mut w, id, &[ahead(0.0)]);
    let events = run(&mut w, 400.0, |_| {});
    assert!(dive(&w, id).bottomed && clearance(&w, id).abs() < 0.01 && events.is_empty() && !state(&w, id).aground);
    let place = w.get(id).unwrap().position;
    order(&mut w, id, &[ahead(0.5), Order::Dive(PERISCOPE)]);
    run(&mut w, 18.0, |_| {});
    assert!(w.get(id).unwrap().position == place, "still held");
    run(&mut w, 180.0, |_| {});
    assert!((dive(&w, id).sunk - PERISCOPE).abs() < 0.5 && state(&w, id).speed > 4.0);

    // The stage above the ground is no order to lie down.
    order(&mut w, id, &[ahead(0.0), Order::Dive(57.0)]);
    run(&mut w, 500.0, |_| {});
    assert!(!dive(&w, id).bottomed && (dive(&w, id).sunk - 57.0).abs() < 0.5);
}

#[test]
fn depth_belongs_to_the_boat_and_not_to_its_pilot() {
    let mut w = sea(200.0, &boat("boat", "red", "at = [0, 0], speed = '8kt', depth = '60m'", "route = 'way'").replace("[units", "[routes.way]\npoints = [[0, 9000]]\nspeed = '12kt'\n[units"));
    let id = id(&w, "boat");
    run(&mut w, 60.0, |w| assert!((dive(w, id).sunk - 60.0).abs() < 1e-6));
    order(&mut w, id, &[ahead(0.4), Order::Dive(100.0)]);
    order(&mut w, id, &[Order::Release]);
    run(&mut w, 120.0, |_| {});
    assert!((dive(&w, id).sunk - 100.0).abs() < 0.5 && w.get(id).unwrap().velocity.length() > 4.0);
}

/// Runs a hunter from the south toward a boat at a depth, and gives what the hunter knows of it with the greatest distance, the damage of both, and the world.
fn meeting(depth: f64, hunts: bool, seconds: f64) -> (Option<f64>, [f64; 2], World) {
    let armed = if hunts { "" } else { "hold_fire = true, switches = { eyes = false, radar = false }" };
    let mut w = sea(150.0, &(boat("boat", "red", &format!("at = [0, 9000], depth = '{depth}m'"), "") + &hunter("hunter", "blue", "at = [0, 0], speed = '20kt'", &format!("route = 'way'{}{armed}", if hunts { "" } else { ", " })) + "[routes.way]\npoints = [[0, 20000]]\nspeed = '20kt'\n"));
    let (boat, hunter) = (id(&w, "boat"), id(&w, "hunter"));
    let mut first = None;
    let events = run(&mut w, seconds, |w| {
        if first.is_none() && !w.known(hunter).is_empty() {
            first = Some(w.get(hunter).unwrap().position.distance(w.get(boat).unwrap().position));
        }
    });
    (first, [boat, hunter].map(|u| damage(&events, u)), w)
}

#[test]
fn a_boat_shows_less_the_deeper_it_lies() {
    // Up to a kilometre before the boat.
    let seen = |depth: f64| {
        let (first, ..) = meeting(depth, true, 770.0);
        first.unwrap_or(0.0)
    };
    let (surface, masts, deep) = (seen(0.0), seen(PERISCOPE), seen(40.0));
    assert!(surface > 8500.0, "surfaced it is seen at {surface:.0} m");
    assert!((2000.0..0.8 * surface).contains(&masts), "its masts are seen at {masts:.0} m");
    assert_eq!(deep, 0.0, "deep down it is not seen at all");
}

#[test]
fn masts_betray_a_boat_only_while_they_are_out() {
    let text = boat("boat", "red", "at = [0, 1500], depth = '10m'", "") + &hunter("hunter", "blue", "at = [0, 0]", "hold_fire = true");
    let mut w = sea(150.0, &text);
    let (boat, hunter) = (id(&w, "boat"), id(&w, "hunter"));
    let out = |w: &World, part: &str| w.get(boat).unwrap().input(&format!("{part}.out")).unwrap();
    let switch = |on: bool| ["periscope", "link"].map(|m| Order::Switch(m.into(), on));
    run(&mut w, 3.0, |_| {});
    let seen = w.known(hunter)[0].clone();
    assert!(out(&w, "periscope") == 1.0 && seen.under && (0.0..4.0).contains(&seen.position.y), "at the height {:.1} m", seen.position.y);
    assert_eq!(w.known(boat).len(), 1, "the periscope sees as well");
    assert!(!w.get(boat).unwrap().works(part(&w, boat, "watch")), "nobody is on the bridge");

    order(&mut w, boat, &switch(false));
    run(&mut w, 15.0, |_| {});
    let sees = |w: &World, unit: UnitId| w.known(unit).iter().any(|c| w.time() - c.seen < 3.0);
    assert!(out(&w, "periscope") == 0.0 && !sees(&w, hunter) && !sees(&w, boat));
    order(&mut w, boat, &switch(true));
    run(&mut w, 6.0, |_| {});
    assert!(sees(&w, hunter) && sees(&w, boat));

    // They come down by themselves below periscope depth, and out again above.
    order(&mut w, boat, &[Order::Dive(30.0)]);
    run(&mut w, 100.0, |_| {});
    assert!(out(&w, "periscope") == 0.0 && !sees(&w, hunter) && w.known(boat).is_empty());
    assert_eq!(w.known(hunter).iter().map(|c| c.id).collect::<Vec<_>>(), [seen.id], "the place where it dived is remembered");
    run(&mut w, 30.0, |_| {});
    assert!(w.known(hunter).is_empty(), "but not for ever");
    order(&mut w, boat, &[Order::Dive(PERISCOPE)]);
    run(&mut w, 90.0, |_| {});
    assert!(out(&w, "periscope") == 1.0 && sees(&w, boat));
}

#[test]
fn only_a_boat_with_its_mast_above_the_water_hears_the_net() {
    // Another ship of the side watches a target far away from the boat.
    let watcher = hunter("watcher", "red", "at = [0, 9000]", "").replace("test:hunter", "test:boat");
    let text = |depth: f64| boat("boat", "red", &format!("at = [0, 0], depth = '{depth}m'"), "") + &watcher + &hunter("prey", "blue", "at = [0, 10000]", "hold_fire = true");
    for (depth, hears) in [(0.0, true), (PERISCOPE, true), (12.0, false), (30.0, false)] {
        let mut w = sea(150.0, &text(depth));
        let id = id(&w, "boat");
        run(&mut w, 5.0, |_| {});
        assert_eq!(!w.known(id).is_empty(), hears, "at {depth} m");
    }
}

#[test]
fn weapons_of_the_air_leave_a_submerged_boat_alone() {
    let (_, [surfaced, _], w) = meeting(0.0, true, 700.0);
    assert!(surfaced >= 200.0 || w.find("boat").is_none(), "a surfaced boat is shot at: {surfaced:.0}");
    let (first, [submerged, _], w) = meeting(PERISCOPE, true, 800.0);
    let hunter = w.find("hunter").unwrap();
    assert!(first.is_some() && submerged == 0.0 && hunter.equipment[part(&w, hunter.id, "gun")].count == 1000 && hunter.equipment[part(&w, hunter.id, "tubes")].count == 8);
}

#[test]
fn launchers_name_the_water_as_the_reason() {
    let text = |depth: f64| boat("player", "blue", &format!("at = [0, 0], depth = '{depth}m'"), "") + &hunter("prey", "red", "at = [0, 1500]", "hold_fire = true, switches = { eyes = false, radar = false }");
    for (depth, expected) in [(0.0, Ok(())), (PERISCOPE, Err(Refusal::UnderWater))] {
        let mut w = sea(150.0, &text(depth));
        let (own, tubes) = (id(&w, "player"), part(&w, id(&w, "player"), "tubes"));
        run(&mut w, 2.0, |_| {});
        let target = w.known(own)[0].id;
        order(&mut w, own, &[Order::Target(Some(target))]);
        assert_eq!(w.can_launch(own, tubes), expected, "at {depth} m");
    }
    // The same for a target of which only the masts are seen.
    let mut w = sea(150.0, &(hunter("player", "blue", "at = [0, 0]", "") + &boat("prey", "red", "at = [0, 1500], depth = '10m'", "")));
    let own = id(&w, "player");
    let tubes = part(&w, own, "tubes");
    run(&mut w, 3.0, |_| {});
    let target = w.known(own)[0].id;
    order(&mut w, own, &[Order::Target(Some(target))]);
    assert_eq!(w.can_launch(own, tubes), Err(Refusal::UnderWater));
}

#[test]
fn ships_pass_over_a_deep_boat_and_ram_one_at_periscope_depth() {
    // The hunter is blind and holds its course.
    let (_, over, w) = meeting(30.0, false, 1100.0);
    assert!(over == [0.0; 2] && w.find("hunter").unwrap().position.z < -10_000.0);
    let (_, rammed, _) = meeting(PERISCOPE, false, 1100.0);
    assert!(rammed.iter().all(|d| *d > 1.0), "{rammed:.0?}");
}

#[test]
fn the_lookout_keeps_clear_only_of_boats_near_the_surface() {
    // Two ships of one side cross each other. The way of the hunter leads around the boat only if both could touch.
    let aside = |depth: f64| {
        let text = boat("boat", "blue", &format!("at = [0, 3000], depth = '{depth}m'"), "") + &hunter("hunter", "blue", "at = [0, 0], speed = '20kt'", "route = 'way'") + "[routes.way]\npoints = [[0, 12000]]\nspeed = '20kt'\n";
        let mut w = sea(150.0, &text);
        let (boat, id) = (id(&w, "boat"), id(&w, "hunter"));
        let mut closest = f64::MAX;
        let events = run(&mut w, 700.0, |w| closest = closest.min((w.get(id).unwrap().position - w.get(boat).unwrap().position).with_y(0.0).length()));
        assert!(damage(&events, boat) == 0.0);
        closest
    };
    assert!(aside(0.0) > 100.0 && aside(PERISCOPE) > 100.0);
    assert!(aside(40.0) < 1.0);
}

#[test]
fn explosions_in_the_air_do_not_reach_below_the_water() {
    // Darts come down on the boat one after the other.
    let hurt = |depth: f64| {
        let mut w = sea(150.0, &boat("boat", "red", &format!("at = [0, 0], depth = '{depth}m'"), "switches = { periscope = false, link = false }"));
        let id = id(&w, "boat");
        let at = w.get(id).unwrap().position.with_y(60.0);
        let dart = w.insert(&"test:bomb".into(), w.side("blue"), at, DVec3::NEG_Y * 90.0).unwrap();
        let events = run(&mut w, 1.5, |_| {});
        assert!(w.get(dart).is_none(), "it has met the water or the boat");
        damage(&events, id)
    };
    assert!(hurt(0.0) > 50.0 && hurt(4.0) > 20.0, "{:.0} and {:.0}", hurt(0.0), hurt(4.0));
    assert_eq!(hurt(TOP + 3.0), 0.0);
}

#[test]
fn a_boat_that_is_lost_under_water_sinks_from_there() {
    // A ship runs over its sail.
    let ram = hunter("hunter", "blue", "at = [0, 200], heading = '180deg', speed = '20kt'", "");
    let mut w = sea(150.0, &(boat("boat", "red", "at = [0, 0], depth = '10m'", "") + &ram));
    let id = id(&w, "boat");
    w.get_mut(id).unwrap().health = 0.1;
    let mut before = w.get(id).unwrap().position.y;
    run(&mut w, 60.0, |w| {
        if let Some(u) = w.get(id) {
            assert!(u.position.y <= before + 1e-6 && u.position.y > before - 1.0, "from {before} to {}", u.position.y);
            before = u.position.y;
        }
    });
    assert!(!w.get(id).unwrap().alive() && before < -18.0, "{before}");
}

/// Mistakes in the places and depths of a mission.
fn on_check(map: &str, text: &str) -> String {
    let mut library = boats();
    add_map(&mut library, "test:map", map);
    let id = mission(&mut library, "test:map", text);
    let kinds = Kinds::new(&library).unwrap();
    let mission = library.missions[&id].value.clone();
    let terrain = Terrain::new(&library.maps[&mission.map], &library).unwrap();
    let places = places::check(&library, &kinds, &mission, &terrain, &|_| false).into_iter().map(|(item, message)| format!("{item}: {message}"));
    let all = places.chain(library.check().into_iter().map(|p| p.to_string()).filter(|p| p.contains("start")));
    all.filter(|p| !p.contains("units.player")).collect::<Vec<_>>().join("\n")
}

#[test]
fn places_have_to_be_deep_enough_for_the_depth() {
    let map = "name = 'Sea'\nsize = '40km'\ndepth = '60m'";
    let start = |start: &str| on_map(map, &boat("boat", "red", start, "")).map(|w| dive(&w, id(&w, "boat")).sunk);
    assert_eq!(start("at = [0, 0], depth = '45m'"), Ok(45.0));
    let mistakes = |text: &str| on_check(map, text);
    let route = "[routes.way]\npoints = [[5000, 0]]\nspeed = '9kt'\n";
    assert_eq!(mistakes(&(boat("boat", "red", "at = [0, 0], depth = '45m'", "route = 'way'") + route)), "");
    let found = mistakes(&boat("boat", "red", "at = [0, 0], depth = '55m'", ""));
    assert_eq!(found, "units.boat.start.at: the ship starts in water that is only 60m deep; it needs at least 66m along its whole length");
    let found = mistakes(&boat("boat", "red", "at = [0, 0], depth = '310m'", ""));
    assert!(found.contains("the submarine starts at a depth of 310m, deeper than its limit of 300m"), "{found}");
    let found = mistakes(&hunter("ship", "red", "at = [0, 0], depth = '3m'", ""));
    assert!(found.contains("only submarines start under water, and \"test:hunter\" is none"), "{found}");
    // A boat that starts under water needs a way at periscope depth.
    let shallow = "name = 'Bank'\nsize = '40km'\ndepth = '60m'\n[layers.bank]\ntype = 'plateau'\nat = [5000, 0]\nradius = '1km'\nheight = '-15m'\nblend = '300m'";
    let to_the_bank = |start: &str| on_check(shallow, &(boat("boat", "red", start, "route = 'way'") + route));
    assert_eq!(to_the_bank("at = [0, 0]"), "");
    assert!(to_the_bank("at = [0, 0], depth = '30m'").contains("cannot reach this point in water that is only 15m deep; it needs at least 21m"));
}

#[test]
fn contradictions_in_a_submarine_are_mistakes() {
    let mistakes = |change: [&str; 2], model: [&str; 2]| {
        let mut library = library();
        assert!(BOAT.contains(change[0]) && BOAT_MODEL.contains(model[0]), "{change:?} {model:?}");
        add_model(&mut library, "test:boat", &BOAT_MODEL.replace(model[0], model[1]));
        add_unit(&mut library, "test:boat", &BOAT.replace(change[0], change[1]));
        let checked = library.check().into_iter().map(|p| p.to_string()).filter(|p| p.contains("unit \"test:boat\"")).collect::<Vec<_>>();
        let failed = kazakiri_sim::Kinds::prepare(&library).1.into_iter().map(|(_, m)| m.to_string());
        checked.into_iter().chain(failed).collect::<Vec<_>>().join("\n")
    };
    assert_eq!(mistakes(["", ""], ["", ""]), "");
    for (change, expected) in [
        (["periscope = \"10m\"", "periscope = \"6m\""], "the periscope depth of 6.0m must be deeper than the height of the sail of 7.0m"),
        (["limit = \"300m\"", "limit = \"9m\""], "the greatest depth of 9.0m must be deeper than the periscope depth of 10.0m"),
        (["class = \"submarine\"", "class = \"ship\""], "the class \"ship\" contradicts the motion \"ship\" with \"dive\", to which the class \"submarine\" belongs"),
        (["[motion.dive]\nperiscope = \"10m\"\nlimit = \"300m\"\nrate = \"1.5m/s\"\nmax_speed = \"30kt\"\ntop = \"7m\"\n", ""], "a submarine needs a table \"dive\" in its motion"),
    ] {
        let found = mistakes(change, ["", ""]);
        assert!(found.contains(expected), "{found}");
    }
    let found = mistakes(["", ""], ["lens = { at = [0, 13, 30] }", "lens = { at = [0, 9.5, 30] }"]);
    assert!(found.contains("components.periscope.mount: the mount lies 9.5m above the waterline and stays under water at the periscope depth of 10.0m"), "{found}");
}

#[test]
fn whoever_looks_for_ships_finds_submarines_on_the_surface() {
    let library = library();
    let lists = |c: &Component| match c {
        Component::Radar(r) => r.detects.clone(),
        Component::Optic(o) => o.detects.clone(),
        Component::Launcher(l) => l.against.clone(),
        Component::FireControl(f) => f.engages.clone(),
        _ => vec![],
    };
    let mut blind = vec![];
    for (id, unit) in library.units.iter().filter(|(_, u)| u.value.class != Class::Missile) {
        let passes_over = |c: &Component| lists(c).contains(&Class::Ship) && !lists(c).contains(&Class::Submarine);
        blind.extend(unit.value.components.iter().filter(|(_, c)| passes_over(c)).map(|(name, _)| format!("{}.{name}", id.0)));
    }
    assert_eq!(blind, Vec::<String>::new());
}

#[test]
fn the_standard_boats_reach_every_stage() {
    for (unit, limit) in [("std:submarine", 350.0), ("std:red_submarine", 320.0)] {
        let mut w = try_world(library(), "std:archipelago", &format!("[units.boat]\nunit = '{unit}'\nside = 'red'\nstart = {{ at = [-12000, -1000], speed = '10kt' }}\n"), 1).unwrap();
        let id = id(&w, "boat");
        let Motion::Ship(spec) = &w.get(id).unwrap().kind.def.motion else { panic!("not a ship") };
        assert_eq!(*spec.dive.as_ref().unwrap().limit, limit);
        w.step(&[]);
        assert_eq!(stages(&w, id).len(), 4);
        let depth = stages(&w, id)[1].1;
        order(&mut w, id, &[ahead(0.3), Order::Dive(depth)]);
        run(&mut w, 60.0, |_| {});
        let u = w.get(id).unwrap();
        assert!(u.submerged() && u.works(part(&w, id, "periscope")) && u.works(part(&w, id, "link")) && !u.works(part(&w, id, "lookout")));
        assert!((0.5..4.0).contains(&u.masts().map(|m| m.y).fold(0.0, f64::max)), "{unit}");
    }
}
