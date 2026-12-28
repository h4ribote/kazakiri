//! Automatic landings on airfields, by orders and for humans who hand their aircraft over.

mod support;

use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::pilot::Field;
use kazakiri_sim::{Command, Controls, Course, Event, Order, UnitId, Way, World};
use support::*;

/// Two airfields on a plain: a long runway to the north, and a short one in the east.
const PLAIN: &str = "name = 'Plain'\nsize = '80km'\nlayers.field = { type = 'plateau', at = [0, 0], radius = '25km', height = '20m', blend = '1km' }\nairfields.home = { name = 'Home', at = [0, 0], heading = '0deg', length = '2600m', elevation = '20m' }\nairfields.strip = { name = 'Strip', at = [9000, 0], heading = '90deg', length = '700m', width = '30m', elevation = '20m' }";

/// Everything with wheels and wings, with a speed at which it flies.
const FLEET: [(&str, f64); 4] = [("std:interceptor", 200.0), ("std:drone", 45.0), ("test:trainer", 130.0), ("test:freighter", 150.0)];

fn plain(text: &str) -> World {
    let mut library = library();
    add_map(&mut library, "test:plain", PLAIN);
    try_world(library, "test:plain", text, 1).unwrap()
}

fn unit(name: &str, kind: &str, start: &str, orders: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = 'blue'\nstart = {start}\norders = {{ {orders} }}\n")
}

fn air(at: [f64; 2], heading: f64, altitude: f64, speed: f64) -> String {
    format!("{{ at = {at:?}, heading = '{heading}deg', altitude = '{altitude}m', speed = '{speed}m/s' }}")
}

/// Runs until all units stand, and gives the time at which each of them first stood on the runway.
fn land_all(w: &mut World, units: &[UnitId], longest: f64) -> Vec<Option<f64>> {
    let mut stood = vec![None; units.len()];
    let mut before = vec![DVec3::ZERO; units.len()];
    run(w, longest, |w| {
        for (i, id) in units.iter().enumerate() {
            let u = w.get(*id).unwrap_or_else(|| panic!("unit {i} is gone"));
            let s = u.flight().unwrap();
            assert!(s.crash.is_none(), "unit {i} breaks at {:.0} after {:.0} s: {:?}", u.position, w.time(), s.crash);
            // The gear breaks at more than twice this speed.
            assert!(!s.on_wheels || before[i].y > -3.0, "unit {i} touches down with {:.1} m/s at {:.0}", before[i].y, u.position);
            before[i] = u.velocity;
            if s.on_wheels && u.velocity.length() < 0.4 && w.terrain.strips.iter().any(|s| s.on_runway(u.position.x, u.position.z)) {
                stood[i].get_or_insert(w.time());
            }
        }
    });
    stood
}

#[test]
fn every_aircraft_lands_from_every_side_and_clears_the_runway() {
    for (kind, speed) in FLEET {
        for (at, heading, altitude) in [([0.0, -15_000.0], 0.0, 900.0), ([6000.0, 3000.0], 200.0, 1500.0), ([-2000.0, 500.0], 20.0, 400.0)] {
            let mut w = plain(&unit("bird", kind, &air(at, heading, altitude, speed), "land = 'home'"));
            let bird = id(&w, "bird");
            let stood = land_all(&mut w, &[bird], 900.0);
            let u = w.get(bird).unwrap();
            let strip = w.terrain.strip("home").unwrap();
            assert!(stood[0].is_some(), "{kind} from {at:?} never stood on the runway: at {:.0} with {:.0} m/s, {:?}", u.position, u.velocity.length(), u.approach());
            assert!(!strip.on_runway(u.position.x, u.position.z) && strip.outside(u.position.x, u.position.z) == 0.0 && u.velocity.length() < 0.1, "{kind} from {at:?} blocks the runway at {:.0}, {:?}", u.position, u.approach());
        }
    }
}

#[test]
fn aircraft_land_on_the_airfields_of_the_pack() {
    let library = library();
    let mut landings = 0;
    for (map, entry) in library.maps.iter().filter(|(id, _)| id.to_string().starts_with("std:")) {
        for (field, airfield) in &entry.value.airfields {
            let kind = if *airfield.length > 2000.0 { "std:interceptor" } else { "std:drone" };
            let speed = if *airfield.length > 2000.0 { 200.0 } else { 45.0 };
            for (east, north) in [(9000.0, 5000.0), (-8000.0, -7000.0)] {
                let at = [airfield.at.east + east, airfield.at.north + north];
                let text = unit("bird", kind, &air(at, 45.0, 1800.0, speed), &format!("land = '{field}'"));
                let mut w = try_world(self::library(), &map.to_string(), &text, 1).unwrap();
                let bird = id(&w, "bird");
                let stood = land_all(&mut w, &[bird], 1000.0);
                let u = w.get(bird).unwrap();
                assert!(stood[0].is_some(), "{kind} on {map}, {field}: at {:.0}, {:?}", u.position, u.approach());
                landings += 1;
            }
        }
    }
    assert!(landings >= 8, "{landings} landings");
}

