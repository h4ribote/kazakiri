//! Suppliers: what they give, to whom, how fast, and how vehicles go to them.

mod land;
mod support;

use kazakiri_data::unit::Component;
use kazakiri_data::unit::component::Goods;
use kazakiri_data::{Library, Mission};
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Command, Drive, Event, Kinds, Order, UnitId, World};
use land::*;
use support::*;

/// Post with two weapons that others can fill, one that nobody can fill, and an eye that can break.
const POST: &str = r#"
name = "Post"
class = "vehicle"
health = 100
signature = { front = "1m2", side = "1m2", rear = "1m2" }
motion = { type = "fixed", body = ["4m", "1.2m", "4m"] }
[components.rail]
type = "launcher"
unit = "test:puff"
count = 4
needs_target = false
interval = "0.1s"
refill = "20s"
[components.dispenser]
type = "launcher"
unit = "test:puff"
count = 10
needs_target = false
refill = "10s"
[components.old]
type = "launcher"
unit = "test:puff"
count = 6
needs_target = false
[components.eye]
type = "optic"
range = "1km"
detects = ["vehicle"]
"#;

/// Vehicle on wheels, to which components are added.
const CAR: &str = r#"
name = "Car"
class = "vehicle"
health = 30
signature = { front = "6m2", side = "12m2", rear = "6m2" }
[motion]
type = "vehicle"
length = "6m"
width = "2.6m"
height = "2.4m"
center = [0.0, 1.0, 3.0]
contacts = [[-1.1, 0.0, 0.9], [1.1, 0.0, 0.9], [-1.1, 0.0, 5.1], [1.1, 0.0, 5.1]]
max_speed = "25m/s"
reverse_speed = "5m/s"
response = "14s"
steering = { radius = "8m" }
climb = "28deg"
ford = "1.2m"
"#;

/// Store that supplies others without end, given as a box of 10 m.
const STORE: &str = "name = 'Store'\nclass = 'structure'\nhealth = 100\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed', body = ['10m', '4m', '10m'] }\n[components.supply]\ntype = 'supply'\n";

fn stores() -> Library {
    let mut library = land_library();
    add_unit(&mut library, "test:post", POST);
    for (id, gives) in [("test:endless", "['ammunition']"), ("test:truck", "['ammunition']\nstock = 3"), ("test:mender", "['repair']"), ("test:tanker", "['fuel']\nstock = 1")] {
        add_unit(&mut library, id, &format!("{CAR}[components.supply]\ntype = 'supply'\ngives = {gives}"));
    }
    add_unit(&mut library, "test:store", &format!("{STORE}gives = ['ammunition', 'repair']"));
    let gunner = CAR.replace("health = 30", "health = 100") + "[components.eyes]\ntype = 'optic'\nrange = '2km'\ndetects = ['vehicle']\n[components.gun]\ntype = 'gun'\nrange = '800m'\nrate = 4\nrounds = 400\nrefill = '20s'\nspeed = '900m/s'\ndamage = 10\nspread = '0.3deg'\nburst = '1s'\nturret = {}\n[components.gunner]\ntype = 'fire_control'\nweapons = ['gun']\nengages = ['vehicle']\nreaction = '2s'\n";
    add_unit(&mut library, "test:gunner", &gunner);
    library
}

fn placed(name: &str, kind: &str, at: [f64; 2], more: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = [{}, {}] }}\n{more}\n", at[0], at[1])
}

fn yard(units: &[String]) -> World {
    try_world(stores(), "test:meadow", &units.concat(), 1).unwrap()
}

fn empty(world: &mut World, name: &str) -> UnitId {
    let id = id(world, name);
    world.get_mut(id).unwrap().equipment.iter_mut().for_each(|e| e.count = 0);
    id
}

fn counts(world: &World, id: UnitId) -> Vec<u32> {
    world.get(id).unwrap().equipment.iter().map(|e| e.count).collect()
}

fn stock(world: &World, name: &str) -> f64 {
    world.find(name).unwrap().equipment[0].stock
}

