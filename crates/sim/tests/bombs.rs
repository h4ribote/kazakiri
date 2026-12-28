//! Bombs and rockets that nothing steers: their mark, series, waiting for a target, brakes and bay doors.

mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::Component;
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{Command, Controls, Event, Order, UnitId, World};
use support::*;

/// Aircraft that a human flies, at a place given by its way to the east, its height above the surface and its way to the south.
fn flight(library: Library, map: &str, unit: &str, at: DVec3, velocity: DVec3, others: &str) -> (World, UnitId) {
    let text = format!("[units.own]\nunit = '{unit}'\nside = 'blue'\nstart = {{ at = [0, 0], altitude = '4km', speed = '150m/s' }}\n{others}");
    let mut w = try_world(library, map, &text, 1).unwrap_or_else(|e| panic!("{e}"));
    let own = id(&w, "own");
    let surface = w.terrain.surface(at.x, at.z);
    w.put(own, at + DVec3::Y * surface, velocity);
    (w, own)
}

/// Gives an order in the next step and returns what happens in it.
fn order(w: &mut World, unit: UnitId, order: Order) -> Vec<Event> {
    w.step(&[Command { unit, order }]);
    w.events().to_vec()
}

/// Goes on flying straight ahead.
fn hold(w: &mut World, unit: UnitId) {
    let aim = w.get(unit).unwrap().velocity;
    order(w, unit, Order::Fly(Controls { aim: Some(aim.normalize()), lever: 0.8, ..Controls::default() }));
}

fn launched(events: &[Event]) -> Option<UnitId> {
    events.iter().find_map(|e| if let Event::Launched { unit, .. } = e { Some(*unit) } else { None })
}

/// Places of the explosions within a time.
fn bursts(w: &mut World, seconds: f64) -> Vec<DVec3> {
    run(w, seconds, |_| {}).into_iter().filter_map(|(_, e)| if let Event::Exploded { at, .. } = e { Some(at) } else { None }).collect()
}

/// Velocity to the north that points down by an angle.
fn dive(speed: f64, degrees: f64) -> DVec3 {
    let (down, ahead) = degrees.to_radians().sin_cos();
    DVec3::new(0.0, -down, -ahead) * speed
}

#[test]
fn the_mark_shows_where_bombs_and_rockets_strike() {
    let weapons = [("std:attacker_bombs", "bombs"), ("std:attacker_bombs", "heavy_bombs"), ("std:attacker_low", "retarded_bombs"), ("std:attacker", "rockets")];
    // The hills lie on the main island, which the aircraft crosses to the north.
    for (map, east, south) in [("test:sea", 0.0, 0.0), ("test:archipelago", 7000.0, 7000.0), ("test:archipelago", 5000.0, 5500.0), ("test:archipelago", 9000.0, 3000.0)] {
        for (unit, name) in weapons {
            for (height, speed, degrees) in [(500.0, 200.0, 0.0), (2500.0, 180.0, 0.0), (900.0, 200.0, 20.0), (1200.0, 220.0, 30.0)] {
                let (mut w, own) = flight(library(), map, unit, DVec3::new(east, height, south), dive(speed, degrees), "");
                let weapon = part(&w, own, name);
                // The spread of rockets has nothing to do with the mark.
                let spread = if let Component::Launcher(l) = &w.get(own).unwrap().kind.equipment[weapon].spec { *l.spread } else { 0.0 };
                let mark = w.lay(own, weapon).unwrap();
                let shot = launched(&order(&mut w, own, Order::Launch(name.into()))).expect("a release");
                let mut last = w.get(shot).unwrap().position;
                run(&mut w, 60.0, |w| last = w.get(shot).map_or(last, |u| u.position));
                let (impact, way) = (mark.impact.unwrap(), mark.from.distance(last));
                let miss = impact.distance(last);
                assert!(miss < 5.0 + 3.0 * spread * way, "{name} on {map} at {east:.0}, {height} m high and {degrees} degrees down: {miss:.1} m beside the mark after {way:.0} m");
                assert!(!mark.drop.unwrap().too_low);
            }
        }
    }
}

