//! Automatic ships under attack by missiles: turns that let the weapons bear, narrow sides, and decoys.

mod support;

use kazakiri_sim::glam::DVec3;
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Drive, Event, Order, STEP, UnitId, World};
use support::*;

/// Ship with one launcher that does not bear on what comes from astern, and with launchers of decoys. It has no radar and knows only what a test shows it.
const GUARD: &str = r#"
name = "Guard"
class = "ship"
health = 1000000
signature = { front = "1000m2", side = "1500m2", rear = "1000m2" }
motion = { type = "ship", length = "60m", beam = "10m", draft = "3m", center = [0, 3, 30], max_speed = "30kt", response = "30s", turning_radius = "200m" }
[components.rail]
type = "launcher"
unit = "test:dart"
count = 100
against = ["missile"]
interval = "3s"
range = ["1km", "20km"]
speed = "40m/s"
turret = { rate = "60deg/s", azimuth = ["-140deg", "140deg"] }
[components.brain]
type = "fire_control"
weapons = ["rail"]
engages = ["missile"]
reaction = "2s"
"#;
const DECOYS: &str = r#"
[components.warning]
type = "warning"
bands = ["X"]
[components.decoy]
type = "launcher"
unit = "std:ship_chaff"
count = 12
needs_target = false
interval = "0.5s"
speed = "45m/s"
"#;
/// Unarmed ship that looks much larger from the side.
const TRADER: &str = "name = 'Trader'\nclass = 'ship'\nhealth = 1000000\nsignature = { front = '1000m2', side = '8000m2', rear = '1000m2' }\nmotion = { type = 'ship', length = '60m', beam = '10m', draft = '3m', center = [0, 3, 30], max_speed = '20kt', response = '30s', turning_radius = '200m' }\n";

/// Red ship that sails north, with a hostile post far away. The post is known to everybody and launches the missiles of the tests.
fn at_sea(unit: &str, more: &str) -> (World, UnitId, UnitId) {
    let mut library = library();
    add_unit(&mut library, "test:guard", unit);
    let text = format!("[units.ship]\nunit = 'test:guard'\nside = 'red'\nstart = {{ at = [0, 0], speed = '16kt' }}\norders = {{ route = 'north' }}\n[routes.north]\npoints = [[0, 90000]]\nspeed = '16kt'\n[units.post]\nunit = 'test:target'\nside = 'blue'\nstart = {{ at = [90000, 0] }}\n{more}");
    let w = try_world(library, "test:sea", &text, 1).unwrap();
    let (ship, post) = (id(&w, "ship"), id(&w, "post"));
    (w, ship, post)
}

/// Heading of a ship in degrees from -180 to 180.
fn heading(w: &World, ship: UnitId) -> f64 {
    let MotionState::Ship(s) = &w.get(ship).unwrap().motion else { panic!() };
    s.heading.to_degrees()
}

/// Angle in degrees by which something lies off the bow of a ship, to either side.
fn off_bow(w: &World, ship: UnitId, at: DVec3) -> f64 {
    let u = w.get(ship).unwrap();
    (at - u.position).with_y(0.0).angle_between(u.forward().with_y(0.0)).to_degrees()
}

/// Lets a missile come closer from a heading for a time, seen by the ship. Returns the largest change of the course and the largest angle off the bow at the end.
fn approach(w: &mut World, ship: UnitId, from: f64, seconds: f64) -> (f64, f64) {
    let out = DVec3::new(from.to_radians().sin(), 0.0, -from.to_radians().cos());
    let (blue, red) = (w.side("blue"), w.side("red").unwrap());
    let missile = w.insert(&"test:dart".into(), blue, out * 12_000.0, -out * 200.0).unwrap();
    let (start, mut turned) = (w.time(), 0.0f64);
    while w.time() < start + seconds {
        let place = w.get(ship).unwrap().position.with_y(20.0) + out * (12_000.0 - 200.0 * (w.time() - start));
        // The test decides when it arrives, whatever is shot at it.
        put(w, missile, place, -out * 200.0);
        w.get_mut(missile).unwrap().health = 1e9;
        w.observe(red, missile);
        w.step(&[]);
        turned = turned.max(heading(w, ship).abs());
    }
    let off = off_bow(w, ship, w.get(missile).unwrap().position);
    put(w, missile, DVec3::new(0.0, -50.0, 80_000.0), DVec3::ZERO);
    w.step(&[]);
    (turned, off)
}

fn releases(events: &[(f64, Event)], by: UnitId) -> Vec<f64> {
    events.iter().filter_map(|(t, e)| if let Event::Launched { by: b, .. } = e { (*b == by).then_some(*t) } else { None }).collect()
}

