//! Torpedoes: how they run, home and are deceived, the wires that lead them, and the tubes that release them.

mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::Class;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Command, Drive, Event, Order, Unit, UnitId, World};
use support::*;

const KNOT: f64 = 1852.0 / 3600.0;

fn sea(text: &str, seed: u64) -> World {
    let mut library = library();
    add_map(&mut library, "test:map", "name = 'Sea'\nsize = '80km'\ndepth = '300m'");
    try_world(library, "test:map", text, seed).unwrap()
}

fn unit(name: &str, kind: &str, side: &str, start: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = '{side}'\nstart = {{ {start} }}\n")
}

/// Submarine of the player that goes north with some knots at a depth, and a red ship.
fn duel(speed: f64, target: &str, start: &str, seed: u64) -> World {
    sea(&(unit("player", "std:submarine", "blue", &format!("at = [0, 0], speed = '{speed}kt', depth = '60m'")) + &unit("target", target, "red", start)), seed)
}

fn order(w: &mut World, unit: UnitId, orders: &[Order]) {
    w.step(&orders.iter().map(|o| Command { unit, order: o.clone() }).collect::<Vec<_>>());
}

fn torpedoes(w: &World) -> Vec<&Unit> {
    w.units().iter().filter(|u| u.alive() && u.class() == Class::Torpedo).collect()
}

/// Shows the target to the player, aims at it and releases a torpedo. Gives the torpedo.
fn shoot(w: &mut World) -> UnitId {
    let (own, target) = (id(w, "player"), id(w, "target"));
    let contact = w.observe(w.get(own).unwrap().side.unwrap(), target).unwrap();
    order(w, own, &[Order::Target(Some(contact)), Order::Launch("torpedo".into())]);
    let refused = w.events().iter().find_map(|e| if let Event::Refused { reason, .. } = e { Some(*reason) } else { None });
    assert_eq!(refused, None);
    torpedoes(w).last().expect("a torpedo runs").id
}

/// Runs until no torpedo is left, and gives the time and whether the target is still intact.
fn wait(w: &mut World, longest: f64) -> (f64, bool) {
    let (start, target) = (w.time(), id(w, "target"));
    let full = w.get(target).unwrap().health;
    while !torpedoes(w).is_empty() && w.time() - start < longest {
        run(w, 1.0, |_| {});
    }
    (w.time() - start, w.get(target).is_some_and(|u| u.alive() && u.health >= full))
}

#[test]
fn a_torpedo_runs_at_its_speed_and_depth_and_keeps_its_turning_circle() {
    let mut w = duel(4.0, "std:freighter", "at = [0, 9000], heading = '90deg', speed = '12kt'", 1);
    let torpedo = shoot(&mut w);
    let mut before: Option<DVec3> = None;
    run(&mut w, 200.0, |w| {
        let u = w.get(torpedo).unwrap();
        let turn = before.replace(u.velocity).map_or(0.0, |b| b.angle_between(u.velocity) * 120.0);
        assert!(turn <= u.velocity.length() / 90.0 * 1.001 + 1e-6, "it turns by {turn:.3} rad/s");
        assert!(u.position.y < 0.0);
    });
    let u = w.get(torpedo).unwrap();
    assert!((u.velocity.length() - 55.0 * KNOT).abs() < 0.1 && (u.position.y + 10.0).abs() < 1.0, "{} m/s at {}", u.velocity.length(), u.position.y);
    assert!(u.run_left().unwrap() < 19_000.0 - 190.0 * 55.0 * KNOT);
}

#[test]
fn a_torpedo_hits_a_ship_that_goes_straight_and_makes_holes_below_the_water() {
    let mut w = duel(4.0, "std:destroyer", "at = [0, 6000], heading = '90deg', speed = '15kt'", 1);
    let target = id(&w, "target");
    shoot(&mut w);
    let (time, intact) = wait(&mut w, 600.0);
    assert!(!intact && (200.0..420.0).contains(&time), "after {time:.0} s");
    let ship = w.get(target).unwrap();
    assert!(!ship.alive() || ship.flooding().is_some_and(|(f, _)| f.compartments.iter().any(|c| c.leak > 0.0)), "it takes water");
}

