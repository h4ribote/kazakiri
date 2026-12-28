//! Submarines and ships that hunt by order: how they search, find, attack and get away, and that they know no more than they hear.

mod support;

use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Event, World};
use std::collections::BTreeMap;
use support::*;

const KNOT: f64 = 1852.0 / 3600.0;
const BOATS: &str = "hunt = { classes = ['submarine'], zone = 'sea' }";
const SHIPS: &str = "hunt = { classes = ['ship'], zone = 'sea' }";
/// Way of a boat that does not hunt, and nothing in the racks of a red corvette but charges.
const WAY: &str = "[routes.way]\npoints = [[-6000, 0], [5000, 2000]]\nspeed = '4kt'\nrepeat = true\n";
const CHARGES: &str = "loads = { rocket_l = 0, rocket_r = 0, torpedo = 0 }\n";

fn unit(name: &str, kind: &str, side: &str, start: &str, orders: &str) -> String {
    format!("[units.{name}]\nunit = 'std:{kind}'\nside = '{side}'\nstart = {{ {start} }}\norders = {{ {orders} }}\n")
}

/// Corvette in the south of the zone.
fn corvette(orders: &str) -> String {
    unit("hunter", "corvette", "blue", "at = [0, -7000], speed = '10kt'", orders)
}

/// Red boat in the north of it at a place, which goes to and fro.
fn quiet_boat(at: &str) -> String {
    unit("boat", "red_submarine", "red", &format!("at = {at}, heading = '250deg', speed = '4kt', depth = '80m'"), "route = 'way'") + WAY
}

/// World on water that is 300 m deep, with a layer at a depth in metres unless that is 0, and with a zone of 12 km around the middle.
fn sea(layer: f64, text: &str, seed: u64) -> World {
    let mut library = library();
    add_map(&mut library, "test:map", "name = 'Sea'\nsize = '80km'\ndepth = '300m'");
    try_world(library, "test:map", &format!("{text}\n[zones.sea]\nat = [0, 0]\nradius = '12km'\n[environment]\nlayer = '{layer}m'\n"), seed).unwrap()
}

fn at(w: &World, name: &str) -> DVec3 {
    w.find(name).unwrap().position.with_y(0.0)
}

fn sunk(w: &World, name: &str) -> f64 {
    w.find(name).unwrap().dive().unwrap().0.sunk
}

fn lives(w: &World, name: &str) -> bool {
    w.find(name).is_some_and(|u| u.alive())
}

/// Runs for a time, or until something is over.
fn run_until(w: &mut World, longest: f64, mut over: impl FnMut(&World) -> bool) -> Vec<(f64, Event)> {
    let mut all = vec![];
    for _ in 0..longest as u64 {
        if over(w) {
            break;
        }
        all.extend(run(w, 1.0, |_| {}));
    }
    all
}

/// Sinks a unit with a torpedo of its enemies beside its hull.
fn sink(w: &mut World, name: &str) {
    let (unit, red) = (id(w, name), w.side("red"));
    let u = w.get_mut(unit).unwrap();
    u.health = 1.0;
    let (at, side) = (u.position + DVec3::X * (u.kind.hull.high.x + 6.0), if u.side == red { "blue" } else { "red" });
    let torpedo = w.insert(&"std:torpedo".into(), w.side(side), at, DVec3::NEG_X * 25.0).unwrap();
    w.get_mut(torpedo).unwrap().born = -100.0;
    run(w, 2.0, |_| {});
    assert!(!lives(w, name));
}

/// Speed in knots of the hunter, and the angle in degrees between its way and a place.
fn way(w: &World, to: DVec3) -> (f64, f64) {
    let v = w.find("hunter").unwrap().velocity.with_y(0.0);
    (v.length() / KNOT, (to - at(w, "hunter")).angle_between(v).to_degrees())
}

/// Number of releases by a named unit for every kind that it has released.
fn releases(w: &World, name: &str, events: &[(f64, Event)]) -> BTreeMap<String, usize> {
    let by = id(w, name);
    let mut all = BTreeMap::new();
    for component in events.iter().filter_map(|(_, e)| if let Event::Launched { by: b, component, .. } = e { (*b == by).then_some(*component) } else { None }) {
        *all.entry(w.get(by).unwrap().kind.equipment[component].name.clone()).or_default() += 1;
    }
    all
}

