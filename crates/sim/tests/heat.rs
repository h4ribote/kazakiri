//! Optics that sense heat, and flights of the missiles that follow heat or the shape of their target.

mod land;
mod range;
mod support;

use kazakiri_data::unit::Class;
use kazakiri_sim::damage::closest_approach;
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::logic::Signal;
use kazakiri_sim::random::Random;
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Controls, Kinds, Order, STEP, UnitId, World};
use range::{BLUE, RED, add, at, range, run, sea, world};

/// Sets the engine of an aircraft without waiting for it.
fn throttle(w: &mut World, unit: UnitId, power: f64, reheat: f64) {
    let MotionState::Aircraft(state) = &mut w.get_mut(unit).unwrap().motion else { panic!("not an aircraft") };
    (state.power, state.reheat) = (power, reheat);
}

/// Distance in km up to which an optic that finds a heat of 1 at 10 km finds something. The callback adds it at a distance and may change it before every look.
fn found_up_to(place: impl Fn(&mut World, f64) -> UnitId, each: impl Fn(&mut World, UnitId)) -> f64 {
    let mut library = range().library.clone();
    let post = "name = 'Post'\nclass = 'structure'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed', body = ['1m', '1m', '1m'] }\ncomponents.eyes = { type = 'optic', senses = 'heat', range = '10km', period = '0.05s', detects = ['aircraft', 'missile', 'decoy'] }";
    support::add_unit(&mut library, "test:post", post);
    let kinds = Kinds::new(&library).unwrap();
    range::reach(40.0, |distance| {
        let mut w = World::new(&library, &kinds, &"test:sea".into(), 1).unwrap();
        let post = add(&mut w, "test:post", BLUE, DVec3::Y * 3000.0, DVec3::ZERO);
        let target = place(&mut w, distance);
        for _ in 0..12 {
            each(&mut w, target);
            w.step(&[]);
        }
        !w.known(post).is_empty()
    })
}

#[test]
fn heat_is_found_by_its_side_and_its_engine() {
    // Seen from the front, the side and the rear, at full power without reheat.
    let heat = range().library.units[&"std:interceptor".into()].value.heat.unwrap();
    let jet = |course: DVec3| move |w: &mut World, distance: f64| add(w, "test:fighter", RED, at(0.0, distance, 3000.0), course * 1.0);
    let reach = |course: DVec3, power: f64, reheat: f64| found_up_to(jet(course), |w, unit| throttle(w, unit, power, reheat));
    for (course, warm) in [(DVec3::Z, heat.front), (DVec3::X, heat.side), (DVec3::NEG_Z, heat.rear)] {
        let (found, wanted) = (reach(course, 1.0, 0.0), 10.0 * warm.sqrt());
        assert!((found / wanted - 1.0).abs() < 0.02, "{found:.2} km instead of {wanted:.2} km");
    }
    // Idle leaves 0.3 of the heat, and reheat makes it 4 times as large.
    for (power, reheat, factor) in [(0.0, 0.0, 0.3f64), (0.5, 0.0, 0.65), (1.0, 0.5, 2.5), (1.0, 1.0, 4.0)] {
        let (found, wanted) = (reach(DVec3::NEG_Z, power, reheat), 10.0 * (heat.rear * factor).sqrt());
        assert!((found / wanted - 1.0).abs() < 0.02, "with {power} and {reheat}: {found:.2} km instead of {wanted:.2} km");
    }
}

#[test]
fn missiles_and_decoys_are_warm_only_while_they_burn() {
    let mut w = sea();
    let mut library = range().library.clone();
    let post = "name = 'Post'\nclass = 'structure'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed', body = ['1m', '1m', '1m'] }\ncomponents.eyes = { type = 'optic', senses = 'heat', range = '9km', period = '0.05s', detects = ['missile', 'decoy', 'vehicle'] }";
    support::add_unit(&mut library, "test:post", post);
    let kinds = Kinds::new(&library).unwrap();
    let last_seen = |unit: &str, velocity: DVec3| {
        let mut w = World::new(&library, &kinds, &"test:sea".into(), 1).unwrap();
        let post = add(&mut w, "test:post", BLUE, DVec3::Y * 3000.0, DVec3::ZERO);
        add(&mut w, unit, RED, at(0.0, 1.0, 3000.0), velocity);
        let mut last = 0.0f64;
        for _ in 0..(9.0 / STEP) as usize {
            w.step(&[]);
            last = w.known(post).iter().map(|c| c.seen).fold(last, f64::max);
        }
        last
    };
    // The engine of the missile burns for 2.6 s and the flares for 4 s.
    let (missile, flares) = (last_seen("std:kite", DVec3::NEG_Z * 200.0), last_seen("std:chaff", DVec3::NEG_Z * 200.0));
    assert!((missile - 2.6).abs() < 0.15 && (flares - 4.0).abs() < 0.15, "seen for {missile:.2} s and {flares:.2} s");
    assert_eq!(last_seen("std:tank", DVec3::ZERO), 0.0, "what has no heat is never found");
    // The receiver that listens for radars hears nothing of such a missile, but the aircraft sees it.
    let target = add(&mut w, "std:interceptor", BLUE, at(0.0, 0.0, 3000.0), DVec3::NEG_Z * 230.0);
    let shooter = add(&mut w, "test:fighter", RED, at(0.0, -3.0, 3000.0), DVec3::NEG_Z * 260.0);
    let contact = w.observe(RED.unwrap(), target).unwrap();
    w.release(&"std:kite".into(), shooter, at(0.0, -2.9, 3000.0), DVec3::NEG_Z * 260.0, Some(contact)).unwrap();
    run(&mut w, 1.0);
    let seen: Vec<Class> = w.incoming(target).iter().map(|c| c.class).collect();
    assert!(w.threats(target).is_empty() && seen == [Class::Missile], "{seen:?}");
}