/// Kinds of goods that a unit began to get or got completely.
fn served(events: &[(f64, Event)], of: UnitId) -> Vec<(Goods, bool)> {
    events.iter().filter_map(|(_, e)| if let Event::Served { unit, goods, done } = e { (*unit == of).then_some((*goods, *done)) } else { None }).collect()
}

#[test]
fn weapons_are_filled_one_after_the_other() {
    let mut world = yard(&[placed("post", "test:post", [0.0, 0.0], ""), placed("truck", "test:truck", [0.0, -30.0], "")]);
    let post = empty(&mut world, "post");
    let mut events = run(&mut world, 11.5, |_| {});
    assert_eq!(counts(&world, post)[..3], [2, 0, 0], "four in 20 s, and nothing for the second one yet");
    let shares = world.services(world.get(post).unwrap());
    assert!(matches!(shares[..], [(Goods::Ammunition, share)] if (0.5..0.65).contains(&share)), "{shares:?}");
    events.extend(run(&mut world, 10.0, |_| {}));
    assert_eq!(counts(&world, post)[0], 4);
    assert!((stock(&world, "truck") - 2.0).abs() < 0.15, "a full load is gone: {}", stock(&world, "truck"));
    events.extend(run(&mut world, 12.0, |_| {}));
    assert_eq!(counts(&world, post)[..3], [4, 10, 0], "nobody fills what has no time for it");
    assert!((stock(&world, "truck") - 1.0).abs() < 1e-6);
    assert_eq!(served(&events, post), [(Goods::Ammunition, false), (Goods::Ammunition, true)]);
    assert!(world.services(world.get(post).unwrap()).is_empty() && world.customers(id(&world, "truck")) == 0);
}

#[test]
fn half_a_load_costs_half_a_load_and_the_stock_ends() {
    let mut world = yard(&[placed("post", "test:post", [0.0, 0.0], ""), placed("truck", "test:truck", [0.0, -30.0], "")]);
    let post = id(&world, "post");
    world.get_mut(post).unwrap().equipment[0].count = 2;
    run(&mut world, 14.0, |_| {});
    assert!(counts(&world, post)[0] == 4 && (stock(&world, "truck") - 2.5).abs() < 1e-6);
    let truck = id(&world, "truck");
    world.get_mut(truck).unwrap().equipment[0].stock = 0.3;
    empty(&mut world, "post");
    run(&mut world, 30.0, |_| {});
    assert_eq!((counts(&world, post)[..2].to_vec(), stock(&world, "truck")), (vec![1, 0], 0.0));
    assert!(world.suppliers(world.get(post).unwrap(), Goods::Ammunition).next().is_none());
}

#[test]
fn only_units_of_the_side_that_stand_near_are_served() {
    let filled = |post: [f64; 2], change: fn(&mut World, UnitId, UnitId)| {
        let mut world = yard(&[placed("post", "test:post", post, ""), placed("truck", "test:truck", [0.0, -30.0], "")]);
        let (post, truck) = (empty(&mut world, "post"), id(&world, "truck"));
        run(&mut world, 12.0, |w| change(w, post, truck));
        counts(&world, post)[0] > 0
    };
    assert!(filled([0.0, 0.0], |_, _, _| {}));
    // The hulls are 40 m apart when the middles are 2 m and 3 m farther.
    assert!(filled([0.0, 14.0], |_, _, _| {}) && !filled([0.0, 16.5], |_, _, _| {}));
    assert!(!filled([0.0, 0.0], |w, post, _| w.get_mut(post).unwrap().velocity = DVec3::X));
    assert!(!filled([0.0, 0.0], |w, _, truck| w.step(&[Command { unit: truck, order: Order::Drive(Drive { throttle: 0.2, turn: 1.0, brake: false }) }])), "the supplier drives in a circle");
    assert!(!filled([0.0, 0.0], |w, post, _| w.get_mut(post).unwrap().side = w.side("red")));
    assert!(!filled([0.0, 0.0], |w, _, truck| w.get_mut(truck).unwrap().equipment[0].working = false));
}

