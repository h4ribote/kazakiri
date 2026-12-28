//! Landing ships that run onto beaches, hovercraft that go on over land, and what they set ashore there.

mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::motion::Ship;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::ship::{Flaw, ShipState};
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Drive, Event, Order, UnitId, World};
use support::*;

const SHIPS: [&str; 3] = ["std:landing_ship", "std:red_landing_ship", "std:landing_craft"];

/// Land in the north whose shore rises with about the given share.
fn shore(slope: f64) -> String {
    let blend = 120.0 / slope;
    format!("name = 'Shore'\nsize = '40km'\ndepth = '40m'\n[layers.land]\ntype = 'plateau'\nat = [0, 9000]\nradius = '6km'\nheight = '40m'\nblend = '{blend}m'\n")
}

fn placed(name: &str, kind: &str, start: &str, more: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = 'blue'\nstart = {{ {start} }}\n{more}\n")
}

fn on_map(map: &str, text: &str) -> Result<World, String> {
    let mut library: Library = library();
    add_map(&mut library, "test:map", map);
    try_world(library, "test:map", text, 1)
}

/// Distance to the north at which the sea ends.
fn waterline(world: &World) -> f64 {
    (0..90_000).map(|i| i as f64 * 0.1).find(|north| world.terrain.ground(0.0, -north) > 0.0).expect("there is land in the north")
}

/// World with a ship of the player before the shore, with its bow to the north and a tank on board.
fn before(map: &str, ship: &str, distance: f64) -> (World, UnitId, f64) {
    let line = waterline(&on_map(map, "").unwrap());
    let units = placed("player", ship, &format!("at = [0, {}]", line - distance), "") + &placed("tank", "std:tank", "aboard = 'player'", "");
    let world = on_map(map, &units).unwrap();
    let id = id(&world, "player");
    (world, id, line)
}

fn state(world: &World, ship: UnitId) -> &ShipState {
    let MotionState::Ship(state) = &world.get(ship).unwrap().motion else { panic!("not a ship") };
    state
}

fn spec(world: &World, ship: UnitId) -> Ship {
    let Motion::Ship(spec) = &world.get(ship).unwrap().kind.def.motion else { panic!("not a ship") };
    spec.clone()
}

/// Goes ahead at a speed until the ship stops on the ground, or for a time.
fn go(world: &mut World, ship: UnitId, speed: f64, seconds: f64) -> Vec<Event> {
    let throttle = speed / *spec(world, ship).max_speed;
    let throttle = if speed < 0.0 { 3.0 * throttle } else { throttle };
    let end = world.time() + seconds;
    let mut events = vec![];
    while world.time() < end && (speed < 0.0 || !state(world, ship).aground && !state(world, ship).beached) {
        world.step(&[Command { unit: ship, order: Order::Drive(Drive { throttle, turn: 0.0, brake: false }) }]);
        events.extend_from_slice(world.events());
    }
    events
}

/// Lies still, with one order at the beginning.
fn rest(world: &mut World, ship: UnitId, order: Option<Order>, seconds: f64) -> Vec<Event> {
    let mut commands = vec![Command { unit: ship, order: Order::Drive(Drive::default()) }];
    commands.extend(order.map(|order| Command { unit: ship, order }));
    let end = world.time() + seconds;
    let mut events = vec![];
    while world.time() < end {
        world.step(&std::mem::take(&mut commands));
        events.extend_from_slice(world.events());
    }
    events
}

fn is_hurt(events: &[Event], id: UnitId) -> bool {
    events.iter().any(|e| matches!(e, Event::Damaged { unit, .. } if *unit == id))
}