#[test]
fn only_missiles_that_come_near_are_an_alarm() {
    let alarm = |place: DVec3, velocity: DVec3| {
        let mut w = sea();
        let target = add(&mut w, "std:interceptor", BLUE, at(0.0, 0.0, 3000.0), DVec3::NEG_Z * 230.0);
        let missile = add(&mut w, "std:kite", RED, place, velocity);
        w.observe(BLUE.unwrap(), missile).unwrap();
        w.incoming(target).len()
    };
    assert_eq!(alarm(at(0.0, 8.0, 3000.0), DVec3::Z * 600.0), 1);
    assert_eq!(alarm(at(2.5, 8.0, 3000.0), DVec3::Z * 600.0), 0, "it passes far away");
    assert_eq!(alarm(at(0.0, 8.0, 3000.0), DVec3::NEG_Z * 600.0), 0, "it flies away");
    assert_eq!(alarm(at(0.0, 20.0, 3000.0), DVec3::Z * 600.0), 0, "it needs longer");
}

/// What a pilot does against a missile that follows heat.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Defence {
    None,
    Turn,
    /// Decoys with full power without reheat.
    Decoys,
    /// Decoys with full reheat.
    HotDecoys,
    /// An idle engine and decoys.
    ColdDecoys,
    /// An idle engine, decoys and a turn.
    All,
}

/// Closest approach of a short range missile that is launched from behind at an aircraft with random geometry.
fn chase(defence: Defence, seed: u64) -> f64 {
    let mut dice = Random::new(seed * 7919 + 29);
    let mut between = |low: f64, high: f64| low + (high - low) * dice.roll();
    let (distance, aside, height) = (between(1200.0, 3000.0), between(-0.8, 0.8), between(800.0, 5000.0));
    let (speed, delay, rise) = (between(210.0, 280.0), between(0.6, 1.4), between(-0.15, 0.15));
    let mut w = world("test:sea", seed);
    let course = DVec3::NEG_Z * speed;
    let target = add(&mut w, "test:fighter", BLUE, DVec3::Y * height, course);
    let line = DQuat::from_rotation_y(aside) * DVec3::new(0.0, -rise, -1.0).normalize();
    let from = DVec3::Y * height - line * distance;
    let shooter = add(&mut w, "test:fighter", RED, from, line * 260.0);
    let contact = w.observe(RED.unwrap(), target).unwrap();
    let power = if defence == Defence::HotDecoys { 1.1 } else { 0.95 };
    throttle(&mut w, target, 0.95, (power > 1.0) as u8 as f64);
    let missile = w.release(&"std:kite".into(), shooter, from + line * 20.0, line * 260.0, Some(contact)).unwrap();
    let side = if seed.is_multiple_of(2) { 1.0 } else { -1.0 };
    let (mut closest, mut dropped) = (f64::MAX, 0.0);
    while let (Some(m), Some(t)) = (w.get(missile), w.get(target).filter(|t| t.alive())) {
        if closest < 50.0 && t.distance(m.position) > 60.0 {
            break;
        }
        closest = closest.min(closest_approach(t, m.position, (m.velocity - t.velocity) * STEP).0);
        let (place, going, warned) = (t.position, t.velocity, w.time() > delay);
        let turns = warned && matches!(defence, Defence::Turn | Defence::All);
        let cold = warned && matches!(defence, Defence::ColdDecoys | Defence::All);
        if warned && !matches!(defence, Defence::None | Defence::Turn) && w.time() - dropped > 1.0 {
            dropped = w.time();
            w.insert(&"std:chaff".into(), BLUE, place - going.normalize() * 8.0, going - DVec3::Y * 25.0).unwrap();
        }
        let aim = if turns { going.with_y(0.0).normalize().cross(DVec3::Y) * side } else { course };
        let controls = Controls { aim: Some(aim), lever: if cold { 0.0 } else { power }, gear: false, ..Default::default() };
        w.step(&[Command { unit: target, order: Order::Fly(controls) }]);
    }
    closest
}