#[test]
fn a_supplier_serves_the_three_nearest() {
    let post = |i: usize, east: f64| placed(&format!("p{i}"), "test:post", [east, 0.0], "");
    let mut world = yard(&[post(0, 20.0), post(1, -14.0), post(2, 8.0), post(3, -26.0), placed("truck", "test:truck", [0.0, 10.0], "")]);
    let posts: Vec<UnitId> = (0..4).map(|i| empty(&mut world, &format!("p{i}"))).collect();
    run(&mut world, 8.0, |_| {});
    assert_eq!(posts.iter().map(|p| counts(&world, *p)[0] > 0).collect::<Vec<_>>(), [true, true, true, false]);
    assert_eq!(world.customers(id(&world, "truck")), 3);
    run(&mut world, 60.0, |_| {});
    assert!(counts(&world, posts[3])[0] == 0 && stock(&world, "truck") == 0.0, "nothing was left for the last one");
}

#[test]
fn two_suppliers_do_not_fill_the_same_weapon_faster() {
    let mut world = yard(&[placed("post", "test:post", [0.0, 0.0], ""), placed("a", "test:truck", [0.0, -30.0], ""), placed("b", "test:truck", [0.0, 30.0], "")]);
    let post = empty(&mut world, "post");
    run(&mut world, 11.5, |_| {});
    assert_eq!(counts(&world, post)[0], 2);
    assert!(stock(&world, "a") == 3.0 || stock(&world, "b") == 3.0);
}

#[test]
fn repair_restores_the_health_and_then_the_components() {
    let mut world = yard(&[placed("post", "test:post", [0.0, 0.0], ""), placed("mender", "test:mender", [0.0, -30.0], "")]);
    let post = id(&world, "post");
    let unit = world.get_mut(post).unwrap();
    unit.health = 90.0;
    (unit.equipment[0].working, unit.equipment[3].working) = (false, false);
    let working = |w: &World| [0, 3].map(|i| w.get(post).unwrap().equipment[i].working);
    run(&mut world, 5.0, |_| {});
    let health = world.get(post).unwrap().health;
    assert!((94.0..=96.0).contains(&health) && working(&world) == [false; 2], "{health}");
    run(&mut world, 19.0, |_| {});
    assert_eq!((world.get(post).unwrap().health, working(&world)), (100.0, [false; 2]));
    let events = run(&mut world, 10.0, |_| {});
    assert!(working(&world) == [true, false] && served(&events, post).is_empty());
    let events = run(&mut world, 20.0, |_| {});
    assert!(working(&world) == [true; 2] && served(&events, post) == [(Goods::Repair, true)]);
}

#[test]
fn automatic_fire_waits_until_the_weapon_is_full_but_a_human_does_not() {
    let units = |player: &str| [placed(player, "test:gunner", [0.0, 0.0], ""), placed("store", "test:store", [0.0, -20.0], ""), "[units.foe]\nunit = 'test:strong_tank'\nside = 'red'\nstart = { at = [0, 500] }\n".to_string()];
    let mut world = yard(&units("gunner"));
    let gunner = empty(&mut world, "gunner");
    let first = |events: &[(f64, Event)]| events.iter().find(|(_, e)| matches!(e, Event::Fired { .. })).map(|(t, _)| *t);
    let events = run(&mut world, 30.0, |w| show_all(w, "blue"));
    let time = first(&events).expect("the gunner fires at last");
    assert!((19.0..26.0).contains(&time), "{time}");
    assert!(counts(&world, gunner)[1] > 300);

    // The human fires what is there already.
    let mut world = yard(&units("player"));
    let player = empty(&mut world, "player");
    world.step(&[Command { unit: player, order: Order::Aim(Some(DVec3::new(0.0, 0.01, -1.0))) }]);
    run(&mut world, 6.0, |_| {});
    let before = counts(&world, player)[1];
    assert!((60..140).contains(&before), "{before}");
    world.step(&[Command { unit: player, order: Order::Fire("gun".into(), true) }]);
    let events = run(&mut world, 3.0, |_| {});
    assert!(first(&events).is_some() && counts(&world, player)[1] < before, "it is not filled while he fires");
}

