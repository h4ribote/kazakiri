//! Land and buildings between weapons and their targets.

mod land;
mod support;

use kazakiri_data::Library;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Command, Drive, Event, Order, UnitId, World};
use land::*;
use support::*;

/// Vehicle whose barrel lies 1.4 m below its top. The text of the test adds the weapon.
const STRIKER: &str = r#"
name = "Striker"
class = "vehicle"
health = 100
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
"#;
const CANNON: &str = r#"
[components.weapon]
type = "launcher"
unit = "test:shot"
count = 100
against = ["vehicle"]
interval = "2s"
range = ["5m", "4km"]
speed = "1500m/s"
turret = { rate = "60deg/s", elevation = ["-10deg", "30deg"] }
"#;
const GUN: &str = r#"
[components.weapon]
type = "gun"
range = "2km"
rate = 10
rounds = 1000
speed = "1000m/s"
damage = 1
spread = "0.005deg"
turret = { rate = "60deg/s", elevation = ["-10deg", "30deg"] }
"#;
const RAIL: &str = r#"
[components.weapon]
type = "launcher"
unit = "std:lance"
count = 100
against = ["vehicle"]
interval = "4s"
range = ["100m", "4km"]
speed = "60m/s"
direct = true
turret = { rate = "60deg/s", elevation = ["-10deg", "30deg"] }
"#;
const CONTROL: &str = "[components.crew]\ntype = 'fire_control'\nweapons = ['weapon']\nengages = ['vehicle']\nreaction = '1s'\n";
const SHOT: &str = r#"
name = "Shot"
class = "shell"
signature = { front = "0.001m2", side = "0.001m2", rear = "0.001m2" }
motion = { type = "missile", drag = 0.00005, max_load = 0, lifetime = "12s" }
components.head = { type = "warhead", damage = 60, penetration = 100, radius = "3m", fuse = "0m", arming = "0s" }
"#;

fn armory(weapons: &str) -> Library {
    let mut library = land_library();
    add_unit(&mut library, "test:shot", SHOT);
    add_unit(&mut library, "test:striker", &format!("{STRIKER}{weapons}"));
    library
}

/// What the crest of the hill hides of a tank: nothing, everything below the turret, or all of it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cover {
    Open,
    Hull,
    Full,
}

fn stand(w: &mut World, kind: &str, side: &str, north: f64) -> UnitId {
    let place = DVec3::new(0.0, w.terrain.surface(0.0, -north), -north);
    let side = w.side(side);
    let id = w.insert(&kind.into(), side, place, DVec3::NEG_Z * 1e-9).unwrap();
    w.get_mut(id).unwrap().velocity = DVec3::ZERO;
    id
}

/// Striker on the southern slope of the hill, and a tank on the hill of which it sees as much as the cover leaves.
fn slope(weapons: &str, cover: Cover) -> (World, UnitId, UnitId) {
    let mut w = try_world(armory(weapons), "test:hill", "", 1).unwrap();
    let striker = stand(&mut w, "test:striker", "red", -1300.0);
    run(&mut w, 1.0, |_| {});
    let from = w.get(striker).unwrap().muzzle(part(&w, striker, "weapon")).0;
    let hidden = |north: f64, height: f64| w.terrain.blocks(from, DVec3::new(0.0, w.terrain.surface(0.0, -north) + 1.0 + height, -north));
    // The hull reaches from 1 m below the center to 1.4 m above it.
    let fits = |north: &f64| match cover {
        Cover::Open => !hidden(*north, -0.5) && hidden(*north + 10.0, -0.5),
        Cover::Hull => hidden(*north, 0.2) && !hidden(*north, 0.5),
        Cover::Full => hidden(*north, 1.8),
    };
    let north = (0..12_000).map(|i| i as f64 * 0.1 - 1000.0).find(fits).expect("a place with this cover");
    let tank = stand(&mut w, "test:tank", "blue", north);
    w.get_mut(tank).unwrap().health = 1e6;
    (w, striker, tank)
}

/// Shells, missiles and rounds of a striker, and those among them that hit the tank.
fn count(events: &[(f64, Event)], striker: UnitId, tank: UnitId) -> (usize, usize) {
    let fired = events.iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } | Event::Fired { by, .. } if *by == striker)).count();
    let hit = events.iter().filter(|(_, e)| matches!(e, Event::Damaged { unit, .. } if *unit == tank)).count();
    (fired, hit)
}