#[test]
fn a_corvette_finds_and_sinks_a_boat_with_rockets_and_torpedoes() {
    for (layer, weapon) in [(0.0, "rocket"), (60.0, "torpedo_")] {
        let ends: Vec<(bool, BTreeMap<String, usize>)> = (1..=4)
            .map(|seed| {
                let mut w = sea(layer, &(corvette(BOATS) + &quiet_boat("[2000, 3000]").replace("4kt", "8kt")), seed);
                let events = run_until(&mut w, 3000.0, |w| !lives(w, "boat"));
                (lives(&w, "boat"), releases(&w, "hunter", &events))
            })
            .collect();
        assert!(ends.iter().filter(|(lives, _)| !lives).count() >= 3, "layer {layer}: {ends:?}");
        assert!(ends.iter().filter(|(_, fired)| fired.keys().any(|k| k.starts_with(weapon))).count() >= 3, "layer {layer}: {ends:?}");
    }
}

#[test]
fn a_ship_without_rockets_goes_over_the_boat_and_drops_charges() {
    let ends: Vec<(bool, usize)> = (1..=4)
        .map(|seed| {
            let mut w = sea(60.0, &(corvette(BOATS).replace("std:corvette", "std:red_corvette") + CHARGES + &quiet_boat("[2000, 3000]")), seed);
            let events = run_until(&mut w, 3300.0, |w| !lives(w, "boat"));
            assert!(lives(&w, "hunter"), "its own charges do not hurt the ship");
            (lives(&w, "boat"), releases(&w, "hunter", &events).get("depth_charge").copied().unwrap_or(0))
        })
        .collect();
    assert!(ends.iter().all(|(_, charges)| *charges > 0) && ends.iter().filter(|(lives, _)| !lives).count() >= 2, "{ends:?}");
}

#[test]
fn a_boat_shoots_from_the_depth_and_slips_away() {
    for (layer, seed) in [(0.0, 1), (0.0, 2), (60.0, 3)] {
        let text = unit("boat", "red_submarine", "red", "at = [0, 0], speed = '5kt', depth = '80m'", SHIPS) + &unit("freighter", "landing_ship", "blue", "at = [-10000, 4000], heading = '90deg', speed = '12kt'", "route = 'east'") + "[routes.east]\npoints = [[30000, 4000]]\nspeed = '12kt'\n";
        let mut w = sea(layer, &text, seed);
        let boat = id(&w, "boat");
        let running = |w: &World| w.units().iter().filter(|u| u.torpedo().is_some()).count();
        run_until(&mut w, 1800.0, |w| running(w) == 2);
        assert_eq!(running(&w), 2, "layer {layer}: no salvo");
        let (from, depth) = (at(&w, "boat"), sunk(&w, "boat"));
        let line = at(&w, "freighter") - from;
        assert!(depth > 70.0 && line.length() < 7000.0, "layer {layer}: from {depth:.0} m at {:.0} m", line.length());
        run_until(&mut w, 150.0, |_| false);
        // The wires break above 13 kt.
        let speed = w.get(boat).unwrap().velocity.length() / KNOT;
        let away = w.get(boat).unwrap().velocity.with_y(0.0).angle_between(line).to_degrees();
        assert!(speed < 8.0 && away > 60.0, "layer {layer}: {speed:.0} kt, {away:.0} degrees off the target");
        let events = run_until(&mut w, 900.0, |w| !lives(w, "freighter"));
        assert!(!lives(&w, "freighter") && !events.iter().any(|(_, e)| matches!(e, Event::PingHeard { .. })), "layer {layer}");
        if layer > 0.0 {
            run_until(&mut w, 60.0, |_| false);
            assert!(sunk(&w, "boat") < layer, "it has gone through the layer to {:.0} m", sunk(&w, "boat"));
        }
        assert!(w.get(boat).unwrap().pinged().is_none(), "it never pings");
    }
}

