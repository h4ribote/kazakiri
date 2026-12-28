//! Ships under human command and under their automatic pilots: steering, shallow water, collisions and the hunt for targets.

mod support;

use kazakiri_data::unit::Motion;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::ship::ShipState;
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Drive, Event, Order, STEP, UnitId, World};
use support::*;

/// Large ship without any equipment, so that it knows only what a test shows it.
const FRIGATE: &str = "name = 'Frigate'\nclass = 'ship'\nhealth = 350\nsignature = { front = '800m2', side = '6000m2', rear = '1000m2' }\nmotion = { type = 'ship', length = '150m', beam = '18m', draft = '5m', center = [0, 4, 75], max_speed = '31kt', response = '110s', turning_radius = '450m' }\n";

fn ship(name: &str, side: &str, start: &str, orders: &str) -> String {
    format!("[units.{name}]\nunit = 'test:frigate'\nside = '{side}'\nstart = {{ {start} }}\norders = {{ {orders} }}\n")
}

/// World on the open sea that has the ship above.
fn world(text: &str) -> World {
    on_map("name = 'Sea'\nsize = '1km'", text)
}

fn state(w: &World, id: UnitId) -> &ShipState {
    let MotionState::Ship(s) = &w.get(id).unwrap().motion else { panic!() };
    s
}

fn spec(w: &World, id: UnitId) -> kazakiri_data::unit::motion::Ship {
    let Motion::Ship(s) = &w.get(id).unwrap().kind.def.motion else { panic!() };
    s.clone()
}

/// Gives one order for the controls and runs on.
fn drive(w: &mut World, unit: UnitId, throttle: f64, turn: f64, seconds: f64) -> Vec<(f64, Event)> {
    w.step(&[Command { unit, order: Order::Drive(Drive { throttle, turn, brake: false }) }]);
    run(w, seconds - STEP, |_| {})
}

fn damage(events: &[(f64, Event)], id: UnitId) -> f64 {
    events.iter().filter_map(|(_, e)| if let Event::Damaged { unit, damage, .. } = e { (*unit == id).then_some(*damage) } else { None }).sum()
}

/// Shoal of the given depth, 3 km to the north.
fn shoal(depth: f64) -> String {
    format!("name = 'Shoal'\nsize = '20km'\n[layers.bank]\ntype = 'plateau'\nat = [0, 3000]\nradius = '1km'\nheight = '-{depth}m'\nblend = '300m'")
}

fn on_map(map: &str, text: &str) -> World {
    let mut library = library();
    add_unit(&mut library, "test:frigate", FRIGATE);
    let mole = "name = 'Mole'\nmodel = 'std:bunker'\nhealth = 5000\narmor = 300\njoint = '10m'\nsolids.stones = { at = [0, -6, 0], size = ['10m', '9m', '10m'] }";
    library.props.insert("test:mole".into(), kazakiri_testing::entry(mole));
    add_map(&mut library, "test:map", map);
    try_world(library, "test:map", text, 1).unwrap()
}

#[test]
fn speed_and_rudder_follow_the_orders_of_a_human() {
    let mut w = world(&ship("ship", "red", "at = [0, 0]", ""));
    let id = id(&w, "ship");
    let s = spec(&w, id);
    drive(&mut w, id, 0.5, 0.0, 400.0);
    assert!((state(&w, id).speed / *s.max_speed - 0.5).abs() < 0.01 && state(&w, id).heading.abs() < 1e-9);

    // The rudder needs time to move, and the ship then turns to the ordered side.
    drive(&mut w, id, 0.5, 1.0, 2.0);
    assert!((0.2..0.5).contains(&state(&w, id).helm), "rudder at {:.2}", state(&w, id).helm);
    drive(&mut w, id, 0.5, 1.0, 40.0);
    assert!(state(&w, id).helm == 1.0 && (0.3..3.0).contains(&state(&w, id).heading), "heading {:.2}", state(&w, id).heading);
    let right = state(&w, id).heading;
    drive(&mut w, id, 0.5, -0.5, 60.0);
    assert!(state(&w, id).helm == -0.5 && state(&w, id).heading < right, "heading {:.2} after {right:.2}", state(&w, id).heading);

    // Astern is slower, and the rudder works the other way around.
    drive(&mut w, id, -1.0, 0.0, 500.0);
    assert!((state(&w, id).speed / *s.max_speed + 1.0 / 3.0).abs() < 0.01, "{:.1} m/s", state(&w, id).speed);
    let (at, bow, before) = (w.get(id).unwrap().position, w.get(id).unwrap().forward(), state(&w, id).heading);
    drive(&mut w, id, -1.0, 1.0, 20.0);
    assert!((w.get(id).unwrap().position - at).dot(bow) < -50.0 && state(&w, id).heading < before, "goes backward with the bow to the left");
}