#[test]
fn the_thin_armor_of_a_carrier_does_not_stop_a_torpedo() {
    let mut w = duel(4.0, "std:red_carrier", "at = [0, 4000], heading = '90deg', speed = '14kt'", 1);
    let target = id(&w, "target");
    let own = w.player();
    shoot(&mut w);
    // The boat goes on to the north and gets the target out of its sight, which the wire follows.
    order(&mut w, own, &[Order::Drive(Drive { throttle: 0.1, turn: 0.0, brake: false })]);
    wait(&mut w, 600.0);
    let ship = w.get(target).unwrap();
    let lost = ship.kind.def.health - ship.health;
    assert!(ship.alive() && lost > 150.0, "it loses {lost:.0}");
    assert!(ship.flooding().is_some_and(|(f, _)| f.compartments.iter().any(|c| c.leak > 0.0)), "it takes water");
}

#[test]
fn a_torpedo_finds_a_submarine_at_its_depth() {
    let mut w = duel(4.0, "std:red_submarine", "at = [500, 4000], heading = '90deg', speed = '6kt', depth = '140m'", 1);
    // A human who hears nothing goes straight on.
    let target = id(&w, "target");
    order(&mut w, target, &[Order::Drive(Drive { throttle: 0.25, turn: 0.0, brake: false })]);
    shoot(&mut w);
    let (_, intact) = wait(&mut w, 900.0);
    assert!(!intact);
}

#[test]
fn a_torpedo_stops_at_the_end_of_its_run_without_an_explosion() {
    let mut w = duel(4.0, "std:destroyer", "at = [0, 15000], heading = '0deg', speed = '30kt'", 1);
    let torpedo = shoot(&mut w);
    let events = run(&mut w, 19_000.0 / (55.0 * KNOT) + 20.0, |_| {});
    assert!(w.get(torpedo).is_none() && !events.iter().any(|(_, e)| matches!(e, Event::Exploded { .. })), "the ship outruns it");
}

#[test]
fn a_wire_follows_the_target_that_the_shooter_chooses_and_breaks() {
    let text = unit("player", "std:submarine", "blue", "at = [0, 0], speed = '4kt', depth = '60m'") + &unit("target", "std:freighter", "red", "at = [6000, 9000], heading = '0deg'") + &unit("other", "std:freighter", "red", "at = [-6000, 9000], heading = '0deg'") + &unit("bird", "std:red_helicopter", "red", "at = [-9000, 3000], altitude = '300m'");
    let mut w = sea(&text, 1);
    let (own, bird) = (id(&w, "player"), id(&w, "bird"));
    let blue = w.get(own).unwrap().side.unwrap();
    let torpedo = shoot(&mut w);
    run(&mut w, 40.0, |_| {});
    assert!(w.get(torpedo).unwrap().is_wired() && w.get(torpedo).unwrap().velocity.x > 5.0);
    // Nobody releases a torpedo at an aircraft, whatever the crew looks at.
    let air = w.observe(blue, bird).unwrap();
    order(&mut w, own, &[Order::Target(Some(air))]);
    run(&mut w, 60.0, |w| _ = w.observe(blue, bird));
    assert!(w.get(own).unwrap().target == Some(air) && w.get(torpedo).unwrap().is_wired() && w.get(torpedo).unwrap().velocity.x > 5.0, "it goes on to the ship");
    let other = w.observe(blue, id(&w, "other")).unwrap();
    order(&mut w, own, &[Order::Target(Some(other))]);
    run(&mut w, 60.0, |_| {});
    assert!(w.get(torpedo).unwrap().velocity.x < -5.0, "it turns to the other one");
    // Above 12 kt the wire breaks.
    order(&mut w, own, &[Order::Drive(Drive { throttle: 1.0, turn: 0.0, brake: false })]);
    run(&mut w, 60.0, |_| {});
    assert!(!w.get(torpedo).unwrap().is_wired());
}

#[test]
fn a_torpedo_tells_nobody_of_a_ping_that_it_meets() {
    // The boat itself is too far away to hear it.
    let mut w = duel(4.0, "std:red_corvette", "at = [0, 60000]", 1);
    let (own, red, blue) = (id(&w, "player"), id(&w, "target"), w.side("blue").unwrap());
    order(&mut w, own, &[Order::Spot(Some(DVec2::new(0.0, -7000.0)))]);
    order(&mut w, own, &[Order::Launch("torpedo".into())]);
    let torpedo = torpedoes(&w)[0].id;
    let near = w.get(red).unwrap().position + DVec3::new(0.0, -20.0, 3000.0);
    put(&mut w, torpedo, near, DVec3::NEG_Z * 28.0);
    order(&mut w, red, &[Order::Ping]);
    assert!(w.get(red).unwrap().pinged().is_some() && w.get(torpedo).is_some());
    assert!(!w.events().iter().any(|e| matches!(e, Event::PingHeard { .. }) || matches!(e, Event::Heard { side, .. } if *side == blue)), "{:?}", w.events());
    assert!(w.sounds(torpedo).is_empty());
}