#[test]
fn trucks_fill_their_stock_at_a_store_without_end() {
    let mut world = yard(&[placed("truck", "test:truck", [0.0, -30.0], ""), placed("store", "test:store", [0.0, 0.0], ""), placed("other", "test:truck", [6.0, -30.0], "")]);
    let truck = id(&world, "truck");
    world.get_mut(truck).unwrap().equipment[0].stock = 1.0;
    run(&mut world, 20.0, |_| {});
    assert!((stock(&world, "truck") - 2.0).abs() < 0.1, "{}", stock(&world, "truck"));
    let events = run(&mut world, 30.0, |_| {});
    assert!(stock(&world, "truck") == 3.0 && stock(&world, "other") == 3.0 && served(&events, truck) == [(Goods::Ammunition, true)]);
}

/// World on the archipelago with an aircraft of the player on its airfield, which serves one of the sides.
fn at_base(base: &str, units: &str) -> World {
    let mut library = stores();
    let text = mission_text("test:archipelago", &format!("[units.player]\nunit = 'std:interceptor'\nside = 'blue'\nstart = {{ runway = 'home' }}\n{units}"));
    let text = text.replace(&format!("[sides.{base}]"), &format!("[sides.{base}]\nairfields = ['home']"));
    library.missions.insert("test:mission".into(), kazakiri_testing::entry::<Mission>(&text));
    let kinds = Kinds::new(&library).unwrap();
    World::new(&library, &kinds, &"test:mission".into(), 1).unwrap()
}

fn fuel(world: &mut World, id: UnitId) -> &mut f64 {
    let unit = world.get_mut(id).unwrap();
    let kazakiri_sim::unit::MotionState::Aircraft(state) = &mut unit.motion else { panic!("no aircraft") };
    &mut state.fuel
}

#[test]
fn an_airfield_serves_the_aircraft_of_its_side() {
    for (base, serves) in [("blue", true), ("red", false)] {
        let mut world = at_base(base, "");
        let jet = empty(&mut world, "player");
        *fuel(&mut world, jet) = 1000.0;
        world.get_mut(jet).unwrap().health *= 0.9;
        let whole = world.get(jet).unwrap().kind.def.health;
        run(&mut world, 21.0, |_| {});
        let (tank, health) = (*fuel(&mut world, jet), world.get(jet).unwrap().health);
        let missiles = counts(&world, jet)[part(&world, jet, "gannet")];
        if serves {
            // The tanks would be full after five minutes, which is faster than 25 kg per second only for large ones.
            assert!((1450.0..1650.0).contains(&tank) && health == whole && missiles == 0, "{tank} kg, {health}, {missiles}");
            run(&mut world, 14.0, |_| {});
            assert_eq!(counts(&world, jet)[part(&world, jet, "gannet")], 1);
        } else {
            assert!(tank <= 1000.0 && health < whole && missiles == 0, "{tank} kg, {health}, {missiles}");
        }
        // Nobody works at an aircraft whose engine pushes.
        let unit = world.get_mut(jet).unwrap();
        (unit.controls.lever, unit.controls.brake) = (0.3, true);
        run(&mut world, 4.0, |_| {});
        let before = *fuel(&mut world, jet);
        run(&mut world, 4.0, |_| {});
        assert!(*fuel(&mut world, jet) < before);
    }
}

#[test]
fn an_engine_that_idles_beside_a_supplier_is_no_news() {
    let mut world = at_base("blue", "");
    let jet = id(&world, "player");
    let full = *fuel(&mut world, jet);
    let events = run(&mut world, 30.0, |_| {});
    assert_eq!(served(&events, jet), []);
    assert!(*fuel(&mut world, jet) > 0.999 * full, "the airfield replaces what the engine burns");
    // A tank that is filled for some time is told once at the beginning and once at the end.
    *fuel(&mut world, jet) = full - 200.0;
    let events = run(&mut world, 40.0, |_| {});
    assert_eq!(served(&events, jet), [(Goods::Fuel, false), (Goods::Fuel, true)]);
    assert!(*fuel(&mut world, jet) > 0.999 * full);
}

#[test]
fn a_tanker_refuels_until_it_is_empty() {
    let at = at_base("red", "").find("player").unwrap().position;
    let mut world = at_base("red", &placed("tanker", "test:tanker", [at.x + 25.0, -at.z], ""));
    let jet = id(&world, "player");
    let full = *fuel(&mut world, jet);
    *fuel(&mut world, jet) = 0.5 * full;
    let tanker = id(&world, "tanker");
    world.get_mut(tanker).unwrap().equipment[0].stock = 0.05;
    run(&mut world, 60.0, |_| {});
    let share = *fuel(&mut world, jet) / full;
    assert!((0.545..0.551).contains(&share) && stock(&world, "tanker") == 0.0, "{share}");
}