#[test]
fn a_human_may_steer_into_shallow_water_and_get_out_astern() {
    let run_aground = |throttle: f64| {
        let mut w = on_map(&shoal(2.0), &ship("ship", "red", "at = [0, 0], speed = '5m/s'", ""));
        let ship = id(&w, "ship");
        let (mut events, mut ways) = (vec![], vec![]);
        w.step(&[Command { unit: ship, order: Order::Drive(Drive { throttle, ..Drive::default() }) }]);
        for _ in 0..600 {
            ways.push((w.get(ship).unwrap().position.z, w.shoal(ship)));
            events.extend(run(&mut w, 1.0, |_| {}));
            if state(&w, ship).aground {
                break;
            }
        }
        (w, ship, events, ways)
    };
    let (mut w, ship, events, ways) = run_aground(0.8);
    let u = w.get(ship).unwrap();
    let bow = u.place(DVec3::NEG_Z * *spec(&w, ship).length / 2.0);
    assert!(state(&w, ship).aground && state(&w, ship).speed == 0.0, "it stops at once");
    assert!((w.terrain.ground(bow.x, bow.z) + *spec(&w, ship).draft).abs() < 0.1, "with the bow in {:.1} m of water", -w.terrain.ground(bow.x, bow.z));
    let hard = damage(&events, ship);
    assert!(hard > 30.0 && u.alive(), "damage {hard:.0}");

    // The warning names the way that was left, and comes before the last moment.
    let end = u.position.z;
    assert_eq!(ways[0].1, None, "nothing is ahead within the reach of the lookout");
    let warned: Vec<(f64, f64)> = ways.iter().filter_map(|(z, way)| Some((z - end, (*way)?))).collect();
    assert!(warned[0].0 > 1000.0, "the first warning comes {:.0} m before the shoal", warned[0].0);
    assert!(warned.iter().all(|(left, way)| (left - way).abs() < 1.5), "{warned:.0?}");

    // More steam does not help, does no further harm, and astern does.
    let place = u.position;
    let events = drive(&mut w, ship, 1.0, 1.0, 60.0);
    assert!(w.get(ship).unwrap().position.distance(place) < 0.01 && state(&w, ship).aground && damage(&events, ship) == 0.0);
    drive(&mut w, ship, -1.0, 0.0, 120.0);
    assert!(!state(&w, ship).aground && w.get(ship).unwrap().position.z > place.z + 200.0);

    let gentle = damage(&run_aground(0.2).2, ship);
    assert!(gentle > 0.0 && gentle < hard / 5.0, "{gentle:.1} instead of {hard:.0}");
}

#[test]
fn ships_pass_where_the_water_is_deep_enough() {
    let mut w = on_map(&shoal(6.0), &ship("ship", "red", "at = [0, 0], speed = '10m/s'", ""));
    let ship = id(&w, "ship");
    let events = drive(&mut w, ship, 1.0, 0.0, 400.0);
    assert!(w.get(ship).unwrap().position.z < -4500.0 && events.is_empty() && !state(&w, ship).aground);
}

/// Sea with some things on it.
fn port(things: &str) -> String {
    format!("name = 'Port'\nsize = '20km'\n{things}")
}