#[test]
fn a_held_trigger_releases_one_after_the_other() {
    let (mut w, own) = flight(library(), "test:sea", "std:attacker_bombs", DVec3::Y * 1000.0, dive(190.0, 0.0), "");
    let bombs = part(&w, own, "bombs");
    hold(&mut w, own);
    order(&mut w, own, Order::Fire("bombs".into(), true));
    let all = run(&mut w, 0.9, |_| {});
    let times: Vec<f64> = all.iter().filter(|(_, e)| matches!(e, Event::Launched { .. })).map(|(t, _)| *t).collect();
    assert!((4..=5).contains(&times.len()) && times.windows(2).all(|t| t[1] - t[0] > 0.19), "{times:?}");
    order(&mut w, own, Order::Fire("bombs".into(), false));
    let left = w.get(own).unwrap().equipment[bombs].count;
    run(&mut w, 1.0, |_| {});
    assert_eq!((w.get(own).unwrap().equipment[bombs].count, 12 - left as usize), (left, times.len()));
    // Both sides become lighter in turn.
    let kind = w.get(own).unwrap().kind.clone();
    let sides: Vec<f64> = kind.equipment[bombs].mounts.iter().map(|m| m.at.x.signum()).collect();
    assert!(sides.chunks(2).all(|pair| pair[0] == -pair[1]));
}

#[test]
fn bombs_wait_until_their_mark_passes_the_chosen_target() {
    let hulk = "[units.hulk]\nunit = 'std:target_hulk'\nside = 'red'\nstart = { at = [0, 6000] }\n";
    for spot in [false, true] {
        let (mut w, own) = flight(library(), "test:sea", "std:attacker_bombs", DVec3::new(20.0, 1500.0, 0.0), dive(190.0, 0.0), hulk);
        let bombs = part(&w, own, "bombs");
        let target = w.get(id(&w, "hulk")).unwrap().position;
        hold(&mut w, own);
        if spot {
            order(&mut w, own, Order::Spot(Some(DVec2::new(target.x, target.z))));
        } else {
            show_all(&mut w, "blue");
            let contact = w.known(own)[0].id;
            order(&mut w, own, Order::Target(Some(contact)));
        }
        order(&mut w, own, Order::Fire("bombs".into(), true));
        let begun = w.time();
        let left = |w: &World| w.lay(own, bombs).unwrap().drop.unwrap().wait.expect("the target lies ahead");
        assert!(left(&w) > 10.0);
        // The aircraft becomes slower on the way, which also shortens the way of the bomb, so that only the last seconds are counted.
        while left(&w) > 4.0 {
            assert!(!run(&mut w, 0.5, |_| {}).iter().any(|(_, e)| matches!(e, Event::Launched { .. })), "too early");
        }
        let (now, expected) = (w.time(), left(&w));
        let release = run(&mut w, 10.0, |_| {}).into_iter().find(|(_, e)| matches!(e, Event::Launched { .. })).expect("a release").0;
        assert!((release - now - expected).abs() < 0.8, "after {:.1} s instead of {expected:.1} s", release - now);
        let first = release - begun;
        // The run has gone on, so that the first impacts lie in a second one with the same beginning.
        let (mut w, own) = flight(library(), "test:sea", "std:attacker_bombs", DVec3::new(20.0, 1500.0, 0.0), dive(190.0, 0.0), "");
        hold(&mut w, own);
        order(&mut w, own, Order::Spot(Some(DVec2::new(target.x, target.z))));
        order(&mut w, own, Order::Fire("bombs".into(), true));
        let near = bursts(&mut w, first + 25.0)[0];
        assert!((near - target).with_y(0.0).length() < 30.0, "the first one strikes {:.0} m beside the target", (near - target).with_y(0.0).length());
    }
}

#[test]
fn a_target_that_is_not_ahead_keeps_no_bomb_back() {
    for place in ["[0, -3000]", "[4000, 3000]"] {
        let hulk = format!("[units.hulk]\nunit = 'std:target_hulk'\nside = 'red'\nstart = {{ at = {place} }}\n");
        let (mut w, own) = flight(library(), "test:sea", "std:attacker_bombs", DVec3::Y * 1000.0, dive(190.0, 0.0), &hulk);
        hold(&mut w, own);
        show_all(&mut w, "blue");
        let contact = w.known(own)[0].id;
        order(&mut w, own, Order::Target(Some(contact)));
        assert!(w.lay(own, part(&w, own, "bombs")).unwrap().drop.unwrap().wait.is_none());
        let events = order(&mut w, own, Order::Fire("bombs".into(), true));
        let later = run(&mut w, 0.1, |_| {}).into_iter().map(|(_, e)| e);
        assert!(events.into_iter().chain(later).any(|e| matches!(e, Event::Launched { .. })), "target at {place}");
    }
}