#[test]
fn repaired_engines_of_a_helicopter_work_again() {
    let text = [placed("bird", "std:helicopter", [0.0, 0.0], ""), placed("mender", "test:mender", [0.0, -30.0], "")];
    let mut world = yard(&text);
    let bird = id(&world, "bird");
    let whole = world.get(bird).unwrap().kind.def.health;
    let unit = world.get_mut(bird).unwrap();
    unit.health = 0.3 * whole;
    let kazakiri_sim::unit::MotionState::Helicopter(state) = &mut unit.motion else { panic!("no helicopter") };
    state.broken = true;
    let broken = |w: &World| w.get(bird).unwrap().hover().unwrap().broken;
    run(&mut world, 4.0, |_| {});
    assert!(broken(&world));
    run(&mut world, 4.0, |_| {});
    assert!(!broken(&world) && world.get(bird).unwrap().health > 0.35 * whole);
}

/// Distance on the map between a unit and a place given to the east and to the north.
fn away(world: &World, unit: UnitId, [east, north]: [f64; 2]) -> f64 {
    let p = world.get(unit).unwrap().position;
    (p.x - east).hypot(p.z + north)
}

#[test]
fn an_empty_vehicle_gets_ammunition_and_returns() {
    let home = [600.0, 200.0];
    let mut world = yard(&[placed("gunner", "test:gunner", home, ""), placed("store", "test:store", [0.0, 0.0], ""), placed("fine", "test:gunner", [650.0, 200.0], "")]);
    let (gunner, fine) = (empty(&mut world, "gunner"), id(&world, "fine"));
    let mut nearest = f64::INFINITY;
    run(&mut world, 170.0, |w| nearest = nearest.min(away(w, gunner, [0.0, 0.0])));
    assert_eq!(counts(&world, gunner)[1], 400);
    assert!(nearest > 6.0 && nearest < 50.0, "it halts beside the store, at {nearest:.0} m");
    assert!(away(&world, gunner, home) < 25.0, "it is back again: {:.0} m", away(&world, gunner, home));
    assert!(away(&world, fine, [650.0, 200.0]) < 1.0, "a full one stays");
}

#[test]
fn an_empty_vehicle_goes_on_with_its_route_afterwards() {
    let mut world = yard(&[placed("gunner", "test:gunner", [600.0, 0.0], "orders = { route = 'north' }"), placed("store", "test:store", [0.0, 0.0], ""), "[routes.north]\npoints = [[600, 1500]]\nspeed = '15m/s'\n".into()]);
    let gunner = empty(&mut world, "gunner");
    run(&mut world, 260.0, |_| {});
    assert!(counts(&world, gunner)[1] == 400 && away(&world, gunner, [600.0, 1500.0]) < 25.0);
}

#[test]
fn only_a_badly_hurt_vehicle_outside_of_a_fight_goes_to_be_repaired() {
    let near = |health: f64, foe: &str| {
        let mut world = yard(&[placed("gunner", "test:gunner", [500.0, 0.0], if foe.is_empty() { "" } else { "orders = { attack = ['foe'] }" }), placed("store", "test:store", [0.0, 0.0], ""), foe.to_string()]);
        let gunner = id(&world, "gunner");
        world.get_mut(gunner).unwrap().health = health;
        let mut nearest = f64::INFINITY;
        run(&mut world, 60.0, |w| {
            show_all(w, "blue");
            nearest = nearest.min(away(w, gunner, [0.0, 0.0]));
        });
        nearest < 60.0
    };
    let foe = "[units.foe]\nunit = 'test:strong_tank'\nside = 'red'\nstart = { at = [500, 700] }\n";
    assert!(near(30.0, "") && !near(50.0, "") && !near(30.0, foe));
}