#[test]
fn a_ship_keeps_its_whole_hull_clear_of_moles_and_piers() {
    // The end of the mole and the corner of the pier lie beside the straight way, but within the beam of the ship.
    for (thing, [west, east]) in [("lines.a = { prop = 'test:mole', points = [[12, 2000], [30, 2000]] }", [7.0, 35.0]), ("objects.a = { unit = 'std:pier', at = [-14, 2000] }", [-22.0, -6.0])] {
        let text = ship("ship", "red", "at = [0, 0], speed = '20kt'", "route = 'north'") + "[routes.north]\npoints = [[0, 6000]]\nspeed = '20kt'\n";
        let mut w = on_map(&port(thing), &text);
        let id = id(&w, "ship");
        let mut aside = f64::MAX;
        let events = run(&mut w, 420.0, |w| {
            let at = w.get(id).unwrap().position;
            if (at.z + 2000.0).abs() < 75.0 {
                aside = aside.min((west - at.x).max(at.x - east));
            }
        });
        let u = w.get(id).unwrap();
        assert!(damage(&events, id) == 0.0 && u.position.z < -3000.0 && aside > 12.0, "{thing}: at {:.0}, {aside:.1} m from the middle of the ship", u.position);
    }
}

#[test]
fn piers_stop_ships() {
    let mut w = on_map(&port("objects.a = { unit = 'std:pier', at = [0, 600], heading = '90deg' }"), &ship("ship", "red", "at = [0, 0]", ""));
    let id = id(&w, "ship");
    let events = drive(&mut w, id, 0.4, 0.0, 200.0);
    let front = -w.get(id).unwrap().position.z + 75.0;
    assert!((590.0..592.5).contains(&front) && damage(&events, id) > 0.0, "the bow is at {front:.1} m");
}

#[test]
fn a_ship_without_room_ahead_goes_astern_and_turns() {
    // The bow lies closer to the shoal than the ship needs to turn away, and the goal is behind it.
    let text = ship("ship", "red", "at = [0, 1350], heading = '0deg'", "route = 'back'") + "[routes.back]\npoints = [[0, -3000]]\nspeed = '15kt'\n";
    let mut w = on_map(&shoal(2.0), &text);
    let id = id(&w, "ship");
    let events = run(&mut w, 1100.0, |_| {});
    let at = w.get(id).unwrap().position;
    assert!(damage(&events, id) == 0.0 && at.z > 1500.0, "at {at:.0}");
}

/// Sails the frigate along a route and returns how close its middle came to each point, and its place and speed at the end.
fn sail(map: &str, points: &[[f64; 2]], seconds: f64) -> (Vec<f64>, DVec3, f64) {
    let text = ship("ship", "red", "at = [0, -3000], speed = '12kt'", "route = 'way'") + &format!("[routes.way]\npoints = {points:?}\nspeed = '14kt'\n");
    let mut w = on_map(map, &text);
    let id = id(&w, "ship");
    let mut closest = vec![f64::MAX; points.len()];
    let events = run(&mut w, seconds, |w| {
        let at = w.get(id).unwrap().position;
        closest.iter_mut().zip(points).for_each(|(c, [east, north])| *c = c.min(at.distance(DVec3::new(*east, at.y, -north))));
    });
    assert!(damage(&events, id) == 0.0 && !state(&w, id).aground);
    (closest, w.get(id).unwrap().position, state(&w, id).speed)
}

#[test]
fn a_route_leads_a_ship_into_a_bay_and_out_again() {
    let bank = |name: &str, east: f64, north: f64| format!("[layers.{name}]\ntype = 'plateau'\nat = [{east}, {north}]\nradius = '1300m'\nheight = '-2m'\nblend = '200m'\n");
    let bay = format!("name = 'Bay'\nsize = '20km'\n{}{}{}", bank("west", -2100.0, 1500.0), bank("north", 0.0, 2900.0), bank("east", 2100.0, 1500.0));
    let (closest, end, speed) = sail(&bay, &[[0.0, 200.0], [0.0, 1100.0], [0.0, -3000.0]], 2400.0);
    assert!(closest[1] < 350.0, "stays {:.0} m away from the point in the bay", closest[1]);
    assert!(speed < 1.0 && end.distance(DVec3::new(0.0, end.y, 3000.0)) < 500.0, "ends at {end} with {speed:.1} m/s");
}

#[test]
fn a_ship_does_not_circle_around_a_point_inside_of_its_turn() {
    let (_, end, speed) = sail("name = 'Sea'\nsize = '20km'", &[[0.0, 0.0], [450.0, -300.0]], 1200.0);
    assert!(speed < 1.0 && end.z.abs() < 1200.0, "still sails with {speed:.1} m/s at {end}");
}