#[test]
fn a_ship_that_sounds_large_gets_up_to_four_torpedoes() {
    let salvo = |kind: &str, seed: u64| {
        let text = unit("boat", "submarine", "red", "at = [0, 0], speed = '5kt', depth = '80m'", SHIPS) + &unit("prize", kind, "blue", "at = [-10000, 4000], heading = '90deg', speed = '14kt'", "route = 'east'") + "[routes.east]\npoints = [[30000, 4000]]\nspeed = '14kt'\n";
        let mut w = sea(0.0, &text, seed);
        let running = |w: &World| w.units().iter().filter(|u| u.launch.is_some_and(|l| l.by == id(w, "boat")) && u.torpedo().is_some()).count();
        run_until(&mut w, 1800.0, |w| running(w) > 0);
        run_until(&mut w, 40.0, |_| false);
        running(&w)
    };
    let [carriers, corvettes] = ["carrier", "corvette"].map(|kind| (1..=4).map(|seed| salvo(kind, seed)).collect::<Vec<_>>());
    // A crew that is not sure of the size yet leaves after two.
    assert!(carriers.contains(&4) && carriers.iter().all(|n| *n <= 4) && carriers.iter().filter(|n| **n > 2).count() >= 3 && corvettes.iter().all(|n| *n == 2), "{carriers:?} at carriers, {corvettes:?} at corvettes");
}

#[test]
fn a_boat_prefers_the_ship_that_its_orders_name() {
    // Both ships are heard from the start, and the escort is nearer.
    let ships = unit("escort", "landing_ship", "blue", "at = [-4000, 3000], heading = '90deg', speed = '10kt'", "route = 'east'") + &unit("prize", "landing_ship", "blue", "at = [-4000, 7000], heading = '90deg', speed = '10kt'", "route = 'far_east'") + "[routes.east]\npoints = [[30000, 3000]]\nspeed = '10kt'\n[routes.far_east]\npoints = [[30000, 7000]]\nspeed = '10kt'\n";
    let first_lost = |orders: &str| {
        let mut w = sea(0.0, &(unit("boat", "submarine", "red", "at = [0, 0], speed = '5kt', depth = '80m'", orders) + &ships), 1);
        run_until(&mut w, 2400.0, |w| !lives(w, "escort") || !lives(w, "prize"));
        ["escort", "prize"].into_iter().filter(|n| !lives(&w, n)).collect::<Vec<_>>()
    };
    assert_eq!(first_lost(SHIPS), ["escort"]);
    assert_eq!(first_lost(&format!("attack = ['prize'], {SHIPS}")), ["prize"]);
}

/// Places of a unit in every second until somebody is heard or seen, for a mission in which the other one starts at a given place.
fn track(name: &str, text: &str) -> Vec<DVec3> {
    let mut w = sea(0.0, text, 1);
    let mut all = vec![];
    run_until(&mut w, 1500.0, |w| {
        all.push(at(w, name));
        !w.sounds(id(w, name)).is_empty() || !w.known(id(w, name)).is_empty()
    });
    all
}

#[test]
fn hunters_decide_by_what_they_hear() {
    let ship = |place: &str| track("hunter", &(corvette(BOATS) + &quiet_boat(place)));
    let drifter = |place: &str| unit("hunter", "submarine", "blue", "at = [0, -7000], speed = '5kt', depth = '80m'", BOATS) + &quiet_boat(place);
    for (name, [a, b]) in [("a ship", ["[2000, 7000]", "[-1000, 7300]"].map(ship)), ("a boat", ["[2000, 7000]", "[-1000, 7300]"].map(|p| track("hunter", &drifter(p))))] {
        let both = a.len().min(b.len()) - 1;
        assert!(both > 100, "{name} hears something after {both} s");
        assert_eq!(a[..both], b[..both], "{name} knows of a boat that it has not heard");
    }
}

#[test]
fn a_ship_whose_sonars_are_broken_finds_nothing_under_water() {
    let mut w = sea(0.0, &(corvette(BOATS) + &quiet_boat("[0, -5000]")), 1);
    let hunter = id(&w, "hunter");
    for name in ["sonar", "towed_sonar"] {
        let sonar = part(&w, hunter, name);
        w.get_mut(hunter).unwrap().equipment[sonar].working = false;
    }
    let events = run_until(&mut w, 900.0, |_| false);
    assert!(releases(&w, "hunter", &events).is_empty() && !events.iter().any(|(_, e)| matches!(e, Event::Detected { side, .. } if Some(*side) == w.side("blue"))));
}