#[test]
fn a_ship_turns_its_weapons_toward_a_missile_and_returns_to_its_route() {
    let (mut w, ship, _) = at_sea(GUARD, "");
    run(&mut w, 5.0, |_| {});
    let (turned, off) = approach(&mut w, ship, 180.0, 50.0);
    assert!((40.0..75.0).contains(&turned) && off < 140.0, "turned by {turned:.0} degrees, the missile is {off:.0} degrees off the bow");
    let rail = part(&w, ship, "rail");
    assert!(w.get(ship).unwrap().equipment[rail].count < 100, "the launcher fires at it");
    run(&mut w, 60.0, |_| {});
    assert!(heading(&w, ship).abs() < 3.0, "still {:.0} degrees off the route", heading(&w, ship));

    // Where the weapons bear already, the ship stays on its way.
    for from in [0.0, 90.0, 130.0] {
        let (mut w, ship, _) = at_sea(GUARD, "");
        run(&mut w, 5.0, |_| {});
        assert!(approach(&mut w, ship, from, 50.0).0 < 1.0, "turns for a missile from {from} degrees");
    }
}

#[test]
fn a_ship_on_a_route_keeps_its_weapons_toward_known_enemies() {
    let foe = "[units.foe]\nunit = 'std:freighter'\nside = 'blue'\nstart = { at = [0, -20000] }\n";
    let (mut w, ship, _) = at_sea(&GUARD.replace("140deg", "150deg"), foe);
    let (foe, red) = (id(&w, "foe"), w.side("red").unwrap());
    let speed = |w: &World| w.get(ship).unwrap().velocity.length();
    let before = speed(&w);
    run(&mut w, 60.0, |w| _ = w.observe(red, foe));
    let course = heading(&w, ship);
    run(&mut w, 140.0, |w| {
        w.observe(red, foe);
        assert!((heading(w, ship) - course).abs() < 6.0, "it does not swing from side to side");
    });
    assert!(off_bow(&w, ship, w.get(foe).unwrap().position) < 150.0, "it lies {:.0} degrees off the bow", off_bow(&w, ship, w.get(foe).unwrap().position));
    assert!((speed(&w) / before - 1.0).abs() < 0.03 && w.get(ship).unwrap().position.z < -1000.0, "and still gets on: {:.2} of the speed, at {}", speed(&w) / before, w.get(ship).unwrap().position);
    run(&mut w, 60.0, |_| {});
    assert!(heading(&w, ship).abs() < 12.0, "without an enemy it heads for the next point again: {:.0} degrees", heading(&w, ship));
}

#[test]
fn an_unarmed_ship_shows_its_narrow_side() {
    let (mut w, ship, _) = at_sea(TRADER, "");
    run(&mut w, 5.0, |_| {});
    let slow = w.get(ship).unwrap().velocity.length();
    let (_, off) = approach(&mut w, ship, 60.0, 55.0);
    assert!(off < 10.0 && w.get(ship).unwrap().velocity.length() > 1.1 * slow, "the missile comes {off:.0} degrees off the bow");
    let (mut w, ship, _) = at_sea(TRADER, "");
    run(&mut w, 5.0, |_| {});
    let (_, off) = approach(&mut w, ship, -120.0, 55.0);
    assert!(off > 170.0, "or off the stern, whichever is nearer: {off:.0} degrees");
    // Without a gain it keeps its course.
    let (mut w, ship, _) = at_sea(&TRADER.replace("8000m2", "1200m2"), "");
    run(&mut w, 5.0, |_| {});
    assert!(approach(&mut w, ship, 60.0, 55.0).0 < 1.0);
}

#[test]
fn a_turn_under_attack_keeps_clear_of_land() {
    let mut library = library();
    add_unit(&mut library, "test:guard", GUARD);
    // Shoals on both sides of the way, which leave no room for the turn.
    let banks: String = [-700, 700].map(|x| format!("[layers.bank{}]\ntype = 'plateau'\nat = [{x}, 2000]\nradius = '400m'\nheight = '10m'\nblend = '100m'\n", x + 1000)).concat();
    add_map(&mut library, "test:strait", &format!("name = 'Strait'\nsize = '30km'\n{banks}"));
    let text = "[units.ship]\nunit = 'test:guard'\nside = 'red'\nstart = { at = [0, 0], speed = '16kt' }\norders = { route = 'north' }\n[routes.north]\npoints = [[0, 90000]]\nspeed = '16kt'\n";
    let mut w = try_world(library, "test:strait", text, 1).unwrap();
    let ship = id(&w, "ship");
    for _ in 0..8 {
        approach(&mut w, ship, 180.0, 50.0);
        let MotionState::Ship(s) = &w.get(ship).unwrap().motion else { panic!() };
        assert!(!s.aground && w.get(ship).unwrap().health == 1e6);
    }
}