fn duel(weapons: &str, cover: Cover) -> (usize, usize) {
    let (mut w, striker, tank) = slope(weapons, cover);
    let events = run(&mut w, 22.0, |w| show_all(w, "red"));
    let (fired, hit) = count(&events, striker, tank);
    // Rounds that are still in flight count neither way.
    (fired - w.rounds().len(), hit)
}

#[test]
fn barrels_aim_at_the_part_that_land_leaves_open() {
    for weapon in [CANNON, GUN] {
        for cover in [Cover::Open, Cover::Hull] {
            let (fired, hit) = duel(&format!("{weapon}{CONTROL}"), cover);
            // The last shell may still be on its way.
            assert!(fired > 7 && hit + 1 >= fired, "{hit} of {fired} hit a tank with the cover {cover:?}");
        }
        assert_eq!(duel(&format!("{weapon}{CONTROL}"), Cover::Full), (0, 0));
    }
}

#[test]
fn missiles_that_fly_straight_wait_for_a_free_line() {
    let rail = format!("{RAIL}{CONTROL}");
    for cover in [Cover::Open, Cover::Hull] {
        let (fired, hit) = duel(&rail, cover);
        assert!(fired > 1 && hit + 1 >= fired, "{hit} of {fired} hit a tank with the cover {cover:?}");
    }
    assert_eq!(duel(&rail, Cover::Full), (0, 0));
    assert!(duel(&rail.replace("direct = true", ""), Cover::Full).0 > 1, "others find their way over the land by themselves");
}

#[test]
fn a_human_sees_that_land_stops_the_shell() {
    for weapon in [CANNON, GUN, RAIL] {
        for (cover, blocked) in [(Cover::Open, false), (Cover::Hull, false), (Cover::Full, true)] {
            let (mut w, striker, tank) = slope(weapon, cover);
            let barrel = part(&w, striker, "weapon");
            w.step(&[Command { unit: striker, order: Order::Drive(Drive::default()) }]);
            let contact = w.observe(w.side("red").unwrap(), tank);
            w.step(&[Command { unit: striker, order: Order::Target(contact) }]);
            run(&mut w, 3.0, |w| show_all(w, "red"));
            let lay = w.lay(striker, barrel).unwrap();
            assert_eq!((lay.settled, lay.blocked), (true, blocked), "{cover:?} {weapon}");
            if weapon != RAIL {
                let (impact, goal) = (lay.impact.unwrap(), w.get(tank).unwrap().position);
                assert_eq!(impact.distance(goal) > 20.0, blocked, "strikes {:.0} m from the tank", impact.distance(goal));
            }
        }
    }
}

/// Striker and tank on a plain with a house halfway between them, which belongs to a side or to nobody.
fn street(weapons: &str, owner: &str) -> (World, UnitId, UnitId) {
    let mut w = try_world(armory(weapons), "test:meadow", "", 1).unwrap();
    let striker = stand(&mut w, "test:striker", "red", -1200.0);
    stand(&mut w, "test:house", owner, -600.0);
    let tank = stand(&mut w, "test:tank", "blue", 0.0);
    w.get_mut(tank).unwrap().health = 1e6;
    (w, striker, tank)
}

#[test]
fn weapons_wait_while_a_building_would_stop_their_shots() {
    let shots = |weapon: &str, owner: &str| {
        let (mut w, striker, tank) = street(&format!("{weapon}{CONTROL}"), owner);
        let events = run(&mut w, 22.0, |w| show_all(w, "red"));
        count(&events, striker, tank)
    };
    for weapon in [CANNON, GUN, RAIL] {
        assert_eq!(shots(weapon, "nobody"), (0, 0), "{weapon}");
    }
    assert_eq!(shots(GUN, "red"), (0, 0), "rounds would hit the house of the own side");
    for weapon in [CANNON, RAIL] {
        let (fired, hit) = shots(weapon, "red");
        assert!(fired > 1 && hit + 1 >= fired, "{hit} of {fired} shots pass the house of the own side: {weapon}");
    }
    // A slow shell flies high above the roof.
    let (fired, hit) = shots(&CANNON.replace("1500m/s", "200m/s"), "nobody");
    assert!(fired > 5 && hit > 0, "{hit} of {fired} shells fly over the house");
}

#[test]
fn a_human_sees_that_a_building_stops_the_shell() {
    for (weapon, owner, blocked) in [(CANNON, "nobody", true), (GUN, "nobody", true), (RAIL, "nobody", true), (CANNON, "red", false)] {
        let (mut w, striker, tank) = street(weapon, owner);
        w.step(&[Command { unit: striker, order: Order::Drive(Drive::default()) }]);
        let contact = w.observe(w.side("red").unwrap(), tank);
        w.step(&[Command { unit: striker, order: Order::Target(contact) }]);
        run(&mut w, 3.0, |w| show_all(w, "red"));
        let lay = w.lay(striker, part(&w, striker, "weapon")).unwrap();
        assert_eq!((lay.settled, lay.blocked), (true, blocked), "{owner} {weapon}");
        if let Some(impact) = lay.impact.filter(|_| blocked) {
            assert!((impact.z - 606.0).abs() < 1.0, "it strikes at {impact} instead of the wall");
        }
    }
}