#[test]
fn aircraft_take_turns() {
    let text: String = (0..3).map(|i| unit(&format!("bird_{i}"), "std:interceptor", &air([-3000.0 + 1500.0 * i as f64, -14_000.0], 0.0, 1000.0, 200.0), "land = 'home'")).collect();
    let mut w = plain(&text);
    let birds = [0, 1, 2].map(|i| id(&w, &format!("bird_{i}")));
    let stood = land_all(&mut w, &birds, 1500.0);
    let mut times: Vec<f64> = stood.iter().map(|t| t.unwrap_or_else(|| panic!("{stood:?}"))).collect();
    times.sort_by(f64::total_cmp);
    assert!(times.windows(2).all(|t| t[1] - t[0] > 20.0), "{times:?}");
}

#[test]
fn it_lands_past_an_aircraft_that_stands_on_the_runway() {
    let mut w = plain(&[unit("parked", "test:trainer", "{ runway = 'home' }", ""), unit("bird", "test:trainer", &air([0.0, -12_000.0], 0.0, 700.0, 130.0), "land = 'home'")].concat());
    let (parked, bird) = (id(&w, "parked"), id(&w, "bird"));
    let mut nearest = f64::MAX;
    run(&mut w, 600.0, |w| nearest = nearest.min(w.get(bird).unwrap().position.distance(w.get(parked).unwrap().position)));
    let (u, p) = (w.get(bird).unwrap(), w.get(parked).unwrap());
    assert!(u.grounded() && u.flight().unwrap().crash.is_none() && u.velocity.length() < 0.1 && p.alive(), "at {:.0}, {:?}", u.position, u.approach());
    assert!(nearest > 12.0, "came as near as {nearest:.0} m");
}

#[test]
fn little_fuel_ends_a_patrol() {
    let route = "[routes.patrol]\npoints = [[9000, 9000], [-9000, 9000]]\nspeed = '180m/s'\nrepeat = true\n";
    let landed = |share: f64, land: &str| {
        let mut w = plain(&[unit("bird", "std:interceptor", &air([0.0, 9000.0], 90.0, 1500.0, 200.0), &format!("route = 'patrol'{land}")), route.into()].concat());
        let bird = id(&w, "bird");
        let kazakiri_sim::unit::MotionState::Aircraft(state) = &mut w.get_mut(bird).unwrap().motion else { panic!("an aircraft is expected") };
        state.fuel *= share;
        land_all(&mut w, &[bird], 420.0)[0].is_some()
    };
    assert!(landed(0.1, ", land = 'home'"));
    assert!(!landed(1.0, ", land = 'home'") && !landed(0.1, ""), "nothing else ends the patrol");
}

#[test]
fn it_goes_home_after_the_attack_and_the_escape() {
    let ship = "[units.ship]\nunit = 'std:target_hulk'\nside = 'red'\nstart = { at = [0, 34000] }\n";
    let mut w = plain(&[unit("bird", "std:interceptor", &air([0.0, 6000.0], 0.0, 1000.0, 230.0), "attack = ['ship'], land = 'home'"), ship.into()].concat());
    let bird = id(&w, "bird");
    let mut launched = None;
    let events = run(&mut w, 900.0, |w| {
        let side = w.side("blue").unwrap();
        let ship = w.find("ship").map(|s| s.id);
        ship.and_then(|s| w.observe(side, s));
        if w.events().iter().any(|e| matches!(e, Event::Launched { by, .. } if *by == bird)) {
            launched.get_or_insert(w.time());
        }
    });
    assert!(!events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit, .. } if *unit == bird)));
    let u = w.get(bird).unwrap();
    assert!(launched.is_some() && u.grounded() && w.terrain.strip("home").unwrap().outside(u.position.x, u.position.z) == 0.0, "launched at {launched:?}, now at {:.0}, {:?}", u.position, u.approach());
}