/// Sends a missile with a seeker at a ship again and again. Returns the share that hits and the times of the decoys of the first attack since its beginning.
fn attacks(unit: &str, runs: usize) -> (f64, Vec<f64>) {
    let (mut hits, mut first) = (0, vec![]);
    for n in 0..runs {
        let mut library = library();
        // The decoys leave upward and to both sides.
        add_model(&mut library, "test:tubes", "file = 'none.glb'\n[mounts]\nleft = { at = [-4, 6, 30], direction = [-0.7, 0.7, 0] }\nright = { at = [4, 6, 30], direction = [0.7, 0.7, 0] }");
        add_unit(&mut library, "test:guard", unit);
        let text = "[units.ship]\nunit = 'test:guard'\nside = 'red'\nstart = { at = [0, 0], speed = '16kt' }\norders = { route = 'north' }\n[routes.north]\npoints = [[0, 90000]]\nspeed = '16kt'\n[units.post]\nunit = 'test:target'\nside = 'blue'\nstart = { at = [90000, 0] }\n";
        let mut w = try_world(library, "test:sea", text, n as u64 + 1).unwrap();
        let (ship, post, blue) = (id(&w, "ship"), id(&w, "post"), w.side("blue").unwrap());
        run(&mut w, 2.0, |_| {});
        let contact = w.observe(blue, ship);
        let out = DVec3::new(1.0, 0.0, -0.7 + 0.2 * (n % 8) as f64).normalize();
        w.release(&"std:gannet_ship".into(), post, out * 16_000.0 + DVec3::Y * 15.0, -out * 285.0, contact).unwrap();
        let events = run(&mut w, 90.0, |_| {});
        hits += events.iter().any(|(_, e)| matches!(e, Event::Damaged { unit, damage, .. } if *unit == ship && *damage > 50.0)) as usize;
        if n == 0 {
            first = releases(&events, ship);
        }
    }
    (hits as f64 / runs as f64, first)
}

#[test]
fn decoys_are_released_while_a_seeker_looks_and_draw_missiles_away() {
    let unarmed = GUARD.replace("count = 100", "count = 0");
    let (bare, none) = attacks(&unarmed, 8);
    assert!(bare == 1.0 && none.is_empty());
    let tubes = format!("{unarmed}{DECOYS}mounts = ['left', 'right']\n").replace("class = \"ship\"", "class = \"ship\"\nmodel = \"test:tubes\"");
    let (covered, times) = attacks(&tubes, 32);
    assert!(covered < 0.6, "{covered:.2} still hit");
    assert!(times.len() >= 4 && times[1] - times[0] < 1.0, "two at once: {times:.1?}");
    assert!(times[1..4].windows(2).all(|t| (7.5..9.0).contains(&(t[1] - t[0]))), "and then one after the other: {times:.1?}");
}

#[test]
fn a_reserve_of_decoys_is_kept_for_later_attacks() {
    // A seeker that never arrives looks at the ship.
    let lamp = "name = 'Lamp'\nclass = 'missile'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'missile', stages = [], drag = 0, max_load = 30, lifetime = '9000s' }\n[components.eye]\ntype = 'radar'\nrole = 'seeker'\nband = 'X'\nrange = '9km'\ndetects = ['ship']\n";
    let mut library = library();
    add_unit(&mut library, "test:guard", &format!("{GUARD}{DECOYS}"));
    add_unit(&mut library, "test:lamp", lamp);
    let text = "[units.ship]\nunit = 'test:guard'\nside = 'red'\nstart = { at = [0, 0], speed = '16kt' }\norders = { route = 'north' }\n[routes.north]\npoints = [[0, 90000]]\nspeed = '16kt'\n";
    let mut w = try_world(library, "test:sea", text, 1).unwrap();
    let (ship, blue) = (id(&w, "ship"), w.side("blue"));
    let lamp = w.insert(&"test:lamp".into(), blue, DVec3::new(5000.0, 30.0, 0.0), DVec3::ZERO).unwrap();
    let shine = |w: &mut World| {
        let at = w.get(ship).unwrap().position + DVec3::new(5000.0, 30.0, 0.0);
        put(w, lamp, at, DVec3::ZERO);
    };
    let decoy = part(&w, ship, "decoy");
    run(&mut w, 200.0, shine);
    assert_eq!(w.get(ship).unwrap().equipment[decoy].count, 3, "a quarter of twelve");
    let away = |w: &mut World| put(w, lamp, DVec3::new(90_000.0, 30.0, 0.0), DVec3::ZERO);
    run(&mut w, 20.0, away);
    run(&mut w, 60.0, shine);
    assert_eq!(w.get(ship).unwrap().equipment[decoy].count, 1, "two more at the beginning of the next attack");
}

#[test]
fn a_human_decides_alone_about_course_and_decoys() {
    let (mut w, ship, post) = at_sea(&format!("{GUARD}{DECOYS}"), "");
    w.step(&[Command { unit: ship, order: Order::Drive(Drive { throttle: 0.5, ..Drive::default() }) }]);
    let contact = w.observe(w.side("blue").unwrap(), ship);
    w.release(&"std:gannet_ship".into(), post, DVec3::new(0.0, 15.0, 16_000.0), DVec3::NEG_Z * 285.0, contact).unwrap();
    let events = run(&mut w, 50.0 - STEP, |_| {});
    assert!(heading(&w, ship).abs() < 1e-6 && releases(&events, ship).is_empty());
}