#[test]
fn a_torpedo_runs_to_a_sound_without_a_known_place() {
    let mut w = duel(4.0, "std:freighter", "at = [0, 5000], heading = '90deg', speed = '10kt'", 1);
    let own = id(&w, "player");
    run(&mut w, 40.0, |_| {});
    let sound = w.sounds(own).first().expect("the ship is loud").id;
    assert!(w.known(own).is_empty(), "no place is known yet");
    order(&mut w, own, &[Order::Target(Some(sound))]);
    order(&mut w, own, &[Order::Launch("torpedo".into())]);
    let launched = torpedoes(&w).len();
    assert_eq!(launched, 1, "{:?}", w.events());
    let (_, intact) = wait(&mut w, 900.0);
    assert!(!intact);
}

#[test]
fn a_torpedo_does_not_turn_on_its_own_side() {
    let text = unit("player", "std:submarine", "blue", "at = [0, 0], speed = '4kt', depth = '60m'") + &unit("friend", "std:freighter", "blue", "at = [0, 3000], heading = '90deg'") + &unit("target", "std:freighter", "red", "at = [0, 7000], heading = '90deg'");
    let mut w = sea(&text, 1);
    let friend = id(&w, "friend");
    shoot(&mut w);
    let (_, intact) = wait(&mut w, 900.0);
    let friend = w.get(friend).unwrap();
    assert!(!intact && friend.health == friend.kind.def.health);
}

#[test]
fn a_torpedo_cannot_tell_a_neutral_ship_from_a_hostile_one() {
    let text = unit("player", "std:submarine", "blue", "at = [0, 0], speed = '4kt', depth = '60m'") + &unit("trader", "std:freighter", "trade", "at = [0, 5500], heading = '90deg'") + &unit("target", "std:freighter", "red", "at = [0, 7000], heading = '90deg'") + "[sides.trade]\nname = 'Trade'\ncolor = '#ffffff'\n";
    let mut w = sea(&text, 1);
    let trader = id(&w, "trader");
    shoot(&mut w);
    let (_, intact) = wait(&mut w, 900.0);
    assert!(intact && w.get(trader).is_none_or(|t| t.health < t.kind.def.health), "the trader lies in the way");
}

#[test]
fn a_torpedo_swings_and_pings_around_a_place_without_a_target() {
    let mut w = sea(&(unit("player", "std:submarine", "blue", "at = [0, 0], depth = '60m'") + &unit("ear", "std:red_submarine", "red", "at = [3500, 4500], depth = '60m'")), 1);
    let (own, ear) = (id(&w, "player"), id(&w, "ear"));
    order(&mut w, ear, &[Order::Drive(Drive::default())]);
    order(&mut w, own, &[Order::Spot(Some(kazakiri_sim::glam::DVec2::new(0.0, -5000.0)))]);
    order(&mut w, own, &[Order::Launch("torpedo".into())]);
    let torpedo = torpedoes(&w)[0].id;
    let aside = |w: &World| (w.get(torpedo).unwrap().velocity.x).atan2(-w.get(torpedo).unwrap().velocity.z).to_degrees();
    run(&mut w, 70.0, |_| {});
    assert!(aside(&w).abs() < 3.0, "it goes straight on until it is near");
    let pinged = |w: &World| w.sounds(ear).iter().any(|s| s.class == Some(Class::Torpedo) && s.pinged.is_some());
    assert!(!pinged(&w));
    let (mut left, mut right) = (0.0f64, 0.0f64);
    run(&mut w, 60.0, |w| (left, right) = (left.min(aside(w)), right.max(aside(w))));
    assert!((-45.0..-20.0).contains(&left) && (20.0..45.0).contains(&right), "{left:.0} and {right:.0} degrees");
    assert!(pinged(&w));
}

#[test]
fn boats_release_only_down_to_a_depth() {
    let refused = |depth: f64| {
        let text = unit("player", "std:submarine", "blue", &format!("at = [0, 0], depth = '{depth}m'")) + &unit("target", "std:freighter", "red", "at = [0, 5000]");
        let mut w = sea(&text, 1);
        let own = id(&w, "player");
        let contact = w.observe(w.get(own).unwrap().side.unwrap(), id(&w, "target")).unwrap();
        order(&mut w, own, &[Order::Target(Some(contact))]);
        w.can_launch(own, part(&w, own, "torpedo")).err()
    };
    assert_eq!([0.0, 100.0, 260.0].map(refused), [None, None, Some(Refusal::TooDeep)]);
}