#[test]
fn a_fighter_starts_for_a_hunt_and_comes_home_when_he_has_had_enough() {
    let hunt = "hunt = { classes = ['aircraft'], zone = 'field' }, land = 'home'";
    let zone = "[zones.field]\nat = [0, 0]\nradius = '30km'\n";
    let mut w = plain(&[unit("bird", "std:interceptor_air", "{ runway = 'home' }", hunt), zone.into()].concat());
    let bird = id(&w, "bird");
    run(&mut w, 240.0, |_| {});
    let u = w.get(bird).unwrap();
    assert!(!u.grounded() && u.position.y > 400.0 && u.approach().is_none(), "at {:.0}, {:?}", u.position, u.approach());
    // Neither an enemy nor an empty tank sends him home, but damage does.
    w.get_mut(bird).unwrap().health *= 0.4;
    assert!(land_all(&mut w, &[bird], 700.0)[0].is_some());
}

#[test]
fn new_orders_lead_back_to_the_runway_and_into_the_air() {
    let text = [unit("bird", "test:trainer", &air([0.0, -9000.0], 0.0, 600.0, 130.0), "land = 'home'"), "[routes.out]\npoints = [[0, 15000]]\nspeed = '150m/s'\n[triggers.again]\nwhen = { landed = { unit = 'bird', airfield = 'home' } }\ndelay = '90s'\ndo = [{ order = { unit = 'bird', orders = { route = 'out' } } }]\n".into()].concat();
    let mut w = plain(&text);
    let bird = id(&w, "bird");
    let (mut lifted, mut stood) = (None, false);
    run(&mut w, 900.0, |w| {
        let u = w.get(bird).unwrap();
        assert!(u.flight().unwrap().crash.is_none(), "breaks at {:.0} after {:.0} s", u.position, w.time());
        stood |= u.grounded() && u.velocity.length() < 0.1;
        if stood && !u.grounded() {
            lifted.get_or_insert(u.position);
        }
    });
    let lifted = lifted.expect("it takes off again");
    assert!(w.terrain.strip("home").unwrap().on_runway(lifted.x, lifted.z), "lifted off at {lifted:.0}");
    assert!(w.get(bird).unwrap().position.y > 400.0);
}

#[test]
fn a_human_hands_the_aircraft_over_and_takes_it_back() {
    let text = unit("player", "std:interceptor", &air([3000.0, -9000.0], 90.0, 800.0, 180.0), "").replace("orders = {  }\n", "");
    let mut w = plain(&text);
    let me = id(&w, "player");
    let ask = |w: &mut World, name: Option<&str>| {
        w.step(&[Command { unit: me, order: Order::Land(name.map(String::from)) }]);
        w.events().iter().find_map(|e| if let Event::Refused { reason, .. } = e { Some(*reason) } else { None })
    };
    assert_eq!(ask(&mut w, Some("strip")), Some(Refusal::NoRunway));
    assert!(w.get(me).unwrap().approach().is_none());
    // The nearest runway is too short, so that the other one is chosen.
    assert_eq!(ask(&mut w, None), None);
    let field = w.get(me).unwrap().approach().unwrap().field();
    assert!(matches!(field, Field::Strip(i) if w.terrain.strips[i].name == "home"), "{field:?}");
    w.step(&[Command { unit: me, order: Order::Fly(Controls { lever: 0.8, ..w.get(me).unwrap().controls.clone() }) }]);
    w.step(&[Command { unit: me, order: Order::Fly(Controls { lever: 0.8, gear: false, ..Controls::default() }) }]);
    assert!(w.get(me).unwrap().approach().is_none(), "the stick ends the landing");
    ask(&mut w, None);
    assert!(land_all(&mut w, &[me], 600.0)[0].is_some());
    let u = w.get(me).unwrap();
    assert!(u.manned && u.approach().unwrap().is_over() && w.terrain.strip("home").unwrap().on_runway(u.position.x, u.position.z), "it waits on the runway for the human");
}