#[test]
fn a_tank_gets_ashore_from_every_landing_ship_on_every_good_beach() {
    for (ship, slope) in SHIPS.into_iter().flat_map(|s| [0.06, 0.1, 0.16].map(|slope| (s, slope))) {
        let (mut w, player, line) = before(&shore(slope), ship, 400.0);
        let what = format!("{ship} at {slope}");
        // The survey tells beforehand where the ship will lie.
        let mut told = None;
        while told.is_none() {
            go(&mut w, player, 3.0, 5.0);
            assert!(!state(&w, player).beached, "{what} is told nothing of the shore");
            told = w.landfall(player).map(|l| (l, w.get(player).unwrap().position));
        }
        let (landfall, from) = told.unwrap();
        assert_eq!(landfall.flaw, None, "{what}");
        let events = go(&mut w, player, 3.0, 600.0);
        assert!(state(&w, player).beached && !state(&w, player).aground && !is_hurt(&events, player), "{what} lies unharmed on the beach");
        let way = w.get(player).unwrap().position.distance(from);
        assert!((way - landfall.way).abs() < 1.0, "{what} lies after {way:.1} m instead of {:.1} m", landfall.way);

        // More steam changes nothing.
        let at = w.get(player).unwrap().position;
        w.step(&[Command { unit: player, order: Order::Drive(Drive { throttle: 1.0, turn: 0.5, brake: false }) }]);
        run(&mut w, 20.0, |_| {});
        assert!(w.get(player).unwrap().position.distance(at) < 0.1, "{what} stays where it is");

        let events = rest(&mut w, player, Some(Order::Unload(None)), 40.0);
        assert!(events.iter().any(|e| matches!(e, Event::Unloaded { by, .. } if *by == player)), "{what} sets the tank down");
        let tank = w.find("tank").unwrap();
        let end = w.get(player).unwrap().position.z - *spec(&w, player).length / 2.0;
        assert!(tank.position.z < end + 2.0 && tank.position.z > end - 40.0, "{what}: the tank stands {:.0} m before the bow", end - tank.position.z);
        let depth = -w.terrain.ground(tank.position.x, tank.position.z);
        assert!(depth < 1.4, "{what}: the tank stands in {depth:.1} m of water");

        // Astern it gets off again.
        let events = go(&mut w, player, -2.0, 150.0);
        assert!(!state(&w, player).beached && !is_hurt(&events, player) && w.get(player).unwrap().position.z > -line + *spec(&w, player).length / 2.0 + 60.0, "{what} gets off the beach");
    }
}

#[test]
fn a_ship_that_is_too_fast_or_not_made_for_it_is_hurt() {
    for (ship, speed, lands) in [("std:landing_ship", 2.8, true), ("std:landing_ship", 8.0, false), ("std:patrol_boat", 2.8, false)] {
        let line = waterline(&on_map(&shore(0.1), "").unwrap());
        let mut w = on_map(&shore(0.1), &placed("player", ship, &format!("at = [0, {}], speed = '{speed}m/s'", line - 500.0), "")).unwrap();
        let player = id(&w, "player");
        let events = go(&mut w, player, speed, 600.0);
        assert_eq!((state(&w, player).beached, state(&w, player).aground, is_hurt(&events, player)), (lands, !lands, !lands), "{ship} at {speed} m/s");
    }
}

#[test]
fn a_flat_beach_keeps_the_cargo_of_a_deep_ship_on_board() {
    // The small boat gets near enough even there.
    for (ship, flaw) in [("std:landing_ship", Some(Flaw::Deep)), ("std:landing_craft", None)] {
        let (mut w, player, _) = before(&shore(0.02), ship, 500.0);
        go(&mut w, player, 3.0, 600.0);
        let found = w.landfall(player).expect("it touches the ground");
        assert_eq!((found.flaw, state(&w, player).beached), (flaw, true), "{ship} in {:.1} m of water", found.depth);
        let events = rest(&mut w, player, Some(Order::Unload(None)), 40.0);
        let refused = events.iter().any(|e| matches!(e, Event::Refused { reason: Refusal::NoExit, .. }));
        assert_eq!((refused, w.find("tank").is_some()), (flaw.is_some(), flaw.is_none()), "{ship}");
    }
}

