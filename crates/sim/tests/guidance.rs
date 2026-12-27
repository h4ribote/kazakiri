//! Flights of the standard missiles against ships and aircraft, and mistakes in weapon logic.

mod range;

use kazakiri_data::quantity::{Duration, Length, Number};
use kazakiri_data::unit::Motion;
use kazakiri_data::unit::logic::{Block, Law, SignalType};
use kazakiri_sim::damage::closest_approach;
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::logic::{Program, Signal, signals, switches};
use kazakiri_sim::random::Random;
use kazakiri_sim::{Command, Controls, Event, Order, STEP, UnitId, World};
use range::*;

/// Distance at which the fuse of the surface-to-air missile sets off the warhead.
const FUSE: f64 = 12.0;

/// Follows a missile to its end and returns its closest approach to the hull of the target. The callback runs before every step.
fn pursue(w: &mut World, missile: UnitId, target: UnitId, longest: f64, mut each: impl FnMut(&mut World) -> Vec<Command>) -> f64 {
    let mut closest = f64::MAX;
    for _ in 0..(longest / STEP) as usize {
        let orders = each(w);
        let (Some(m), Some(t)) = (w.get(missile), w.get(target)) else { break };
        if !t.alive() {
            break;
        }
        // A missile that has reached the target and flies on is of no interest any more.
        if closest < 50.0 && t.distance(m.position) > 60.0 {
            break;
        }
        closest = closest.min(closest_approach(t, m.position, (m.velocity - t.velocity) * STEP).0);
        w.step(&orders);
    }
    closest
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Defence {
    None,
    /// Turns with about 7 g once the missile is near.
    Turn,
    /// Turns away and dives to the sea.
    Run,
    /// Flies across the line of sight and drops chaff.
    Chaff,
    Jam,
}

/// One engagement of a fighter by a ship with random geometry. Returns the closest approach of the missile.
fn engage(defence: Defence, seed: u64) -> f64 {
    let mut dice = Random::new(seed * 7919 + 13);
    let mut between = |low: f64, high: f64| low + (high - low) * dice.roll();
    let (distance, bearing, height) = (between(8_000.0, 22_000.0), between(-3.1, 3.1), between(300.0, 6000.0));
    let (offset, speed) = (between(-1.0, 1.0), between(230.0, 290.0));
    // Pilots do not turn exactly across the line of sight.
    let skill = between(-0.3, 0.3);
    let mut w = world("test:sea", seed);
    let ship = add(&mut w, "test:warship", RED, DVec3::new(0.0, 3.0, 0.0), DVec3::ZERO);
    let out = DVec3::new(bearing.sin(), 0.0, -bearing.cos());
    let velocity = DQuat::from_rotation_y(offset) * -out * speed;
    let kind = if defence == Defence::Jam { "test:jamming_fighter" } else { "test:fighter" };
    let fighter = add(&mut w, kind, BLUE, out * distance + DVec3::Y * height - velocity * 3.0, velocity);
    let fly = |controls: Controls| Command { unit: fighter, order: Order::Fly(controls) };
    let cruise = Controls { aim: Some(velocity), lever: 0.9, gear: false, ..Default::default() };
    for _ in 0..(3.0 / STEP) as usize {
        w.step(&[fly(cruise.clone())]);
    }
    let contact = w.known(ship).first().map(|c| c.id);
    let missile = w.release(&"std:shrike".into(), ship, DVec3::Y * 15.0, (out + DVec3::Y).normalize() * 40.0, contact).unwrap();
    let side = if seed.is_multiple_of(2) { 1.0 } else { -1.0 };
    let mut last_drop = 0.0;
    pursue(&mut w, missile, fighter, 60.0, |w| {
        let (Some(m), Some(f)) = (w.get(missile), w.get(fighter)) else { return vec![] };
        let gap = f.position - m.position;
        let level = f.velocity.with_y(0.0).normalize();
        let (position, going) = (f.position, f.velocity);
        let aim = match defence {
            Defence::Turn if gap.length() < 6000.0 => level.cross(DVec3::Y) * side,
            Defence::Run => position.with_y(0.0).normalize() + DVec3::Y * ((40.0 - position.y) / 1500.0).clamp(-0.7, 0.2),
            Defence::Chaff if gap.length() < 7000.0 => {
                let across = gap.with_y(0.0).normalize().cross(DVec3::Y);
                DQuat::from_rotation_y(skill) * across * across.dot(level).signum()
            }
            _ => velocity,
        };
        if defence == Defence::Chaff && gap.length() < 5000.0 && w.time() - last_drop > 0.8 {
            last_drop = w.time();
            w.insert(&"std:chaff".into(), BLUE, position, going).unwrap();
        }
        let lever = if aim == velocity { 0.9 } else { 1.1 };
        vec![fly(Controls { aim: Some(aim), lever, gear: false, ..Default::default() })]
    })
}

/// Runs numbered cases on all processors and returns the results in their order.
fn all<T: Send>(cases: u64, run: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut results: Vec<(u64, T)> = std::thread::scope(|s| {
        let run = &run;
        let work: Vec<_> = (0..threads).map(|t| s.spawn(move || (t as u64..cases).step_by(threads).map(|i| (i, run(i))).collect::<Vec<_>>())).collect();
        work.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    results.sort_by_key(|r| r.0);
    results.into_iter().map(|r| r.1).collect()
}

/// Share of the engagements in which the missile comes within the reach of its fuse.
fn hit_rate(defence: Defence) -> f64 {
    let mut misses = all(160, |i| engage(defence, i));
    misses.sort_by(f64::total_cmp);
    let share = misses.iter().filter(|m| **m < FUSE).count() as f64 / misses.len() as f64;
    println!("{defence:?}: {:.0} % hit, median miss {:.1} m", share * 100.0, misses[80]);
    share
}

#[test]
fn every_defence_helps_without_being_perfect() {
    let straight = hit_rate(Defence::None);
    assert!(straight > 0.95, "{straight}");
    for (defence, low, high) in [(Defence::Turn, 0.4, 0.85), (Defence::Run, 0.1, 0.6), (Defence::Chaff, 0.3, 0.8), (Defence::Jam, 0.1, 0.6)] {
        let rate = hit_rate(defence);
        assert!((low..high).contains(&rate), "{defence:?}: {rate}");
    }
}

#[test]
fn a_straight_flight_is_hit_at_15_km() {
    for (east, climb) in [(-230.0, 0.0), (0.0, 0.0), (120.0, 20.0)] {
        let mut w = sea();
        let ship = add(&mut w, "test:warship", RED, DVec3::Y * 3.0, DVec3::ZERO);
        let velocity = DVec3::new(east, climb, 100.0);
        let fighter = add(&mut w, "test:plane", BLUE, at(15.0, 0.0, 3000.0) - velocity * 5.0, velocity);
        run_turning(&mut w, fighter, 0.0, 5.0);
        let contact = w.known(ship)[0].id;
        let toward = w.get(fighter).unwrap().position.normalize() * 40.0;
        let missile = w.release(&"std:shrike".into(), ship, DVec3::Y * 15.0, toward, Some(contact)).unwrap();
        let miss = pursue(&mut w, missile, fighter, 60.0, |w| {
            w.put(fighter, w.get(fighter).unwrap().position + velocity * STEP, velocity);
            vec![]
        });
        assert!(miss < 5.0, "missed by {miss:.1} m");
    }
}

/// What a flight of the anti-ship missile was like.
struct Strike {
    miss: f64,
    seconds: f64,
    /// Highest point after the descent and before the last kilometres.
    cruise: f64,
    /// Highest and lowest point within the last 2 km.
    last: (f64, f64),
}

/// Launches an anti-ship missile at a ship that keeps turning, after which nobody reports the ship any more.
fn strike(distance: f64, seed: u64) -> Strike {
    let mut dice = Random::new(seed * 104_729 + 5);
    let mut between = |low: f64, high: f64| low + (high - low) * dice.roll();
    let (bearing, height, course, offset) = (between(-3.0, 3.0), between(150.0, 1500.0), between(-3.0, 3.0), between(-0.7, 0.7));
    let mut w = world("test:sea", seed);
    let ship = add(&mut w, "test:warship", RED, DVec3::Y * 3.0, DQuat::from_rotation_y(course) * DVec3::X * 15.0);
    let out = DVec3::new(bearing.sin(), 0.0, -bearing.cos());
    let velocity = DQuat::from_rotation_y(offset) * -out * 250.0;
    let bomber = add(&mut w, "test:silent_bomber", BLUE, out * distance + DVec3::Y * height, velocity);
    // Radius of the turn 900 m.
    let turning = 15.0 * 15.0 / 900.0;
    run_turning(&mut w, ship, turning, 10.0);
    let contact = w.known(bomber).first().expect("the ship is not in sight").id;
    let missile = w.release(&"std:gannet".into(), bomber, out * distance + DVec3::Y * height, velocity, Some(contact)).unwrap();
    let mut s = Strike { miss: 0.0, seconds: 0.0, cruise: 0.0, last: (0.0, f64::MAX) };
    let start = w.time();
    s.miss = pursue(&mut w, missile, ship, 200.0, |w| {
        let (Some(m), Some(t)) = (w.get(missile), w.get(ship)) else { return vec![] };
        let gap = m.position.distance(t.position);
        s.seconds = w.time() - start;
        if s.seconds > 40.0 && gap > 6000.0 {
            s.cruise = s.cruise.max(m.position.y);
        }
        if gap < 2000.0 && gap > 50.0 {
            s.last = (s.last.0.max(m.position.y), s.last.1.min(m.position.y));
        }
        let right = t.velocity.cross(DVec3::Y).normalize();
        let going = (t.velocity + right * turning * STEP).normalize() * 15.0;
        w.put(ship, t.position + going * STEP, going);
        vec![]
    });
    s
}

#[test]
fn the_anti_ship_missile_finds_a_turning_ship_from_40_km() {
    let flights = all(120, |i| strike(40_000.0, i));
    let hits = flights.iter().filter(|s| s.miss < 6.0).count();
    let worst = |value: fn(&Strike) -> f64| flights.iter().map(value).fold(0.0, f64::max);
    println!("{hits} of 120 hit, longest flight {:.0} s, cruise below {:.1} m, end below {:.1} m", worst(|s| s.seconds), worst(|s| s.cruise), worst(|s| s.last.0));
    assert!(hits >= 114);
    for s in flights.iter().filter(|s| s.miss < 6.0) {
        // 40 km at Mach 0.85 take 138 s, and a launch to the side adds some seconds.
        assert!((130.0..165.0).contains(&s.seconds), "{:.0} s", s.seconds);
        assert!(s.cruise < 18.0 && s.last.0 < 8.0 && s.last.1 > 1.0, "cruise {:.1} m, end {:.1} to {:.1} m", s.cruise, s.last.1, s.last.0);
    }
}

#[test]
fn the_anti_ship_missile_reaches_45_km_and_not_much_more() {
    assert!(strike(45_000.0, 3).miss < 6.0);
    assert!(strike(56_000.0, 3).miss > 1000.0);
}

/// Number of skimming missiles out of 100, each from another direction, that a missile comes close enough to shoot down from about a distance. It is released with a rise per metre of way toward the target.
fn shot_down(unit: &str, distance: f64, rise: f64, fuse: f64) -> usize {
    let misses = all(100, |seed| {
        let mut w = world("test:sea", seed);
        let ship = add(&mut w, "test:warship", RED, DVec3::Y * 3.0, DVec3::ZERO);
        let bearing = seed as f64;
        let out = DVec3::new(bearing.sin(), 0.0, -bearing.cos());
        let bomber = add(&mut w, "test:silent_bomber", BLUE, out * 24_000.0 + DVec3::Y * 200.0, -out * 250.0);
        run(&mut w, 1.0);
        let contact = w.known(bomber)[0].id;
        let place = out * 24_000.0 + DVec3::Y * 200.0;
        let threat = w.release(&"std:gannet".into(), bomber, place, -out * 250.0, Some(contact)).unwrap();
        w.put(bomber, at(200.0, 200.0, 100.0), DVec3::X);
        let near = distance * (1.0 + 0.005 * seed as f64);
        while w.get(threat).unwrap().position.length() > near {
            w.step(&[]);
        }
        let height = w.get(threat).unwrap().position.y;
        assert!(height < 20.0, "{height:.0} m high");
        let known = w.known(ship).last().expect("the missile is not in sight").id;
        let toward = (out + DVec3::Y * rise).normalize() * 40.0;
        let missile = w.release(&unit.into(), ship, DVec3::Y * 15.0, toward, Some(known)).unwrap();
        pursue(&mut w, missile, threat, 40.0, |_| vec![])
    });
    misses.iter().filter(|m| **m < fuse).count()
}

#[test]
fn the_ship_can_shoot_down_a_skimming_missile() {
    // The last one leaves its tube straight up and has to turn over first.
    for (unit, distance, rise, fuse) in [("std:shrike", 8_000.0, 0.2, FUSE), ("std:shrike_light", 5_000.0, 0.2, 8.0), ("std:shrike_upright", 5_000.0, 1000.0, 8.0)] {
        let hits = shot_down(unit, distance, rise, fuse);
        println!("{hits} of 100 skimming missiles shot down by {unit}");
        assert!(hits >= 60, "{unit}: {hits}");
    }
}

/// Chases a target that crosses 5 m above the sea with a surface-to-air missile, which starts at a height and speed on a course that leads into the water in front of the target. Returns the lowest height of the missile until it has passed the target.
fn chase_low(height: f64, speed: f64, slope: f64) -> f64 {
    let mut w = sea();
    let ship = add(&mut w, "test:warship", RED, DVec3::Y * 3.0, DVec3::ZERO);
    let distance = height / slope + speed;
    let plane = add(&mut w, "test:plane", BLUE, DVec3::new(distance, 5.0, 0.0), DVec3::new(-150.0, 0.0, -150.0));
    run_turning(&mut w, plane, 0.0, 2.0);
    let contact = w.known(ship)[0].id;
    let velocity = DVec3::new(1.0, -slope, 0.0).normalize() * speed;
    let missile = w.release(&"std:shrike".into(), ship, DVec3::Y * height, velocity, Some(contact)).unwrap();
    let mut lowest = f64::MAX;
    pursue(&mut w, missile, plane, 20.0, |w| {
        let end = w.events().iter().find_map(|e| if let Event::Gone { unit, at } = e { (*unit == missile).then_some(at.y) } else { None });
        lowest = lowest.min(w.get(missile).map(|m| m.position.y).or(end).unwrap_or(f64::MAX));
        if let Some((place, going)) = w.get(plane).map(|p| (p.position, p.velocity)) {
            w.put(plane, place + going * STEP, going);
        }
        vec![]
    });
    lowest
}

#[test]
fn a_missile_that_chases_a_low_target_stays_above_the_sea() {
    for height in [15.0, 30.0, 60.0, 120.0, 250.0, 500.0, 1000.0, 2000.0] {
        for speed in [300.0, 450.0, 600.0, 800.0] {
            for slope in [0.03, 0.06, 0.12, 0.25, 0.5] {
                // The first course leads into the water within some seconds, and steep dives begin high enough to be ended.
                if !(1.0..10.0).contains(&(height / (slope * speed))) || (slope == 0.5 && height < 1000.0) {
                    continue;
                }
                let lowest = chase_low(height, speed, slope);
                assert!(lowest > 0.5, "from {height} m with {speed} m/s and a slope of {slope}: down to {lowest:.1} m");
            }
        }
    }
}

#[test]
fn a_seeker_searches_around_the_expected_place() {
    // The ship has left the place that the missile was told by several kilometres, across the line of flight.
    let mut w = sea();
    let ship = add(&mut w, "test:warship", RED, DVec3::Y * 3.0, DVec3::ZERO);
    let bomber = add(&mut w, "test:silent_bomber", BLUE, at(0.0, 25.0, 300.0), DVec3::Z * 250.0);
    run(&mut w, 1.0);
    let contact = w.known(bomber)[0].id;
    let missile = w.release(&"std:gannet".into(), bomber, at(0.0, 25.0, 300.0), DVec3::Z * 250.0, Some(contact)).unwrap();
    w.put(ship, at(17.0, -3.0, 3.0), DVec3::X * 0.1);
    let miss = pursue(&mut w, missile, ship, 172.0, |_| vec![]);
    assert!(miss < 6.0, "missed by {miss:.0} m");
}

#[test]
fn reports_of_the_net_guide_a_missile() {
    let mut w = sea();
    let ship = add(&mut w, "test:warship", RED, DVec3::Y * 3.0, DVec3::ZERO);
    let plane = add(&mut w, "test:plane", BLUE, at(18.0, 0.0, 3000.0), DVec3::Z * 250.0);
    run_turning(&mut w, plane, 0.0, 4.0);
    let contact = w.known(ship)[0].id;
    let missile = w.release(&"std:shrike".into(), ship, DVec3::Y * 15.0, DVec3::Y * 40.0, Some(contact)).unwrap();
    // The turn makes the course known at the launch useless.
    run_turning(&mut w, plane, 60.0, 5.0);
    let place = w.get(plane).unwrap().position;
    let Signal::Track { position, .. } = w.get(missile).unwrap().signal("uplink.track") else { panic!("no report") };
    assert!(position.distance(place) < 100.0);
    // Without reports the last one moves on along its course.
    w.step(&[Command { unit: ship, order: Order::Switch("link".into(), false) }]);
    run_turning(&mut w, plane, 60.0, 7.0);
    let m = w.get(missile).unwrap();
    assert_eq!(m.signal("uplink.track"), Signal::Empty);
    let Signal::Track { position, .. } = m.signal("launch.track") else { panic!("no memory of the target") };
    assert!(position.distance(w.get(plane).unwrap().position) > 500.0);
}

#[test]
fn engines_hold_the_speed_and_turns_cost_it() {
    let mut w = sea();
    let missile = add(&mut w, "std:gannet", BLUE, DVec3::Y * 300.0, DVec3::X * 250.0);
    run(&mut w, 30.0);
    let m = w.get(missile).unwrap();
    // Mach 0.85 near the sea.
    assert!((m.velocity.length() - 289.0).abs() < 4.0 && (m.position.y - 15.0).abs() < 1.0, "{:.0} m/s at {:.1} m", m.velocity.length(), m.position.y);
    assert!(m.input("power") == Some(1.0) && (m.attitude * DVec3::X).y.abs() < 0.01);

    // Two missiles without an engine at the same height, one of them turning after its target.
    let mut library = range().library.clone();
    let mut entry = library.units[&"std:shrike".into()].clone();
    let mut unit = (*entry.value).clone();
    let Motion::Missile(motion) = &mut unit.motion else { panic!("not a missile") };
    motion.stages.clear();
    entry.value = unit.into();
    library.units.insert("test:glider".into(), entry);
    let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
    let speed_after = |target: DVec3| {
        let mut w = World::new(&library, &kinds, &"test:sea".into(), 1).unwrap();
        let ship = add(&mut w, "test:warship", RED, DVec3::Y * 3.0, DVec3::ZERO);
        let plane = add(&mut w, "test:plane", BLUE, target, DVec3::X * 100.0);
        run(&mut w, 2.0);
        let contact = w.known(ship)[0].id;
        let missile = w.release(&"test:glider".into(), ship, DVec3::Y * 3000.0, DVec3::X * 800.0, Some(contact)).unwrap();
        run_turning(&mut w, plane, 0.0, 6.0);
        w.get(missile).unwrap().velocity.length()
    };
    let (straight, turning) = (speed_after(at(25.0, 0.0, 3000.0)), speed_after(at(8.0, 8.0, 3000.0)));
    assert!(turning < straight - 10.0, "{turning:.0} m/s after turning, {straight:.0} m/s straight on");
}

/// Drops a bomb and returns the time of its fall and the place where it ends.
fn fall(w: &mut World, from: DVec3, velocity: DVec3) -> (f64, DVec3) {
    let bomb = add(w, "test:bomb", BLUE, from, velocity);
    let start = w.time();
    for _ in 0..(30.0 / STEP) as usize {
        w.step(&[]);
        let end = w.events().iter().find_map(|e| if let Event::Gone { unit, at } = e { (*unit == bomb).then_some(*at) } else { None });
        if let Some(at) = end {
            return (w.time() - start, at);
        }
    }
    panic!("the bomb is still at {:?}", w.get(bomb).map(|u| u.position));
}

#[test]
fn missiles_end_at_the_surface_or_after_their_lifetime() {
    // A fall without drag takes the square root of 2 h / g.
    let expected = |height: f64| (2.0 * height / 9.80665).sqrt();
    let (time, at) = fall(&mut sea(), DVec3::Y * 1000.0, DVec3::X * 200.0);
    assert!((time - expected(1000.0)).abs() < 0.05 && at.y.abs() < 0.1 && (at.x - 200.0 * expected(1000.0)).abs() < 3.0, "after {time:.2} s at {at}");
    let (time, at) = fall(&mut world("test:island", 1), DVec3::Y * 650.0, DVec3::X * 10.0);
    assert!((time - expected(50.0)).abs() < 0.05 && (at.y - 600.0).abs() < 0.1, "after {time:.2} s at {at}");

    let mut w = sea();
    let missile = add(&mut w, "std:shrike", BLUE, DVec3::Y * 9000.0, DVec3::Y * 300.0);
    let cloud = add(&mut w, "std:chaff", BLUE, DVec3::Y * 9000.0, DVec3::X * 250.0);
    run(&mut w, 5.0);
    let c = w.get(cloud).unwrap();
    assert!(c.velocity.length() < 2.0 && c.position.x < 120.0 && c.position.y < 9000.0);
    run(&mut w, 44.0);
    assert!(w.get(missile).is_some() && w.get(cloud).is_none());
    run(&mut w, 1.5);
    assert!(w.get(missile).is_none(), "outlives its lifetime of 50 s");
}

#[test]
fn missiles_end_where_they_meet_a_slope() {
    // The slope of the hill lies between 1 and 3 km from its center.
    for (from, velocity) in [(at(-3.4, 0.0, 130.0), DVec3::new(289.0, -20.0, 0.0)), (at(-2.3, 0.0, 140.0), DVec3::new(700.0, 5.0, 40.0)), (at(1.2, 0.3, 260.0), DVec3::new(300.0, -150.0, 0.0)), (at(0.0, 1.5, 230.0), DVec3::new(0.0, -60.0, -90.0))] {
        let mut w = world("test:hill", 1);
        let (time, at) = fall(&mut w, from, velocity);
        let ground = w.terrain.surface(at.x, at.z);
        assert!(time < 10.0 && ground > 5.0 && (at.y - ground).abs() < 0.5, "from {from}: after {time:.2} s at {at} above ground of {ground:.1} m");
    }
}

#[test]
fn drag_stops_a_missile_but_never_turns_it_around() {
    let mut library = range().library.clone();
    let mut entry = library.units[&"test:bomb".into()].clone();
    let mut unit = (*entry.value).clone();
    let Motion::Missile(motion) = &mut unit.motion else { panic!("not a missile") };
    motion.drag = 2.0;
    entry.value = unit.into();
    library.units.insert("test:parachute".into(), entry);
    let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
    let mut w = World::new(&library, &kinds, &"test:sea".into(), 1).unwrap();
    let missile = add(&mut w, "test:parachute", BLUE, DVec3::Y * 1000.0, DVec3::X * 300.0);
    for _ in 0..(10.0 / STEP) as usize {
        let before = w.get(missile).unwrap().velocity;
        w.step(&[]);
        let v = w.get(missile).unwrap().velocity;
        assert!(v.x >= 0.0 && v.length() < before.length() + 0.1, "{v} after {before}");
    }
    // Weight and drag are equal at the square root of 2 g / (density * drag).
    let v = w.get(missile).unwrap().velocity;
    assert!((v.y + (2.0 * 9.80665 / (1.12 * 2.0f64)).sqrt()).abs() < 0.1 && v.x < 0.1, "sinks with {v}");
}

#[test]
fn equal_seeds_give_equal_flights() {
    let results = || all(12, |i| engage([Defence::Turn, Defence::Chaff, Defence::Jam][i as usize % 3], i).to_bits());
    assert_eq!(results(), results());
}

/// Error of the logic of the surface-to-air missile after a change.
fn mistake(change: impl FnOnce(&mut kazakiri_data::IndexMap<String, Block>)) -> String {
    let mut unit = (*range().library.units[&"std:shrike".into()].value).clone();
    change(&mut unit.logic);
    Program::compile(&unit).map(|_| ()).expect_err("the mistake was accepted").to_string()
}

fn guide(input: &str) -> Block {
    Block::Guide { input: input.into(), law: Law::ProNav(4.0) }
}

#[test]
fn mistakes_in_logic_are_explained() {
    let e = mistake(|l| {
        l.insert("attack".into(), guide("seeker.trak"));
    });
    assert!(e.contains("attack: there is no signal \"seeker.trak\"; did you mean \"seeker.track\""), "{e}");
    let e = mistake(|l| {
        l.insert("attack".into(), guide("distance"));
    });
    assert!(e.contains("attack: \"distance\" is a number, but a target is needed; known: launch.track, seeker.track"), "{e}");
    let e = mistake(|l| {
        l.insert("seeker.onn".into(), Block::Present { input: "expected".into() });
    });
    assert!(e.contains("seeker.onn: there is no switch with this name; did you mean \"seeker.on\""), "{e}");
    let e = mistake(|l| {
        l.insert("spare".into(), guide("expected"));
    });
    assert!(e.contains("spare: no block reads this signal"), "{e}");
    let e = mistake(|l| {
        l.insert("expected".into(), Block::Hold { input: "target".into(), time: Duration(1.0) });
    });
    assert!(e.contains("in a circle: expected <- target <- expected"), "{e}");
    let e = mistake(|l| {
        l.insert("warhead.detonate".into(), Block::Range { input: "expected".into() });
    });
    assert!(e.contains("warhead.detonate: the block gives a number, but a flag is needed here"), "{e}");
    let e = mistake(|l| {
        l.insert("seeker.jam".into(), guide("expected"));
        l.insert("near".into(), Block::Compare { input: "distance".into(), above: None, below: None });
        l.insert("target".into(), Block::Select { first: vec![] });
    });
    for part in ["seeker.jam: a component already", "near: a comparison needs", "target: \"first\" needs"] {
        assert!(e.contains(part), "every mistake is listed: {e}");
    }
}

#[test]
fn signals_and_switches_are_listed() {
    let unit = &range().library.units[&"std:shrike".into()].value;
    let (signals, switches) = (signals(unit), switches(unit));
    assert!(signals.contains(&("uplink.track".into(), SignalType::Target)) && signals.contains(&("self.speed".into(), SignalType::Number)));
    assert_eq!(switches, [("steer".into(), SignalType::Vector), ("seeker.on".into(), SignalType::Flag), ("seeker.cue".into(), SignalType::Target), ("warhead.detonate".into(), SignalType::Flag)]);
}

#[test]
fn the_order_of_blocks_does_not_matter() {
    let r = range();
    let mut library = r.library.clone();
    let mut entry = library.units[&"std:shrike".into()].clone();
    let mut unit = (*entry.value).clone();
    unit.logic.reverse();
    entry.value = unit.into();
    library.units.insert("test:reversed".into(), entry);
    let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
    let fly = |kind: &str| {
        let mut w = World::new(&library, &kinds, &"test:sea".into(), 1).unwrap();
        let ship = add(&mut w, "test:warship", RED, DVec3::Y * 3.0, DVec3::ZERO);
        add(&mut w, "test:plane", BLUE, at(12.0, 0.0, 3000.0), DVec3::X * 100.0);
        run(&mut w, 2.0);
        let contact = w.known(ship)[0].id;
        let missile = w.release(&kind.into(), ship, DVec3::Y * 15.0, DVec3::Y * 40.0, Some(contact)).unwrap();
        run(&mut w, 8.0);
        w.get(missile).unwrap().position
    };
    assert_eq!(fly("std:shrike"), fly("test:reversed"));
}

/// Values of a signal over time in the logic of a missile that flies at a target 12 km away.
fn observe(blocks: Vec<(&str, Block)>, name: &str, times: &[f64]) -> Vec<Signal> {
    let mut library = range().library.clone();
    let mut entry = library.units[&"std:shrike".into()].clone();
    let mut unit = (*entry.value).clone();
    unit.logic = blocks.into_iter().map(|(n, b)| (n.to_string(), b)).collect();
    entry.value = unit.into();
    library.units.insert("test:logic".into(), entry);
    let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
    let mut w = World::new(&library, &kinds, &"test:sea".into(), 1).unwrap();
    let missile = add(&mut w, "test:logic", RED, DVec3::Y * 3000.0, DVec3::X * 300.0);
    let mut values = vec![];
    for t in times {
        let left = t - w.time();
        run(&mut w, left);
        values.push(w.get(missile).unwrap().signal(name));
    }
    values
}

#[test]
fn blocks_treat_empty_inputs_as_described() {
    let early = || Block::Compare { input: "self.time".into(), above: None, below: Some(Number(1.0)) };
    let steer = || ("steer", guide("launch.track"));
    let flag = |b: Block| observe(vec![steer(), ("early", early()), ("seeker.on", b)], "seeker.on", &[0.5, 1.5]).iter().map(|s| s.flag()).collect::<Vec<_>>();
    let (nothing, soon) = ("launch.track".to_string(), "early".to_string());
    assert_eq!(observe(vec![steer(), ("seeker.on", Block::Present { input: nothing })], "seeker.on", &[0.5]), [Signal::Flag(false)]);
    assert_eq!(flag(Block::Latch { input: soon.clone() }), [true, true]);
    assert_eq!(flag(Block::Not { input: soon.clone() }), [false, true]);
    assert_eq!(flag(Block::Any { inputs: vec![soon.clone()] }), [true, false]);

    let empty = observe(vec![steer(), ("early", early()), ("seeker.on", Block::Latch { input: soon.clone() })], "steer", &[0.5]);
    assert_eq!(empty, [Signal::Empty]);
    let when = |otherwise: Option<String>| Block::When { condition: soon.clone(), then: "self.altitude".into(), otherwise };
    let read = |b: Block| observe(vec![steer(), ("early", early()), ("value", b), ("seeker.on", Block::Present { input: "value".into() })], "value", &[0.5, 1.5, 3.5]);
    let chosen = read(when(None));
    assert!(matches!(chosen[..], [Signal::Number(_), Signal::Empty, Signal::Empty]));
    let chosen = read(when(Some("self.speed".into())));
    assert!(matches!(chosen[..], [Signal::Number(_), Signal::Number(v), _] if v < 1000.0));
    // A held value stays for its time after the input has become empty.
    let blocks = vec![steer(), ("early", early()), ("value", when(None)), ("held", Block::Hold { input: "value".into(), time: Duration(1.0) }), ("seeker.on", Block::Present { input: "held".into() })];
    assert!(matches!(observe(blocks, "held", &[0.5, 1.5, 3.5])[..], [Signal::Number(_), Signal::Number(_), Signal::Empty]));
    // Without a target the missile still holds its height.
    let skim = vec![("away", guide("launch.track")), ("steer", Block::Skim { input: "away".into(), height: Length(2990.0) })];
    assert!(matches!(observe(skim, "steer", &[0.5])[..], [Signal::Vector(_)]));
}

#[test]
fn a_skimming_missile_climbs_over_land() {
    let mut w = world("test:hill", 1);
    let missile = add(&mut w, "std:gannet", BLUE, at(-9.0, 0.3, 200.0), DVec3::X * 250.0);
    let mut lowest = f64::MAX;
    for _ in 0..(60.0 / STEP) as usize {
        w.step(&[]);
        let m = w.get(missile).expect("the missile hit the ground");
        lowest = lowest.min(m.position.y - w.terrain.surface(m.position.x, m.position.z));
    }
    assert!(lowest > 3.0, "{lowest:.1} m above the ground");
    let height = w.get(missile).unwrap().position.y;
    assert!((height - 15.0).abs() < 2.0, "{height:.0} m high after the island");
}