#[test]
fn low_flight_needs_bombs_with_a_brake() {
    let drop = |unit: &str, name: &str| {
        let (mut w, own) = flight(library(), "test:sea", unit, DVec3::Y * 60.0, dive(190.0, 0.0), "");
        hold(&mut w, own);
        let too_low = w.lay(own, part(&w, own, name)).unwrap().drop.unwrap().too_low;
        order(&mut w, own, Order::Launch(name.into()));
        let mut ahead = 0.0;
        let mut burst = false;
        for _ in 0..1200 {
            hold(&mut w, own);
            if let Some(at) = w.events().iter().find_map(|e| if let Event::Exploded { at, .. } = e { Some(*at) } else { None }) {
                (burst, ahead) = (true, at.z - w.get(own).unwrap().position.z);
                break;
            }
        }
        (too_low, burst, ahead, w.get(own).unwrap().health)
    };
    let (too_low, burst, ..) = drop("std:attacker_bombs", "bombs");
    assert!(too_low && !burst, "the fuse is not armed in time");
    let (too_low, burst, ahead, health) = drop("std:attacker_low", "retarded_bombs");
    assert!(!too_low && burst && ahead > 80.0 && health == 170.0, "the aircraft is {ahead:.0} m ahead");
}

/// The attacker with its bombs behind doors.
fn with_a_bay() -> Library {
    let mut library = library();
    let mut unit = (*library.units[&"std:attacker_bombs".into()].value).clone();
    let Component::Launcher(l) = &mut unit.components["bombs"] else { panic!() };
    l.setup = Some(kazakiri_data::quantity::Duration(2.0));
    library.units.get_mut(&"std:attacker_bombs".into()).unwrap().value = unit.into();
    library
}

#[test]
fn a_release_waits_for_the_doors_of_the_bay() {
    let (mut w, own) = flight(with_a_bay(), "test:sea", "std:attacker_bombs", DVec3::Y * 1000.0, dive(190.0, 0.0), "");
    hold(&mut w, own);
    let bombs = part(&w, own, "bombs");
    let out = |w: &World| w.get(own).unwrap().equipment[bombs].out;
    assert_eq!((out(&w), w.can_launch(own, bombs)), (0.0, Err(Refusal::Folded)));
    let events = order(&mut w, own, Order::Launch("bombs".into()));
    assert!(!events.iter().any(|e| matches!(e, Event::Refused { .. })));
    let all = run(&mut w, 3.0, |_| {});
    let releases: Vec<f64> = all.iter().filter(|(_, e)| matches!(e, Event::Launched { .. })).map(|(t, _)| *t).collect();
    assert!(releases.len() == 1 && (1.9..2.3).contains(&releases[0]), "one press is one bomb: {releases:?}");
    assert_eq!((out(&w), w.get(own).unwrap().input("bombs.out")), (1.0, Some(1.0)), "the doors stay open for a while");
    run(&mut w, 6.0, |_| {});
    assert_eq!(out(&w), 0.0);
    // A held trigger opens them as well.
    order(&mut w, own, Order::Fire("bombs".into(), true));
    let count = run(&mut w, 3.0, |_| {}).iter().filter(|(_, e)| matches!(e, Event::Launched { .. })).count();
    assert!((3..=6).contains(&count), "{count} bombs");
}

#[test]
fn a_brake_opens_after_a_while() {
    let (mut w, own) = flight(library(), "test:sea", "std:attacker_low", DVec3::Y * 500.0, dive(190.0, 0.0), "");
    let shot = launched(&order(&mut w, own, Order::Launch("retarded_bombs".into()))).unwrap();
    let state = |w: &World| (w.get(shot).unwrap().input("deployed").unwrap(), w.get(shot).unwrap().velocity.with_y(0.0).length());
    run(&mut w, 0.5, |_| {});
    assert_eq!(state(&w).0, 0.0);
    let before = state(&w).1;
    run(&mut w, 0.5, |_| {});
    assert!(state(&w).0 == 1.0 && state(&w).1 < before - 6.0, "from {before:.0} to {:.0} m/s", state(&w).1);
}