#[test]
fn a_turret_comes_to_rest_wherever_a_human_looks() {
    for kind in ["std:tank", "std:ifv", "std:aa_vehicle"] {
        for pitch in [-5.0f64, -12.0, -20.0, -45.0, -80.0] {
            let text = format!("[units.player]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = [0, 0] }}\n");
            let mut w = land_world("test:meadow", &text);
            let me = id(&w, "player");
            let gun = part(&w, me, "gun");
            let (p, s) = (pitch.to_radians(), 40f64.to_radians());
            let look = DVec3::new(s.sin() * p.cos(), p.sin(), -s.cos() * p.cos());
            w.step(&[Command { unit: me, order: Order::Drive(Drive::default()) }, Command { unit: me, order: Order::Aim(Some(look)) }]);
            run(&mut w, 8.0, |_| {});
            let angles = |w: &World| [w.get(me).unwrap().equipment[gun].azimuth, w.get(me).unwrap().equipment[gun].elevation];
            let before = angles(&w);
            run(&mut w, 2.0, |w| {
                let now = angles(w);
                assert!((0..2).all(|i| (now[i] - before[i]).abs() < 1e-3), "{kind} at {pitch} degrees: from {before:?} to {now:?}");
            });
            let lay = w.lay(me, gun).unwrap();
            assert!(!(lay.settled && lay.outside) && (pitch > -40.0 || lay.outside), "{kind} at {pitch} degrees: {lay:?}");
            if pitch > -6.0 {
                let way = (lay.at.unwrap() - lay.from).dot(lay.direction);
                let miss = (lay.from + lay.direction * way).distance(lay.at.unwrap());
                assert!(lay.settled && miss < 0.02, "{kind}: the line of the barrel passes the place at {miss:.3} m");
            }
        }
    }
}

/// Lets a striker with an order to attack start on the slope of the hill, and returns the time until the tank on the hill is destroyed, the shots, the hits and the distance that the striker has gone.
fn assault(weapons: &str, from: f64, tank: f64) -> (f64, usize, usize, f64) {
    let unit = |name: &str, kind: &str, side: &str, north: f64, orders: &str| format!("[units.{name}]\nunit = '{kind}'\nside = '{side}'\nstart = {{ at = [0, {north}] }}\norders = {{ {orders} }}\n");
    let text = unit("striker", "test:striker", "red", from, "attack = ['tank']") + &unit("tank", "test:strong_tank", "blue", tank, "");
    let mut w = try_world(armory(weapons), "test:hill", &text, 1).unwrap();
    let (striker, tank) = (id(&w, "striker"), id(&w, "tank"));
    let start = w.get(striker).unwrap().position;
    let mut events = vec![];
    while w.get(tank).is_some_and(|t| t.alive()) {
        assert!(w.time() < 200.0, "the tank stands after {:?} shots and hits, and the striker is at {}", count(&events, striker, tank), w.get(striker).unwrap().position);
        events.extend(run(&mut w, 1.0, |w| show_all(w, "red")));
    }
    let (fired, hit) = count(&events, striker, tank);
    (w.time(), fired, hit, w.get(striker).unwrap().position.distance(start))
}

#[test]
fn a_driver_goes_on_until_the_weapon_can_hit() {
    // The tank stands in the middle of the flat top, which nobody sees from the slope.
    for weapon in [format!("{CANNON}{CONTROL}"), format!("{RAIL}{CONTROL}"), RAIL.into()] {
        let (time, fired, hit, way) = assault(&weapon, -1300.0, 0.0);
        println!("destroyed after {time:.0} s with {hit} hits of {fired} shots and {way:.0} m of way");
        assert!(way > 200.0 && hit + 2 >= fired, "{hit} of {fired} shots hit after {way:.0} m");
    }
    // The barrel cannot be raised to the edge of the hill before the vehicle itself points upward.
    let (_, fired, hit, way) = assault(&format!("{CANNON}{CONTROL}").replace("30deg", "3deg"), -1900.0, -560.0);
    assert!(way > 100.0 && hit + 2 >= fired, "{hit} of {fired} shots hit after {way:.0} m");
}
