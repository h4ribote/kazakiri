//! Ballistic missiles from the raising on their carrier to the place that they fall on, and the batteries that stop them.

mod support;

use kazakiri_data::unit::Class;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Command, Drive, Event, Order, UnitId, World};
use support::*;

/// Two meadows in the sea, one around the middle and one in the north.
const SHORES: &str = "name = 'Shores'\nsize = '160km'\nlayers.near = { type = 'plateau', at = [0, 0], radius = '3km', height = '40m', blend = '800m' }\nlayers.far = { type = 'plateau', at = [0, 60000], radius = '4km', height = '40m', blend = '800m' }";
/// Distance between the two in metres.
const APART: f64 = 60_000.0;

/// World with a set up carrier of the red side in the middle, and other units, which stand in the north if they defend it.
fn shores(kind: &str, more: &str, seed: u64) -> (World, UnitId) {
    let mut library = library();
    add_map(&mut library, "test:shores", SHORES);
    let text = format!("[units.carrier]\nunit = '{kind}'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{more}");
    let w = try_world(library, "test:shores", &text, seed).unwrap_or_else(|e| panic!("{e}"));
    let id = id(&w, "carrier");
    (w, id)
}

fn order(w: &mut World, unit: UnitId, order: Order) -> Vec<Event> {
    w.step(&[Command { unit, order }]);
    w.events().to_vec()
}

/// A human in the carrier fires at a place in the north.
fn launch(w: &mut World, carrier: UnitId, distance: f64) -> UnitId {
    order(w, carrier, Order::Drive(Drive { brake: true, ..Drive::default() }));
    order(w, carrier, Order::Spot(Some(DVec2::new(0.0, -distance))));
    let events = order(w, carrier, Order::Launch("launcher".into()));
    events.iter().find_map(|e| if let Event::Launched { unit, .. } = e { Some(*unit) } else { None }).unwrap_or_else(|| panic!("nothing is launched: {events:?}"))
}

/// End of a flight: its time, greatest height, speed and angle below the horizon in degrees at the end, and distance from the place.
struct Shot {
    time: f64,
    top: f64,
    speed: f64,
    fall: f64,
    miss: f64,
}

fn fly(kind: &str, distance: f64, seed: u64) -> Shot {
    let (mut w, carrier) = shores(kind, "set_up = true\n", seed);
    let missile = launch(&mut w, carrier, distance);
    let start = w.time();
    let mut shot = Shot { time: 0.0, top: 0.0, speed: 0.0, fall: 0.0, miss: f64::MAX };
    while let Some(m) = w.get(missile).filter(|m| m.alive()) {
        let off = DVec3::new(0.0, 0.0, -distance) - m.position;
        shot = Shot { time: w.time() - start, top: shot.top.max(m.position.y), speed: m.velocity.length(), fall: -m.velocity.normalize().y.asin().to_degrees(), miss: off.with_y(0.0).length() };
        w.step(&[]);
    }
    shot
}

#[test]
fn ballistic_missiles_climb_high_and_fall_steeply_on_their_place() {
    for (kind, distances, error) in [("std:missile_carrier", [20_500.0, 25_000.0, 31_000.0, 60_000.0, 125_000.0], 0.0005), ("std:red_missile_carrier", [20_500.0, 25_000.0, 31_000.0, 60_000.0, 270_000.0], 0.001)] {
        for distance in distances {
            let s = fly(kind, distance, 1);            let told = format!("{kind} from {distance} m: {:.0} s, top {:.0} m, {:.0} m/s, {:.0} degrees, {:.0} m off", s.time, s.top, s.speed, s.fall, s.miss);
            assert!((8_000.0..17_000.0).contains(&s.top) && s.speed > 500.0 && s.fall > 30.0 && s.miss < 15.0 + 4.0 * error * distance, "{told}");
        }
    }
}

#[test]
fn shots_scatter_around_the_place() {
    let mean = |kind: &str| (1..=8).map(|seed| fly(kind, APART, seed).miss).sum::<f64>() / 8.0;
    let [blue, red] = ["std:missile_carrier", "std:red_missile_carrier"].map(mean);
    assert!((15.0..70.0).contains(&blue) && (35.0..130.0).contains(&red) && blue < red, "{blue:.0} m and {red:.0} m");
}

#[test]
fn a_carrier_raises_its_missile_before_it_fires() {
    for (kind, time, shots) in [("std:missile_carrier", 90.0, 2), ("std:red_missile_carrier", 150.0, 1)] {
        // A human who asks too early is refused.
        let (mut w, carrier) = shores(kind, "", 1);
        order(&mut w, carrier, Order::Drive(Drive { brake: true, ..Drive::default() }));
        order(&mut w, carrier, Order::Spot(Some(DVec2::new(0.0, -APART))));
        let events = order(&mut w, carrier, Order::Launch("launcher".into()));
        assert!(events.iter().any(|e| matches!(e, Event::Refused { reason: Refusal::Folded, .. })), "{events:?}");
        // A crew that is to bombard a zone does it all alone, and the missile leaves straight up.
        let (mut w, carrier) = shores(kind, "orders = { bombard = 'harbor' }\n[zones.harbor]\nat = [0, 60000]\nradius = '500m'", 1);
        let mut rising = vec![];
        let events = run(&mut w, time + 60.0, |w| {
            rising.extend(w.events().iter().filter_map(|e| if let Event::Launched { unit, .. } = e { w.get(*unit).map(|m| m.velocity.normalize().y) } else { None }));
        });
        let fired: Vec<f64> = events.iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == carrier)).map(|(t, _)| *t).collect();
        assert!(fired.len() == shots && fired[0] > time && fired[0] < time + 30.0, "{kind}: {fired:?}");
        assert!(rising.iter().all(|up| *up > 0.99), "{rising:?}");
    }
}