#[test]
fn ships_share_out_the_zone_and_take_turns_to_sprint() {
    let ships = ["west", "middle", "east"];
    let text: String = ships.iter().enumerate().map(|(i, name)| unit(name, "corvette", "blue", &format!("at = [{}, -11000], speed = '10kt'", i as i32 * 1000 - 1000), BOATS)).collect();
    let mut w = sea(0.0, &text, 1);
    run_until(&mut w, 1500.0, |_| false);
    let mut ways = [(f64::MAX, f64::MIN); 3];
    let mut speeds: [Vec<f64>; 3] = Default::default();
    run_until(&mut w, 3600.0, |w| {
        // Every spell lasts four minutes, and at the end of one the ships have reached their speeds.
        let ends = (w.time() + 5.0) % 240.0 < 1.0;
        for (i, name) in ships.iter().enumerate() {
            let p = at(w, name);
            let strip = (p.x + 12_000.0) / 8000.0;
            assert!((i as f64 - 0.15..i as f64 + 1.15).contains(&strip), "{name} at {p:.0}");
            ways[i] = (ways[i].0.min(p.z), ways[i].1.max(p.z));
            if ends {
                speeds[i].push(w.find(name).unwrap().velocity.length() / KNOT);
            }
        }
        false
    });
    assert!(ways.iter().all(|(north, south)| south - north > 9000.0), "{ways:.0?}");
    for (a, b) in speeds[0].iter().zip(&speeds[1]) {
        let (slow, fast) = (a.min(*b), a.max(*b));
        assert!(slow < 8.0 && fast > 14.0, "one listens while its neighbour sprints: {speeds:.0?}");
    }
    assert!(speeds.iter().all(|s| s.iter().any(|v| *v < 8.0) && s.iter().any(|v| *v > 14.0)), "{speeds:.0?}");
}

#[test]
fn two_ships_listen_from_two_sides() {
    let two = ["[-4000, -7000]", "[4000, -7000]"].iter().zip(["hunter", "partner"]).map(|(at, name)| unit(name, "corvette", "blue", &format!("at = {at}, speed = '10kt'"), BOATS)).collect::<String>();
    let widest: Vec<f64> = (1..=3)
        .map(|seed| {
            let mut w = sea(0.0, &(two.clone() + &quiet_boat("[2000, 3000]")), seed);
            let mut widest: f64 = 0.0;
            run_until(&mut w, 2400.0, |w| {
                if !lives(w, "boat") {
                    return true;
                }
                let [a, b] = ["hunter", "partner"].map(|n| at(w, n) - at(w, "boat"));
                if a.length().max(b.length()) < 6000.0 {
                    widest = widest.max(a.angle_between(b).to_degrees());
                }
                false
            });
            widest
        })
        .collect();
    assert!(widest.iter().all(|a| *a > 60.0), "{widest:.0?}");
}

#[test]
fn a_lost_boat_is_searched_around_its_last_place() {
    let unarmed = "loads = { rocket = 0, torpedo_l = 0, torpedo_r = 0 }\n";
    let mut w = sea(0.0, &(corvette(BOATS) + unarmed + &quiet_boat("[2000, 1000]")), 1);
    let (hunter, boat) = (id(&w, "hunter"), id(&w, "boat"));
    let echo = |w: &World| w.sounds(hunter).iter().any(|s| s.depth.is_some());
    run_until(&mut w, 2400.0, echo);
    assert!(echo(&w));
    // The boat disappears all of a sudden.
    let place = at(&w, "boat");
    let far = place + DVec3::new(60_000.0, w.get(boat).unwrap().position.y, 0.0);
    put(&mut w, boat, far, DVec3::ZERO);
    // Its end changes nothing after its track is lost, because nobody can know whose it is.
    run_until(&mut w, 130.0, |_| false);
    sink(&mut w, "boat");
    let (mut pings, mut last) = (0, w.get(hunter).unwrap().pinged());
    run_until(&mut w, 900.0, |w| {
        let pinged = w.get(hunter).unwrap().pinged();
        pings += (pinged != last) as u32;
        last = pinged;
        false
    });
    let circling = at(&w, "hunter").distance(place);
    assert!((1500.0..6500.0).contains(&circling) && pings > 5, "at {circling:.0} m after {pings} pings");
    run_until(&mut w, 1500.0, |_| false);
    let pinged = w.get(hunter).unwrap().pinged();
    run_until(&mut w, 300.0, |_| false);
    assert_eq!(w.get(hunter).unwrap().pinged(), pinged, "the search is over");
}