#[test]
fn an_aircraft_on_the_approach_goes_straight_down_and_another_one_flies_around() {
    let player = |kind: &str, start: &str| unit("player", kind, start, "").replace("orders = {  }\n", "");
    // Largest angle between its way through the air and the line of the runway, until it stands there.
    let strays = |text: &str, line: DVec3| {
        let mut w = plain(text);
        let me = id(&w, "player");
        w.step(&[Command { unit: me, order: Order::Land(None) }]);
        let mut widest = 0.0f64;
        for _ in 0..600 {
            assert!(w.get(me).unwrap().crash().is_none(), "{text}: it breaks");
            if w.get(me).unwrap().grounded() && w.get(me).unwrap().velocity.length() < 0.4 {
                return widest;
            }
            run(&mut w, 1.0, |w| {
                let u = w.get(me).unwrap();
                widest = widest.max(if u.flies() { u.velocity.with_y(0.0).angle_between(line) } else { 0.0 });
            });
        }
        panic!("{text}: at {:.0}, {:?}", w.get(me).unwrap().position, w.get(me).unwrap().approach());
    };
    for (kind, distance) in [("std:interceptor", 3), ("std:interceptor", 5), ("test:trainer", 3), ("std:drone", 2)] {
        let widest = strays(&player(kind, &format!("{{ approach = {{ to = 'home', distance = '{distance}km' }} }}")), DVec3::NEG_Z);
        assert!(widest < 0.1, "{kind} from {distance} km turns by {widest:.2}");
    }
    // From the other end the way down leads to the south.
    let south = |east: f64, north: f64, heading: f64, altitude: f64, speed: f64| strays(&player("std:interceptor", &air([east, north], heading, altitude, speed)), DVec3::Z);
    for (east, altitude, heading) in [(0.0, 230.0, 180.0), (150.0, 230.0, 184.0), (-150.0, 270.0, 178.0), (0.0, 170.0, 180.0)] {
        let widest = south(east, 5200.0, heading, altitude, 85.0);
        assert!(widest < 0.3, "from {east} at {altitude} m along {heading} it turns by {widest:.2}");
    }
    // Too high, too far beside the line, across it, too fast or too near.
    for (east, north, heading, altitude, speed) in [(0.0, 4000.0, 180.0, 700.0, 85.0), (900.0, 4000.0, 180.0, 170.0, 85.0), (0.0, 4000.0, 140.0, 170.0, 85.0), (0.0, 4000.0, 180.0, 170.0, 190.0), (0.0, 2200.0, 180.0, 70.0, 85.0)] {
        let widest = south(east, north, heading, altitude, speed);
        assert!(widest > 1.5, "from {east}, {north} at {altitude} m along {heading} with {speed} m/s it turns by {widest:.2}");
    }
}

#[test]
fn a_guided_drone_lands_until_a_new_course_comes() {
    let mut w = plain(&unit("player", "std:drone", &air([2000.0, -5000.0], 0.0, 500.0, 45.0), "").replace("orders = {  }\n", ""));
    let me = id(&w, "player");
    w.step(&[Command { unit: me, order: Order::Land(None) }]);
    run(&mut w, 5.0, |_| {});
    assert!(w.get(me).unwrap().approach().is_some());
    let course = Course { way: Way::Heading(0.0), altitude: 600.0, speed: 45.0 };
    w.step(&[Command { unit: me, order: Order::Fly(Controls { course: Some(course), ..Controls::default() }) }]);
    assert!(w.get(me).unwrap().approach().is_none());
    w.step(&[Command { unit: me, order: Order::Land(None) }]);
    assert!(land_all(&mut w, &[me], 900.0)[0].is_some());
}

#[test]
fn helicopters_land_beside_the_runway_or_where_they_are() {
    let mut w = plain(&[unit("bird", "std:helicopter", "{ at = [-5000, 3000], altitude = '90m' }", "land = 'home'"), unit("player", "std:helicopter", "{ at = [4000, -4000], altitude = '120m' }", "").replace("orders = {  }\n", "")].concat());
    let (bird, me) = (id(&w, "bird"), id(&w, "player"));
    w.step(&[Command { unit: me, order: Order::Land(None) }]);
    run(&mut w, 240.0, |_| {});
    let (b, p) = (w.get(bird).unwrap(), w.get(me).unwrap());
    let home = w.terrain.strip("home").unwrap();
    assert!(b.grounded() && home.outside(b.position.x, b.position.z) == 0.0 && !home.on_runway(b.position.x, b.position.z), "at {:.0}", b.position);
    assert!(p.grounded() && p.manned && p.position.distance(DVec3::new(4000.0, p.position.y, 4000.0)) < 60.0, "at {:.0}", p.position);
}

#[test]
fn a_runway_that_is_too_short_is_a_mistake() {
    let text = unit("bird", "std:interceptor", &air([0.0, -9000.0], 0.0, 800.0, 200.0), "land = 'strip'");
    let mut library = library();
    add_map(&mut library, "test:plain", PLAIN);
    let mission = mission(&mut library, "test:plain", &text);
    let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
    let terrain = kazakiri_terrain::Terrain::new(&library.maps[&"test:plain".into()], &library).unwrap();
    let found = kazakiri_sim::places::check(&library, &kinds, &library.missions[&mission].value, &terrain, &|_| false);
    assert!(found.iter().any(|(item, m)| item.to_string() == "units.bird.orders.land" && m.contains("the runway of \"strip\" is 700m long")), "{:?}", found.iter().map(|(_, m)| m).collect::<Vec<_>>());
}