/// Orders to land on the shore in the north with vehicles that drive inland, and to go elsewhere afterwards.
fn convoy(ship: &str, map: &str, stays: bool) -> (World, UnitId, f64) {
    let line = waterline(&on_map(map, "").unwrap());
    let vehicles = if ship == "std:landing_craft" { 1 } else { 3 };
    let mut text = placed("ship", ship, &format!("at = [-1500, {}], heading = '100deg', speed = '4m/s'", line - 2500.0), &format!("orders = {{ beach = {{ at = [0, {line}], heading = '0deg', stays = {stays} }}, route = 'away' }}"));
    for i in 0..vehicles {
        text += &placed(&format!("tank_{i}"), "std:tank", "aboard = 'ship'", &format!("orders = {{ route = 'inland_{i}' }}"));
        text += &format!("[routes.inland_{i}]\npoints = [[{}, {}]]\nspeed = '8m/s'\n", i as f64 * 40.0 - 40.0, line + 300.0);
    }
    text += &format!("[routes.away]\npoints = [[3000, {}]]\nspeed = '5m/s'\n", line - 3000.0);
    let world = on_map(map, &text).unwrap();
    let ship = id(&world, "ship");
    (world, ship, line)
}

#[test]
fn captains_land_everything_and_leave_the_beach() {
    for ship in SHIPS {
        let (mut w, boat, line) = convoy(ship, &shore(0.1), false);
        let count = w.get(boat).unwrap().cargo.len();
        let mut landed = None;
        let events = run(&mut w, 2400.0, |w| {
            if landed.is_none() && state(w, boat).beached {
                landed = Some(w.get(boat).unwrap().position);
            }
        });
        let at = landed.unwrap_or_else(|| panic!("{ship} never lies on the beach, but at {}", w.get(boat).unwrap().position));
        assert!(at.x.abs() < 25.0, "{ship} lies {:.0} m beside its place", at.x);
        assert!(!events.iter().any(|(_, e)| matches!(e, Event::Damaged { .. })), "{ship} harms nobody");
        let ashore = |i: usize| w.find(&format!("tank_{i}")).is_some_and(|t| -t.position.z > line + 200.0);
        assert!((0..count).all(ashore), "{ship}: every tank follows its route");
        let end = w.get(boat).unwrap();
        assert!(-end.position.z < line - 1000.0 && !state(&w, boat).beached && !end.equipment[part(&w, boat, "vehicles")].on, "{ship} goes on with a closed ramp, at {}", end.position);
    }
}

#[test]
fn a_ship_with_the_order_to_stay_remains_on_the_beach() {
    let (mut w, boat, _) = convoy("std:landing_craft", &shore(0.1), true);
    run(&mut w, 1500.0, |_| {});
    let hold = part(&w, boat, "vehicles");
    assert!(state(&w, boat).beached && w.get(boat).unwrap().cargo.is_empty() && w.get(boat).unwrap().equipment[hold].on);
}

#[test]
fn a_captain_who_lies_straight_before_the_beach_goes_straight_on() {
    let line = waterline(&on_map(&shore(0.1), "").unwrap());
    let text = placed("ship", "std:landing_ship", &format!("at = [0, {}], speed = '2m/s'", line - 230.0), &format!("orders = {{ beach = {{ at = [0, {line}], heading = '0deg', stays = true }} }}"));
    let mut w = on_map(&shore(0.1), &text).unwrap();
    let boat = id(&w, "ship");
    run(&mut w, 150.0, |_| {});
    assert!(state(&w, boat).beached, "at {}", w.get(boat).unwrap().position);
}