#[test]
fn tubes_on_deck_swing_out_and_drop_the_torpedo_beside_the_ship() {
    // The target lies straight ahead, so that a tube that points at it would release over the bow.
    let text = unit("player", "std:red_corvette", "blue", "at = [0, 0], speed = '10kt'") + &unit("target", "std:submarine", "red", "at = [400, 5000], heading = '90deg', depth = '50m'");
    let mut w = sea(&text, 1);
    let (own, target) = (id(&w, "player"), id(&w, "target"));
    order(&mut w, target, &[Order::Drive(Drive::default())]);
    let contact = w.observe(w.get(own).unwrap().side.unwrap(), target).unwrap();
    order(&mut w, own, &[Order::Target(Some(contact))]);
    let tube = part(&w, own, "torpedo");
    assert_eq!(w.can_launch(own, tube), Err(Refusal::NotReady), "the tube still swings out");
    run(&mut w, 4.0, |_| {});
    assert!((w.get(own).unwrap().equipment[tube].azimuth.to_degrees() - 60.0).abs() < 1.0);
    order(&mut w, own, &[Order::Launch("torpedo".into())]);
    let torpedo = torpedoes(&w)[0].id;
    assert!(!torpedoes(&w)[0].torpedo().unwrap().wet);
    run(&mut w, 2.0, |_| {});
    let (ship, wet) = (w.get(own).unwrap(), w.get(torpedo).unwrap());
    assert!(wet.torpedo().unwrap().wet && ship.local(wet.position).x > ship.kind.hull.high.x, "at {:.1}", ship.local(wet.position));
    let (_, intact) = wait(&mut w, 900.0);
    assert!(!intact);
}

#[test]
fn noisemakers_draw_torpedoes_away() {
    // The ship runs away and turns aside after each of its noisemakers.
    let hits = |decoys: bool| {
        let hit = |seed: u64| {
            let mut w = duel(4.0, "std:red_corvette", "at = [0, 4000], heading = '0deg', speed = '25kt'", seed);
            let ship = id(&w, "target");
            let torpedo = shoot(&mut w);
            let drive = |turn: f64| Order::Drive(Drive { throttle: 1.0, turn, brake: false });
            order(&mut w, ship, &[drive(0.0)]);
            for turn in [1.0, -1.0] {
                while w.get(torpedo).is_some_and(|t| t.position.distance(w.get(ship).unwrap().position) > 900.0) && w.time() < 900.0 {
                    run(&mut w, 0.5, |_| {});
                }
                if decoys {
                    order(&mut w, ship, &[Order::Launch("noisemaker".into())]);
                }
                order(&mut w, ship, &[drive(turn)]);
                run(&mut w, 15.0, |_| {});
                if w.get(ship).is_some() {
                    order(&mut w, ship, &[drive(0.0)]);
                }
                run(&mut w, 10.0, |_| {});
            }
            !wait(&mut w, 900.0).1
        };
        (1..=12).filter(|seed| hit(*seed)).count()
    };
    let (with, without) = (hits(true), hits(false));
    assert!(without >= 8 && 2 * with <= without, "{with} hits of 12 with noisemakers and {without} without");
}

#[test]
fn an_automatic_ship_runs_from_a_torpedo_that_it_hears() {
    let away = |kind: &str| {
        let mut w = duel(4.0, kind, "at = [0, 4000], heading = '90deg', speed = '12kt'", 1);
        let ship = id(&w, "target");
        let torpedo = shoot(&mut w);
        run(&mut w, 45.0, |_| {});
        let line = w.get(ship).unwrap().position - w.get(torpedo).unwrap().position;
        let runs = w.get(ship).unwrap().velocity.angle_between(line.with_y(0.0)) < 0.7;
        let events = run(&mut w, 400.0, |_| {});
        let equipment = &w.kinds.get(&kind.into()).unwrap().equipment;
        let released = events.iter().filter(|(_, e)| matches!(e, Event::Launched { by, component, .. } if *by == ship && equipment[*component].name == "noisemaker")).count();
        (runs, released)
    };
    let (runs, released) = away("std:red_corvette");
    assert!(runs && (1..=4).contains(&released), "{runs} with {released} noisemakers");
    let (runs, released) = away("std:destroyer");
    assert!(!runs && released == 0, "a ship without a sonar does not know of it yet");
}