#[test]
fn a_ship_leaves_its_route_for_a_boat_and_takes_it_up_again() {
    let route = "[routes.west]\npoints = [[0, 20000]]\nspeed = '8kt'\n";
    let mut w = sea(0.0, &(corvette(&format!("route = 'west', {BOATS}")) + route + &quiet_boat("[4500, -2000]")), 1);
    let off = |w: &World| at(w, "hunter").x.abs();
    run_until(&mut w, 60.0, |_| false);
    assert!(off(&w) < 100.0, "it begins on its route");
    let mut farthest: f64 = 0.0;
    run_until(&mut w, 3000.0, |w| {
        farthest = farthest.max(off(w));
        !lives(w, "boat")
    });
    assert!(farthest > 1000.0 && !lives(&w, "boat"), "{farthest:.0} m off");
    let pinged = |w: &World| w.find("hunter").unwrap().pinged();
    let last = pinged(&w);
    run_until(&mut w, 150.0, |_| false);
    let (speed, off) = way(&w, DVec3::new(0.0, 0.0, -20_000.0));
    assert!(off < 5.0 && (speed - 8.0).abs() < 1.0 && pinged(&w) == last, "{off:.0} degrees off its route at {speed:.0} kt");
}

#[test]
fn a_search_ends_when_the_crew_hears_that_the_target_breaks_up() {
    // Somebody else sinks what both hunters have found.
    let ship = corvette(&format!("route = 'west', {BOATS}")) + "loads = { rocket = 0, torpedo_l = 0, torpedo_r = 0 }\n[routes.west]\npoints = [[0, 20000]]\nspeed = '8kt'\n" + &quiet_boat("[4500, -2000]");
    let mut w = sea(0.0, &ship, 1);
    let hunter = id(&w, "hunter");
    run_until(&mut w, 2400.0, |w| w.sounds(hunter).iter().any(|s| s.depth.is_some()));
    run_until(&mut w, 60.0, |_| false);
    let to = DVec3::new(0.0, 0.0, -20_000.0);
    assert!(way(&w, to).1 > 20.0, "it is after the boat");
    sink(&mut w, "boat");
    // The slow turn takes most of this time.
    run_until(&mut w, 300.0, |_| false);
    assert!(way(&w, to).1 < 5.0, "{:.0} degrees off its route", way(&w, to).1);

    let boat = unit("hunter", "submarine", "red", "at = [0, 0], speed = '5kt', depth = '80m'", &format!("route = 'west', {SHIPS}")) + "[routes.west]\npoints = [[-30000, 0]]\nspeed = '5kt'\n" + &unit("prize", "landing_ship", "blue", "at = [9000, 5000], heading = '180deg', speed = '12kt'", "route = 'south'") + "[routes.south]\npoints = [[9000, -30000]]\nspeed = '12kt'\n";
    let mut w = sea(0.0, &boat, 1);
    let hunter = id(&w, "hunter");
    run_until(&mut w, 1200.0, |w| w.sounds(hunter).iter().any(|s| s.is_fixed()));
    let to = DVec3::new(-30_000.0, 0.0, 0.0);
    run_until(&mut w, 30.0, |_| false);
    assert!(way(&w, to).1 > 20.0, "it is after the ship");
    sink(&mut w, "prize");
    run_until(&mut w, 480.0, |_| false);
    assert!(way(&w, to).1 < 5.0, "{:.0} degrees off its route", way(&w, to).1);
}