#[test]
fn the_automatic_pilot_takes_over_without_a_jolt() {
    let mut w = world(&ship("ship", "red", "at = [0, 0]", ""));
    let ship = id(&w, "ship");
    drive(&mut w, ship, 0.7, 0.0, 300.0);
    let before = state(&w, ship).clone();
    w.step(&[Command { unit: ship, order: Order::Release }]);
    run(&mut w, 60.0, |w| {
        let s = state(w, ship);
        assert!((s.heading - before.heading).abs() < 1e-6 && (s.speed - before.speed).abs() < 0.05, "{:.3} rad at {:.2} m/s", s.heading, s.speed);
    });

    // A ship that the human has run aground gets off by itself.
    let mut w = on_map(&shoal(2.0), &(self::ship("ship", "red", "at = [0, 0], speed = '10m/s'", "route = 'on'") + "[routes.on]\npoints = [[0, 6000]]\nspeed = '10m/s'"));
    let ship = id(&w, "ship");
    drive(&mut w, ship, 0.7, 0.0, 300.0);
    assert!(state(&w, ship).aground);
    w.step(&[Command { unit: ship, order: Order::Release }]);
    let events = run(&mut w, 1000.0, |_| {});
    let left = w.get(ship).unwrap().position.distance(DVec3::new(0.0, 4.0, -6000.0));
    assert!(damage(&events, ship) == 0.0 && left < 1500.0, "still {left:.0} m from the end of the route");
}

/// Overlap of two ships whose hulls lie parallel or at right angles to the axes.
fn overlap(w: &World, a: UnitId, b: UnitId) -> f64 {
    let half = |id| {
        let (s, f) = (spec(w, id), w.get(id).unwrap().forward());
        DVec3::new(f.x, 0.0, f.z).abs() * (*s.length / 2.0) + DVec3::new(f.z, 0.0, f.x).abs() * (*s.beam / 2.0)
    };
    let gap = (w.get(a).unwrap().position - w.get(b).unwrap().position).abs() - half(a) - half(b);
    -gap.x.max(gap.z)
}

#[test]
fn ships_push_each_other_apart_and_suffer_by_the_closing_speed() {
    // Rams the side of a ship at rest, meets one bow to bow, or runs into one from behind.
    let ram = |speed: f64, other: &str| {
        let mut w = world(&(ship("a", "red", &format!("at = [0, 0], speed = '{speed}m/s'"), "") + &ship("b", "red", other, "")));
        let (a, b) = (id(&w, "a"), id(&w, "b"));
        let mut deepest = 0.0f64;
        let mut all = vec![];
        let throttle = |w: &World, id| state(w, id).speed / *spec(w, id).max_speed;
        let orders = [a, b].map(|unit| Command { unit, order: Order::Drive(Drive { throttle: throttle(&w, unit), ..Drive::default() }) });
        w.step(&orders);
        for _ in 0..(60.0 / STEP) as usize {
            w.step(&[]);
            deepest = deepest.max(overlap(&w, a, b));
            all.extend(w.events().iter().map(|e| (w.time(), e.clone())));
        }
        let lost = [a, b].map(|unit| damage(&all, unit));
        (w, a, b, lost, deepest)
    };
    let (w, a, b, slow, deepest) = ram(5.0, "at = [0, 120], heading = '90deg'");
    assert!(deepest < 1.0, "the hulls overlap by {deepest:.2} m");
    assert!(state(&w, a).speed < 4.0 && w.get(b).unwrap().position.z < -122.0, "the ram pushes the other ship away");
    let (_, _, _, fast, deepest) = ram(15.0, "at = [0, 120], heading = '90deg'");
    assert!(deepest < 1.0 && slow[0] > 0.0 && slow[1] > 0.0);
    assert!((fast[0] / slow[0] - 9.0).abs() < 1.5 && (fast[1] / slow[1] - 9.0).abs() < 1.5, "{fast:.0?} instead of {slow:.0?}");

    let (w, a, b, meeting, _) = ram(10.0, "at = [0, 200], heading = '180deg', speed = '10m/s'");
    assert!(meeting.iter().all(|d| *d > 2.0 * fast[0].min(fast[1]) / 1.5), "both lose their way: {meeting:.0?}");
    assert!(state(&w, a).speed < 2.0 && state(&w, b).speed < 2.0);
    let (w, a, b, following, _) = ram(10.0, "at = [0, 160], speed = '7m/s'");
    assert!(following[0] < meeting[0] / 10.0 && w.get(b).unwrap().position.z < w.get(a).unwrap().position.z, "{following:.1?}");
}