#[test]
fn a_ship_launches_upright_out_of_its_hold() {
    let mut library = library();
    add_map(&mut library, "test:shores", SHORES);
    let text = "[units.ship]\nunit = 'std:red_launch_ship'\nside = 'red'\nstart = { at = [30000, 0] }\norders = { bombard = 'harbor' }\n[zones.harbor]\nat = [0, 60000]\nradius = '300m'";
    let mut w = try_world(library, "test:shores", text, 1).unwrap_or_else(|e| panic!("{e}"));
    let ship = id(&w, "ship");
    let mut rising = vec![];
    let events = run(&mut w, 220.0, |w| {
        rising.extend(w.events().iter().filter_map(|e| if let Event::Launched { unit, .. } = e { w.get(*unit).map(|m| m.velocity.normalize().y) } else { None }));
    });
    let fired: Vec<f64> = events.iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == ship)).map(|(t, _)| *t).collect();
    assert!(fired.len() >= 3 && fired.windows(2).all(|t| t[1] - t[0] > 74.9) && rising.iter().all(|up| *up > 0.99), "{fired:?} with {rising:?}");
    let falls: Vec<f64> = events.iter().filter_map(|(_, e)| if let Event::Exploded { at, .. } = e { Some(DVec2::new(at.x, at.z + APART).length()) } else { None }).collect();
    assert!(!falls.is_empty() && falls.iter().all(|off| *off < 700.0), "{falls:?}");
    let unit = w.get(ship).unwrap();
    assert_eq!(unit.health, unit.kind.def.health, "the missiles leave the ship unhurt");
}

/// How many of a number of missiles come down on the place that some units defend.
fn arrive(kind: &str, defenders: &str, count: u64) -> usize {
    let come = |seed: u64| {
        let (mut w, carrier) = shores(kind, &format!("set_up = true\n{defenders}"), seed);
        let missile = launch(&mut w, carrier, APART);
        let mut last = w.get(missile).unwrap().position;
        while let Some(m) = w.get(missile).filter(|m| m.alive()) {
            last = m.position;
            w.step(&[]);
            // A shot at a missile that still climbs or flies level high above would only be wasted.
            let shoots = w.events().iter().any(|e| matches!(e, Event::Launched { by, .. } if *by != carrier));
            assert!(!shoots || w.get(missile).is_none_or(|m| m.velocity.y < 0.0), "the battery fires at {last:.0}");
        }
        last.y < 100.0
    };
    (1..=count).filter(|seed| come(*seed)).count()
}

fn battery(prefix: &str) -> String {
    [("radar", 0), ("launcher", 250)].map(|(part, x)| format!("[units.{part}]\nunit = 'std:{prefix}sam_{part}'\nside = 'blue'\nstart = {{ at = [{x}, 60500], heading = '180deg' }}\nset_up = true\n")).concat()
}

#[test]
fn only_long_range_batteries_stop_ballistic_missiles() {
    let close = "[units.gun]\nunit = 'std:aa_vehicle'\nside = 'blue'\nstart = { at = [0, 60500], heading = '180deg' }\n[units.outpost]\nunit = 'std:radar_truck'\nside = 'blue'\nstart = { at = [300, 60500] }\n";
    for (kind, units, allowed) in [("std:red_missile_carrier", battery(""), 0..=2), ("std:missile_carrier", battery("red_"), 0..=2), ("std:red_missile_carrier", close.to_string(), 6..=6)] {
        let arrived = arrive(kind, &units, 6);
        assert!(allowed.contains(&arrived), "{arrived} of 6 missiles of {kind} arrive");
    }
}

#[test]
fn radars_see_a_ballistic_missile_long_before_it_falls() {
    let (mut w, carrier) = shores("std:red_missile_carrier", "set_up = true\n[units.outpost]\nunit = 'std:radar_truck'\nside = 'blue'\nstart = { at = [0, 60500] }\n", 1);
    let outpost = id(&w, "outpost");
    let missile = launch(&mut w, carrier, APART);
    let (mut seen, mut end) = (None, 0.0);
    while w.get(missile).is_some_and(|m| m.alive()) {
        w.step(&[]);
        end = w.time();
        if seen.is_none() && w.known(outpost).iter().any(|c| c.hostile && c.class == Class::Missile) {
            seen = Some(end);
        }
    }
    let warning = end - seen.expect("the radar never sees it");
    assert!(warning > 20.0, "{warning:.0} s");
}