/// Share of the chases in which the missile comes within the reach of its fuse.
fn hit_rate(defence: Defence) -> f64 {
    let misses: Vec<f64> = (0..80).map(|i| chase(defence, i)).collect();
    let share = misses.iter().filter(|m| **m < 8.0).count() as f64 / misses.len() as f64;
    println!("{defence:?}: {:.0} % hit", share * 100.0);
    share
}

#[test]
fn idling_and_decoys_together_usually_save_an_aircraft() {
    let all = [(Defence::None, 0.95, 1.01), (Defence::Turn, 0.5, 0.95), (Defence::Decoys, 0.2, 0.6), (Defence::HotDecoys, 0.8, 1.01), (Defence::ColdDecoys, 0.0, 0.3), (Defence::All, 0.0, 0.25)];
    let rates = all.map(|(defence, ..)| hit_rate(defence));
    for ((defence, low, high), rate) in all.into_iter().zip(rates) {
        assert!((low..high).contains(&rate), "{defence:?}: {rate}");
    }
}

#[test]
fn a_seeker_of_heat_follows_what_it_was_launched_at() {
    // Another aircraft flies some kilometres aside at the same distance and looks as warm.
    let mut w = sea();
    let shooter = add(&mut w, "test:fighter", RED, at(0.0, 0.0, 3000.0), DVec3::NEG_Z * 260.0);
    let [left, right] = [-1.0, 1.0].map(|east| add(&mut w, "test:fighter", BLUE, at(east * 0.4, 2.0, 3000.0), DVec3::NEG_Z * 230.0));
    let contact = w.observe(RED.unwrap(), right).unwrap();
    let missile = w.release(&"std:kite".into(), shooter, at(0.0, 0.1, 3000.0), DVec3::NEG_Z * 260.0, Some(contact)).unwrap();
    run(&mut w, 0.5);
    let Signal::Track { position, .. } = w.get(missile).unwrap().signal("seeker.track") else { panic!("it sees nothing") };
    let far = |unit| position.distance(w.get(unit).unwrap().position);
    assert!(far(right) < far(left), "{:.0} m from its target and {:.0} m from the other one", far(right), far(left));
}

/// Launches the air-to-ground missile at one of three vehicles that drive in a column. Returns its closest approach to the vehicle, and how far the others are away from the place where it ends.
fn stab(seed: u64) -> (f64, f64) {
    let mut dice = Random::new(seed * 104_729 + 3);
    let mut between = |low: f64, high: f64| low + (high - low) * dice.roll();
    let (distance, bearing, height, offset) = (between(2500.0, 8000.0), between(-3.0, 3.0), between(150.0, 1500.0), between(-0.4, 0.4));
    let mut w = land::land_world("test:meadow", "");
    let ground = |w: &World, x: f64, z: f64| DVec3::new(x, w.terrain.surface(x, z) + 1.0, z);
    let pace = 9.0;
    let column = [-60.0, 0.0, 60.0].map(|x| {
        let place = ground(&w, x, 0.0);
        w.insert(&"std:truck".into(), RED, place, DVec3::X * pace).unwrap()
    });
    let out = DVec3::new(bearing.sin(), 0.0, -bearing.cos());
    let from = ground(&w, 0.0, 0.0) + out * distance + DVec3::Y * height;
    let velocity = DQuat::from_rotation_y(offset) * -out * 200.0;
    let plane = w.insert(&"test:target".into(), BLUE, from, velocity).unwrap();
    let contact = w.observe(BLUE.unwrap(), column[1]).unwrap();
    let missile = w.release(&"std:lancet".into(), plane, from, velocity, Some(contact)).unwrap();
    let mut closest = f64::MAX;
    let mut end = from;
    while let Some(m) = w.get(missile) {
        end = m.position;
        let Some(t) = w.get(column[1]).filter(|t| t.alive()) else { break };
        closest = closest.min(closest_approach(t, m.position, (m.velocity - t.velocity) * STEP).0);
        for unit in column {
            let place = w.get(unit).unwrap().position;
            let next = ground(&w, place.x + pace * STEP, place.z);
            support::put(&mut w, unit, next, DVec3::X * pace);
        }
        w.step(&[]);
    }
    let others = [column[0], column[2]].iter().filter_map(|u| w.get(*u)).map(|u| u.position.distance(end)).fold(f64::MAX, f64::min);
    (closest, others)
}

#[test]
fn the_air_to_ground_missile_keeps_to_one_vehicle_of_a_column() {
    let flights: Vec<(f64, f64)> = (0..40).map(stab).collect();
    let hits = flights.iter().filter(|(miss, _)| *miss < 0.5).count();
    println!("{hits} of 40 hit");
    assert!(hits >= 36, "{flights:.1?}");
}