#[test]
fn a_crew_without_a_sonar_notices_a_torpedo_at_the_last_moment() {
    let mut w = duel(4.0, "std:destroyer", "at = [0, 4000], heading = '90deg', speed = '15kt'", 1);
    let ship = id(&w, "target");
    let torpedo = shoot(&mut w);
    let away = |w: &World| (w.get(torpedo).unwrap().position - w.get(ship).unwrap().position).length();
    while w.torpedoes_near(ship).is_empty() {
        run(&mut w, 0.5, |_| {});
    }
    let first = away(&w);
    assert!((750.0..1000.0).contains(&first), "at {first:.0} m");
    let before = w.get(ship).unwrap().velocity.length();
    run(&mut w, 12.0, |_| {});
    let unit = w.get(ship).unwrap();
    let line = unit.position - w.get(torpedo).unwrap().position;
    assert!(unit.velocity.length() > before && unit.forward().angle_between(line.with_y(0.0)) < 1.4, "it turns away at full speed");
}

#[test]
fn a_missile_draws_no_noisemakers() {
    let text = unit("player", "std:submarine", "blue", "at = [-30000, 0], depth = '60m'") + &unit("ship", "std:red_corvette", "red", "at = [0, 0], heading = '90deg', speed = '12kt'");
    let mut w = sea(&text, 1);
    let ship = id(&w, "ship");
    let from = DVec3::new(0.0, 15.0, -9000.0);
    w.insert(&"std:gannet".into(), w.side("blue"), from, DVec3::Z * 280.0).unwrap();
    run(&mut w, 40.0, |_| {});
    let left = |name: &str| w.get(ship).unwrap().equipment[part(&w, ship, name)].count;
    assert_eq!(left("noisemaker"), 8, "{} clouds of chaff are left", left("decoy"));
}

#[test]
fn a_crew_knows_a_torpedo_by_its_sound() {
    let mut w = duel(4.0, "std:red_corvette", "at = [0, 6000], heading = '180deg', speed = '8kt'", 1);
    let ship = id(&w, "target");
    let torpedo = shoot(&mut w);
    run(&mut w, 5.0, |_| {});
    let heard = w.sounds(ship).iter().find(|s| s.class == Some(Class::Torpedo)).expect("the ship hears it at once");
    assert_eq!(heard.hostile, Some(true));
    let (at, place) = (heard.plot(w.time()).at, w.get(torpedo).unwrap().position);
    let (far, off) = (place.distance(w.get(ship).unwrap().position), at.distance(kazakiri_sim::glam::DVec2::new(place.x, place.z)));
    assert!(off < 0.5 * far, "{off:.0} m off at {far:.0} m");
}

#[test]
fn contradictions_in_torpedoes_are_mistakes() {
    let std = |name: &str| std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../packs/std/units/{name}.toml"))).unwrap();
    let mistakes = |text: &str| {
        let mut library: Library = library();
        add_unit(&mut library, "test:odd", text);
        library.check().into_iter().map(|p| p.to_string()).filter(|p| p.contains("test:odd")).collect::<Vec<_>>().join("\n")
    };
    let torpedo = std("torpedo");
    assert_eq!(mistakes(&torpedo), "");
    let expect = |text: &str, message: &str| {
        let found = mistakes(text);
        assert!(found.contains(message), "{found}");
    };
    expect(&torpedo.replace("type = \"warhead\"", "type = \"warning\"\nbands = []").replace("damage = 300\npenetration = 450\nradius = \"18m\"\nfuse = \"3m\"\nagainst = [\"ship\", \"submarine\"]\narming = \"18s\"\n", ""), "a torpedo without a warhead does no harm");
    expect(&torpedo.replace("class = \"torpedo\"", "class = \"missile\""), "the class \"missile\" contradicts the motion \"torpedo\"");
    let destroyer = std("destroyer");
    expect(&(destroyer.clone() + "\n[components.wire]\ntype = 'wire'\nlength = '1km'\nbreaks_above = '9kt'\n"), "only units with the motion \"torpedo\" have a wire");
    expect(&(destroyer + "\n[components.tube]\ntype = 'launcher'\nunit = 'std:torpedo'\ncount = 1\ndepth = '20m'\n"), "only a submarine, which has a table \"dive\"");
}