/// Flat land behind a gentle beach, with a steep hill farther inland.
fn plain() -> String {
    "name = 'Plain'\nsize = '40km'\ndepth = '6m'\n[layers.land]\ntype = 'plateau'\nat = [0, 9000]\nradius = '6km'\nheight = '5m'\nblend = '500m'\n[layers.hill]\ntype = 'plateau'\nat = [0, 5000]\nradius = '200m'\nheight = '90m'\nblend = '250m'\n".into()
}

#[test]
fn a_hovercraft_goes_on_over_flat_land_until_a_slope_stops_it() {
    let (mut w, player, line) = before(&plain(), "std:red_landing_craft", 600.0);
    // Highest speed over water, and the speed far inland, where the boat has got slower.
    let mut speeds = [0.0f64; 2];
    let mut lowest = f64::INFINITY;
    let events = {
        let mut events = vec![];
        for _ in 0..200 {
            events.extend(go(&mut w, player, 25.0, 1.0));
            let unit = w.get(player).unwrap();
            let ground = w.terrain.ground(unit.position.x, unit.position.z);
            let speed = state(&w, player).speed;
            speeds[0] = speeds[0].max(speed);
            if speeds[1] == 0.0 && -unit.position.z > line + 550.0 {
                speeds[1] = speed;
            }
            lowest = lowest.min(unit.position.y - unit.kind.center.y - ground.max(0.0));
        }
        events
    };
    let unit = w.get(player).unwrap();
    assert!(-unit.position.z > line + 500.0 && state(&w, player).aground, "it comes far inland, to {}", unit.position);
    let top = w.terrain.ground(unit.position.x, unit.position.z - 40.0);
    assert!(top > 6.0 && unit.position.y < 25.0, "and ends at the foot of the hill, at {}", unit.position);
    assert!(speeds[0] > 20.0 && (12.0..19.0).contains(&speeds[1]), "{speeds:?} over water and land");
    assert!(lowest > -1.0, "the skirt never digs into the ground: {lowest:.1} m");
    assert!(is_hurt(&events, player), "a hovercraft that runs into a hill at full speed is hurt");

    // There it settles as soon as the ramp comes down, and sets the tank down on dry land.
    let events = go(&mut w, player, -6.0, 25.0);
    assert!(!is_hurt(&events, player));
    rest(&mut w, player, None, 30.0);
    let high = w.get(player).unwrap().position.y;
    rest(&mut w, player, Some(Order::Unload(None)), 30.0);
    let sunk = high - w.get(player).unwrap().position.y;
    assert!((0.6..0.9).contains(&sunk) && w.get(player).unwrap().input("lift") == Some(0.0), "it settles by {sunk:.2} m");
    let tank = w.find("tank").expect("the tank has left");
    assert!(tank.position.y > 4.0);
    // The tank stands in its way now, but not behind it.
    let at = w.get(player).unwrap().position;
    go(&mut w, player, 5.0, 20.0);
    assert!(w.get(player).unwrap().position.distance(at) < 6.0, "the tank stops it after {:.0} m", w.get(player).unwrap().position.distance(at));
    go(&mut w, player, -6.0, 40.0);
    assert!(w.get(player).unwrap().position.z > at.z + 50.0, "it leaves astern");
}

#[test]
fn a_hovercraft_slides_through_its_turns() {
    let slip = |ship: &str| {
        let mut w = on_map("name = 'Sea'\nsize = '1km'", &placed("player", ship, "at = [0, 0], speed = '15m/s'", "")).unwrap();
        let player = id(&w, "player");
        w.step(&[Command { unit: player, order: Order::Drive(Drive { throttle: 15.0 / *spec(&w, player).max_speed, turn: 1.0, brake: false }) }]);
        run(&mut w, 25.0, |_| {});
        let unit = w.get(player).unwrap();
        unit.velocity.angle_between(unit.forward().with_y(0.0)).to_degrees()
    };
    assert!(slip("std:red_landing_craft") > 5.0 && slip("std:red_boat") < 1.0);
}