#[test]
fn a_boat_without_news_goes_up_to_its_net_and_down_again() {
    let mut w = sea(60.0, &unit("boat", "submarine", "blue", "at = [0, 0], speed = '5kt', depth = '100m'", SHIPS), 1);
    let mut depths = vec![];
    run_until(&mut w, 1100.0, |w| {
        depths.push(sunk(w, "boat"));
        false
    });
    let up: Vec<usize> = (0..depths.len()).filter(|i| depths[*i] < 11.0).collect();
    assert!(up.first().is_some_and(|t| *t > 600) && (60..120).contains(&up.len()), "at periscope depth for {} s from {:?} s", up.len(), up.first());
    assert!(depths.iter().take(600).all(|d| *d > 70.0) && *depths.last().unwrap() > 70.0, "it hides below the layer otherwise");
}

#[test]
fn a_ship_attacks_ships_in_its_zone() {
    let text = unit("hunter", "red_corvette", "red", "at = [0, -6000], speed = '10kt'", SHIPS) + &unit("freighter", "landing_ship", "blue", "at = [0, 4000], heading = '90deg', speed = '8kt'", "");
    let mut w = sea(0.0, &text, 1);
    let events = run_until(&mut w, 900.0, |w| !lives(w, "freighter"));
    let fired = releases(&w, "hunter", &events);
    assert!(fired.contains_key("torpedo") && !fired.contains_key("depth_charge"), "{fired:?}");
    // The same ship outside of the zone is left to the fire control.
    let mut w = sea(0.0, &text.replace("at = [0, 4000]", "at = [20000, -6000]").replace("at = [0, -6000]", "at = [11000, -4000]"), 1);
    let events = run_until(&mut w, 300.0, |_| false);
    assert!(!releases(&w, "hunter", &events).contains_key("torpedo"));
}

#[test]
fn a_search_between_islands_touches_no_ground() {
    // The zone reaches from the open sea over the deep water between the islands and over their coasts.
    let text = corvette(BOATS).replace("[0, -7000]", "[-12000, -1000]") + &unit("partner", "red_corvette", "blue", "at = [-11000, -2500], speed = '10kt'", BOATS) + &unit("boat", "submarine", "blue", "at = [-12000, -3000], speed = '5kt', depth = '60m'", SHIPS);
    let mut w = try_world(library(), "test:archipelago", &format!("{text}[zones.sea]\nat = [-9000, -3000]\nradius = '9km'\n"), 1).unwrap();
    let names = ["hunter", "partner", "boat"];
    let starts = names.map(|n| at(&w, n));
    let mut farthest = [0.0f64; 3];
    let events = run_until(&mut w, 5400.0, |w| {
        for ((name, start), most) in names.iter().zip(starts).zip(&mut farthest) {
            *most = most.max(at(w, name).distance(start));
        }
        false
    });
    assert!(!events.iter().any(|(_, e)| matches!(e, Event::Damaged { .. } | Event::Destroyed { .. })), "somebody has run aground");
    assert!(farthest.iter().all(|f| *f > 4000.0), "{farthest:.0?}");
}

#[test]
fn a_zone_needs_water() {
    let mistakes = |depth: f64, orders: &str| {
        let mut library = library();
        add_map(&mut library, "test:map", &format!("name = 'Sea'\nsize = '80km'\ndepth = '{depth}m'"));
        let text = unit("boat", "submarine", "blue", "at = [0, 0]", orders) + "[zones.sea]\nat = [0, 0]\nradius = '3km'\n";
        let id = mission(&mut library, "test:map", &text);
        let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
        let terrain = kazakiri_terrain::Terrain::new(&library.maps[&"test:map".into()], &library).unwrap();
        let found = kazakiri_sim::places::check(&library, &kinds, &library.missions[&id].value, &terrain, &|_| false);
        found.into_iter().map(|(item, message)| format!("{item}: {message}")).filter(|m| m.starts_with("units.boat")).collect::<Vec<_>>()
    };
    let none: [&str; 0] = [];
    assert_eq!(mistakes(40.0, SHIPS), none);
    assert_eq!(mistakes(25.0, SHIPS), ["units.boat.orders.hunt.zone: the zone \"sea\" has no water for \"boat\", which needs a depth of at least 31m to hunt there"]);
    assert_eq!(mistakes(25.0, ""), none, "without the order the water is deep enough");
}