#[test]
fn ships_that_touch_at_rest_do_no_harm() {
    let mut w = world(&(ship("a", "red", "at = [0, 0]", "") + &ship("b", "red", "at = [10, 40], heading = '5deg'", "")));
    let (a, b) = (id(&w, "a"), id(&w, "b"));
    let events = run(&mut w, 60.0, |_| {});
    let (p, q) = (w.get(a).unwrap().position, w.get(b).unwrap().position);
    assert!(events.is_empty() && (14.0..60.0).contains(&(q - p).x.abs()), "{p} and {q}");
    run(&mut w, 60.0, |_| {});
    assert!(w.get(a).unwrap().position.distance(p) < 0.5, "they come to rest");
}

/// Runs ships on their routes and returns the closest distance between any two hulls' middles and the damage of all.
fn convoy(text: &str, seconds: f64) -> (f64, f64, World) {
    let mut w = world(text);
    let ships: Vec<UnitId> = w.units().iter().filter(|u| matches!(u.motion, MotionState::Ship(_))).map(|u| u.id).collect();
    let mut closest = f64::MAX;
    let events = run(&mut w, seconds, |w| {
        for (i, a) in ships.iter().enumerate() {
            for b in &ships[i + 1..] {
                closest = closest.min(w.get(*a).unwrap().position.distance(w.get(*b).unwrap().position));
            }
        }
    });
    (closest, ships.iter().map(|s| damage(&events, *s)).sum(), w)
}

#[test]
fn friendly_ships_keep_clear_of_each_other() {
    let route = "[routes.round]\npoints = [[0, 6000], [5000, 6000], [5000, 0], [0, 0]]\nrepeat = true\nspeed = '18kt'\n";
    // Four ships that start at different places and speeds and share every point of a route.
    let places = ["at = [0, 0], speed = '18kt'", "at = [400, -300], speed = '5kt'", "at = [0, -700], speed = '25kt'", "at = [-300, 200]"];
    let ships: String = places.iter().enumerate().map(|(i, at)| ship(&format!("s{i}"), "red", at, "route = 'round'")).collect();
    let (closest, damage, w) = convoy(&(ships + route), 3600.0);
    assert!(damage == 0.0 && closest > 60.0, "damage {damage:.0}, as close as {closest:.0} m");
    assert!((0..4).all(|i| w.find(&format!("s{i}")).unwrap().velocity.length() > 2.0), "all go on");

    let routes = "[routes.north]\npoints = [[0, 20000]]\nspeed = '20kt'\n[routes.south]\npoints = [[0, -20000]]\nspeed = '20kt'\n[routes.west]\npoints = [[-20000, 3000]]\nspeed = '20kt'\n";
    let north = ship("a", "red", "at = [0, 0], speed = '20kt'", "route = 'north'");
    for other in [ship("b", "red", "at = [0, 6000], heading = '180deg', speed = '20kt'", "route = 'south'"), ship("b", "red", "at = [3000, 3000], heading = '270deg', speed = '20kt'", "route = 'west'"), ship("b", "red", "at = [0, 3000]", "")] {
        let (closest, damage, w) = convoy(&format!("{north}{other}{routes}"), 1000.0);
        assert!(damage == 0.0 && closest > 100.0, "damage {damage:.0}, as close as {closest:.0} m to {other}");
        assert!(w.find("a").unwrap().position.z < -8000.0, "it still gets on");
    }
}