#[test]
fn a_hovercraft_lands_by_order_and_returns_to_the_sea() {
    let line = waterline(&on_map(&plain(), "").unwrap());
    let place = line + 250.0;
    let text = placed("ship", "std:red_landing_craft", &format!("at = [-800, {}], heading = '40deg'", line - 1500.0), &format!("orders = {{ beach = {{ at = [0, {place}], heading = '0deg' }}, route = 'away' }}"))
        + &placed("tank", "std:tank", "aboard = 'ship'", &format!("orders = {{ route = 'inland' }}\n[routes.inland]\npoints = [[60, {}]]\nspeed = '8m/s'\n[routes.away]\npoints = [[1500, {}]]\nspeed = '10m/s'", place + 200.0, line - 1500.0));
    let mut w = on_map(&plain(), &text).unwrap();
    let boat = id(&w, "ship");
    let mut set_down = None;
    let events = run(&mut w, 900.0, |w| {
        if set_down.is_none() && w.find("tank").is_some() {
            set_down = w.get(boat).map(|b| b.position);
        }
    });
    let at = set_down.expect("the tank is set down");
    assert!((-at.z - place).abs() < 20.0 && at.x.abs() < 15.0, "at {at} instead of {place:.0} m to the north");
    assert!(!is_hurt(&events.into_iter().map(|e| e.1).collect::<Vec<_>>(), boat));
    assert!(-w.get(boat).unwrap().position.z < line - 500.0, "the boat is at sea again");
}

#[test]
fn beaches_are_checked_when_the_mission_is_loaded() {
    let mistakes = |map: &str, ship: &str, beach: &str| {
        let mut library = library();
        add_map(&mut library, "test:map", map);
        let text = placed("ship", ship, "at = [0, -3000]", &format!("orders.beach = {{ {beach} }}")) + &placed("tank", "std:tank", "aboard = 'ship'", "");
        let id = mission(&mut library, "test:map", &text);
        let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
        let entry = &library.maps[&"test:map".into()];
        let terrain = kazakiri_terrain::Terrain::new(entry, &library).unwrap();
        let found = kazakiri_sim::places::check(&library, &kinds, &library.missions[&id].value, &terrain, &|_| false);
        found.into_iter().map(|(item, message)| format!("{item}: {message}")).filter(|m| m.starts_with("units.ship")).collect::<Vec<_>>().join("\n")
    };
    let [line, far] = [0.1, 0.02].map(|slope| waterline(&on_map(&shore(slope), "").unwrap()));
    let good = format!("at = [0, {line}], heading = '0deg'");
    assert_eq!(mistakes(&shore(0.1), "std:landing_ship", &good), "");
    let flat = mistakes(&shore(0.02), "std:landing_ship", &format!("at = [0, {}], heading = '0deg'", far - 40.0));
    assert!(flat.contains("units.ship.orders.beach") && flat.contains("m deep, too deep for what it carries"), "{flat}");
    let away = mistakes(&shore(0.1), "std:landing_ship", "at = [0, 0], heading = '0deg'");
    assert!(away.contains("meets no shore"), "{away}");
    let steep = mistakes(&plain(), "std:red_landing_craft", "at = [0, 4900], heading = '0deg'");
    assert!(steep.contains("is too steep"), "{steep}");
    let hall = shore(0.1) + &format!("[objects.hall]\nprop = 'std:warehouse'\nat = [0, {}]\n", line + 8.0);
    let blocked = mistakes(&hall, "std:landing_ship", &good);
    assert!(blocked.contains("something stands in the way"), "{blocked}");
}

#[test]
fn the_bow_slides_up_onto_the_beach() {
    let (mut w, player, _) = before(&shore(0.1), "std:landing_craft", 200.0);
    go(&mut w, player, 2.5, 300.0);
    rest(&mut w, player, None, 6.0);
    let rise = (w.get(player).unwrap().attitude * DVec3::NEG_Z).y;
    assert!((0.01..0.05).contains(&rise), "{rise}");
}