#[test]
fn a_supplier_that_runs_out_is_left_for_another_one() {
    let mut world = yard(&[placed("gunner", "test:gunner", [0.0, 0.0], ""), placed("full", "test:truck", [300.0, 0.0], ""), placed("store", "test:store", [-900.0, 0.0], "")]);
    let (gunner, truck) = (empty(&mut world, "gunner"), id(&world, "full"));
    run(&mut world, 5.0, |_| {});
    assert!(world.get(gunner).unwrap().velocity.x > 1.0, "the nearer one comes first");
    // It is used up by others before the vehicle has arrived.
    world.get_mut(truck).unwrap().equipment[0].stock = 0.0;
    run(&mut world, 270.0, |_| {});
    assert_eq!(counts(&world, gunner)[1], 400);
    assert!(away(&world, gunner, [0.0, 0.0]) < 25.0);
}

#[test]
fn a_supplier_that_cannot_be_reached_is_given_up() {
    // The nearer store stands in the sea.
    let text = [placed("gunner", "test:gunner", [0.0, -300.0], ""), placed("wet", "test:store", [0.0, -900.0], ""), placed("store", "test:store", [0.0, 450.0], "")];
    let mut world = try_world(stores(), "test:coast", &text.concat(), 1).unwrap();
    let gunner = empty(&mut world, "gunner");
    run(&mut world, 330.0, |_| {});
    assert_eq!(counts(&world, gunner)[1], 400);
}

#[test]
fn who_is_told_to_be_within_range_is_served() {
    let mut world = yard(&[placed("post", "test:post", [60.0, 0.0], ""), placed("truck", "test:endless", [0.0, 0.0], "")]);
    let (post, height) = (id(&world, "post"), world.find("post").unwrap().position.y);
    let mut found = [0, 0];
    // Places around the truck in all directions, close to the limit.
    for i in 0..24 {
        let (sin, cos) = (i as f64 * 15.0).to_radians().sin_cos();
        for way in [42.0, 44.0, 45.0, 47.0] {
            put(&mut world, post, DVec3::new(way * sin, height, -way * cos), DVec3::ZERO);
            empty(&mut world, "post");
            // What began at the place before has ended by then.
            run(&mut world, 2.6, |_| {});
            let unit = world.get(post).unwrap();
            let (_, gap, range) = world.suppliers(unit, Goods::Ammunition).next().unwrap();
            assert_eq!(gap <= range, !world.services(unit).is_empty(), "{way} m at {} degrees, with {gap:.1} m between them", i * 15);
            found[usize::from(gap <= range)] += 1;
        }
    }
    assert!(found.iter().all(|n| *n > 10), "{found:?}");
}

#[test]
fn every_weapon_of_the_pack_can_be_filled_again() {
    let weapon = |c: &Component| matches!(c, Component::Launcher(_) | Component::Gun(_));
    let library = kazakiri_testing::library();
    let empty = library.units.iter().flat_map(|(id, u)| u.value.components.iter().filter(|(_, c)| weapon(c) && c.refill().is_none()).map(move |(name, _)| format!("{}.{name}", id.0)));
    assert_eq!(empty.collect::<Vec<_>>(), Vec::<String>::new());
}

#[test]
fn rocket_and_gun_crews_of_the_pack_get_everything_back() {
    // A howitzer that is set up is filled where it stands, and stays set up.
    let mut world = yard(&[placed("gun", "std:howitzer", [0.0, 0.0], "set_up = true"), placed("truck", "std:supply_truck", [25.0, 0.0], ""), placed("mender", "std:recovery_vehicle", [-25.0, 0.0], "")]);
    let gun = empty(&mut world, "gun");
    world.get_mut(gun).unwrap().health = 60.0;
    run(&mut world, 310.0, |_| {});
    let unit = world.get(gun).unwrap();
    assert!(unit.is_set_up() && unit.health == unit.kind.def.health && away(&world, gun, [0.0, 0.0]) < 1.0);
    assert_eq!([part(&world, gun, "gun"), part(&world, gun, "roof_gun")].map(|i| unit.equipment[i].count), [36, 500]);
    assert!((world.find("truck").unwrap().equipment[part(&world, id(&world, "truck"), "supply")].stock - 4.0).abs() < 1e-6);
}