/// Raider with missiles that reach 20 km, a target, and the distance between them over the time.
fn hunt(orders: &str, seen: f64, seconds: f64) -> (Vec<f64>, World, UnitId, UnitId) {
    let mut library = library();
    add_unit(&mut library, "test:frigate", FRIGATE);
    add_unit(&mut library, "test:raider", &format!("{FRIGATE}[components.tubes]\ntype = 'launcher'\nunit = 'test:dart'\ncount = 8\nagainst = ['ship']\nrange = ['4km', '20km']\ninterval = '9000s'\n[components.mortar]\ntype = 'launcher'\nunit = 'test:dart'\ncount = 8\nagainst = ['ship']\nrange = ['0km', '3km']\ninterval = '9000s'\n"));
    let text = format!("{}[routes.away]\npoints = [[-60000, 0]]\nspeed = '20kt'\n", ship("raider", "blue", "at = [0, 0]", orders).replace("test:frigate", "test:raider") + &ship("prey", "red", "at = [0, 32000], heading = '90deg', speed = '6m/s'", ""));
    let mut w = try_world(library, "test:sea", &text, 1).unwrap();
    let (raider, prey, blue) = (id(&w, "raider"), id(&w, "prey"), w.side("blue").unwrap());
    let mut ways = vec![];
    run(&mut w, seconds, |w| {
        if w.time() < seen {
            w.observe(blue, prey);
            w.get_mut(prey).unwrap().health = 350.0;
        }
        ways.push(w.get(raider).unwrap().position.distance(w.get(prey).unwrap().position));
    });
    (ways, w, raider, prey)
}

#[test]
fn a_ship_only_hunts_with_weapons_that_fire_without_a_human() {
    let gun = "[components.gun]\ntype = 'gun'\nrange = '3km'\nrate = 4\nrounds = 400\nspeed = '900m/s'\ndamage = 1\nspread = '0.3deg'\nburst = '1s'\nturret = {}\n";
    let control = "[components.gunner]\ntype = 'fire_control'\nweapons = ['gun']\nengages = ['ship']\nreaction = '2s'\n";
    let way = |weapons: String| {
        let mut library = library();
        add_unit(&mut library, "test:frigate", FRIGATE);
        add_unit(&mut library, "test:raider", &format!("{FRIGATE}{weapons}"));
        let text = ship("raider", "blue", "at = [0, 0]", "attack = ['prey']").replace("test:frigate", "test:raider") + &ship("prey", "red", "at = [0, 9000]", "");
        let mut w = try_world(library, "test:sea", &text, 1).unwrap();
        let (raider, prey, blue) = (id(&w, "raider"), id(&w, "prey"), w.side("blue").unwrap());
        run(&mut w, 300.0, |w| _ = w.observe(blue, prey));
        w.get(raider).unwrap().position.with_y(0.0).length()
    };
    assert!(way(format!("{gun}{control}")) > 1500.0);
    assert!(way(gun.into()) < 10.0, "nobody fires a gun without a fire control");
}

#[test]
fn a_ship_without_a_route_hunts_its_target() {
    let (ways, w, raider, _) = hunt("attack =['prey']", 1e9, 3600.0);
    let arrived = ways.iter().position(|d| *d < 17_000.0).expect("closes in");
    assert!((arrived as f64) * STEP < 1300.0, "after {:.0} s", arrived as f64 * STEP);
    assert!(ways[arrived..].iter().all(|d| (12_000.0..19_500.0).contains(d)), "stays in range");
    assert!(w.get(raider).unwrap().velocity.length() > 5.0);
    // The launch follows as soon as the target is within reach.
    assert!(w.get(raider).unwrap().equipment[part(&w, raider, "tubes")].count < 8);

    // A route comes first, and without an order nothing happens.
    let (_, w, raider, _) = hunt("attack =['prey'], route = 'away'", 1e9, 600.0);
    assert!(w.get(raider).unwrap().position.x < -4000.0);
    let (_, w, raider, _) = hunt("", 1e9, 600.0);
    assert!(w.get(raider).unwrap().velocity.length() < 0.1);
    let (_, w, raider, _) = hunt("attack =['prey']", 0.0, 600.0);
    assert!(w.get(raider).unwrap().velocity.length() < 0.1, "a target that nobody has ever seen is not hunted");
}

#[test]
fn a_lost_target_is_searched_where_it_was_last_seen() {
    let (_, w, raider, prey) = hunt("attack =['prey']", 30.0, 3000.0);
    let last = DVec3::new(6.0 * 30.0, 0.0, -32_000.0);
    let u = w.get(raider).unwrap();
    assert!(u.position.with_y(0.0).distance(last) < 2500.0, "{:.0} m from the last place", u.position.with_y(0.0).distance(last));
    assert!(w.get(prey).unwrap().position.with_y(0.0).distance(last) > 15_000.0 && u.velocity.length() > 5.0);
}
