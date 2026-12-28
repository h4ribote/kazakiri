//! Fights between automatic pilots, over many seeds.

mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::Class;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::random::Random;
use kazakiri_sim::{Command, Event, Order, STEP, UnitId, World};
use std::collections::BTreeMap;
use support::*;

const HUNTER: &str = "hunt = { classes = ['aircraft'], zone = 'arena' }";

/// Aircraft that start apart from each other with random heights and courses, those of the red side in the north.
fn arena(library: &Library, map: &str, blue: usize, red: usize, orders: [&str; 2], seed: u64) -> World {
    let mut dice = Random::new(seed * 6151 + 17);
    let mut between = |low: f64, high: f64| low + (high - low) * dice.roll();
    let mut text = String::from("[zones]\narena = { at = [0, 0], radius = '60km' }\n[routes]\nhome_blue = { points = [[0, -60000]], speed = '230m/s', altitude = '3km' }\nhome_red = { points = [[0, 60000]], speed = '230m/s', altitude = '3km' }\n");
    let distance = between(12_000.0, 24_000.0);
    for (side, count, unit, north, course) in [("blue", blue, "std:interceptor_air", -distance, 0.0), ("red", red, "std:red_fighter", distance, 180.0)] {
        for i in 0..count {
            let (east, height, turn) = (between(-6000.0, 6000.0) + 1500.0 * i as f64, between(1500.0, 7500.0), between(-60.0, 60.0));
            let start = format!("{{ at = [{east:.0}, {north:.0}], heading = '{:.0}deg', altitude = '{height:.0}m', speed = '240m/s' }}", course + turn);
            text += &format!("[units.{side}_{i}]\nunit = '{unit}'\nside = '{side}'\nstart = {start}\norders = {{ route = 'home_{side}', {} }}\n", orders[(side == "red") as usize]);
        }
    }
    try_world(library.clone(), map, &text, seed).unwrap()
}

/// How a fight went.
#[derive(Debug, Default)]
struct Outcome {
    /// Names of the aircraft that were shot down, with the time.
    lost: Vec<(String, f64)>,
    /// Aircraft that were lost although nobody had hit them.
    accidents: Vec<String>,
    shots: usize,
    /// Time of the first missile.
    begun: Option<f64>,
    /// Time from which no two enemies were near each other any more.
    apart: f64,
    /// Longest time that a pilot spent in turns near an enemy without a shot of his own and without breaking off.
    circling: f64,
}

impl Outcome {
    /// Seconds from the first missile until the enemies are apart.
    fn lasts(&self) -> f64 {
        self.begun.map_or(0.0, |t| self.apart - t)
    }
}

/// Change of the course in radians per second from which on a pilot turns.
const TURNING: f64 = 0.04;
/// Seconds of straight flight that end a stretch of turns.
const BROKEN_OFF: f64 = 5.0;

/// Course of a pilot at the last look, the time that he has spent in turns, and that of straight flight since then.
struct Turn {
    course: DVec3,
    time: f64,
    straight: f64,
}

/// Distance within which two enemies count as in a fight with each other.
const NEAR: f64 = 8000.0;

fn watch(mut w: World, minutes: f64) -> Outcome {
    let mut o = Outcome::default();
    let pilots: Vec<(UnitId, String)> = w.units().iter().filter(|u| u.name.starts_with("blue") || u.name.starts_with("red")).map(|u| (u.id, u.name.clone())).collect();
    let name = |id: UnitId| pilots.iter().find(|p| p.0 == id).map(|p| p.1.clone());
    let mut turns: BTreeMap<UnitId, Turn> = BTreeMap::new();
    for step in 0..(minutes * 60.0 / STEP) as usize {
        w.step(&[]);
        for e in w.events() {
            match e {
                Event::Launched { by, unit, .. } if w.get(*unit).is_some_and(|u| u.class() == Class::Missile) && name(*by).is_some() => {
                    o.shots += 1;
                    o.begun = o.begun.or(Some(w.time()));
                    turns.remove(by);
                }
                Event::Fired { by, .. } => _ = turns.remove(by),
                Event::Destroyed { unit, by } if name(*unit).is_some() => {
                    o.lost.push((name(*unit).unwrap(), w.time()));
                    if by.is_none() {
                        o.accidents.push(name(*unit).unwrap());
                    }
                }
                _ => {}
            }
        }
        if step.is_multiple_of(12) {
            let place = |side: &str| -> Vec<DVec3> { pilots.iter().filter(|p| p.1.starts_with(side)).filter_map(|p| w.get(p.0)).filter(|u| u.alive()).map(|u| u.position).collect() };
            let (blue, red) = (place("blue"), place("red"));
            if blue.is_empty() || red.is_empty() {
                break;
            }
            for (id, name) in &pilots {
                let Some(u) = w.get(*id).filter(|u| u.alive()) else { continue };
                if !if name.starts_with("blue") { &red } else { &blue }.iter().any(|p| p.distance(u.position) < NEAR) {
                    turns.remove(id);
                    continue;
                }
                o.apart = w.time();
                let course = u.velocity.with_y(0.0).normalize();
                let turn = turns.entry(*id).or_insert(Turn { course, time: 0.0, straight: 0.0 });
                if turn.course.angle_between(course) > TURNING * 12.0 * STEP {
                    (turn.time, turn.straight) = (turn.time + 12.0 * STEP, 0.0);
                } else {
                    turn.straight += 12.0 * STEP;
                }
                turn.course = course;
                o.circling = o.circling.max(turn.time);
                if turn.straight > BROKEN_OFF {
                    turn.time = 0.0;
                }
            }
        }
    }
    o
}

/// Runs numbered cases on some processors and returns the results in their order.
fn all<T: Send>(cases: u64, run: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let mut results: Vec<(u64, T)> = std::thread::scope(|s| {
        let run = &run;
        let work: Vec<_> = (0..4).map(|t| s.spawn(move || (t..cases).step_by(4).map(|i| (i, run(i))).collect::<Vec<_>>())).collect();
        work.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    results.sort_by_key(|r| r.0);
    results.into_iter().map(|r| r.1).collect()
}

/// Checks what holds for every fight, and prints the summary.
fn judge(what: &str, fights: &[Outcome]) {
    let count = |side: &str| fights.iter().flat_map(|o| &o.lost).filter(|l| l.0.starts_with(side)).count();
    let (decided, shots) = (fights.iter().filter(|o| !o.lost.is_empty()).count(), fights.iter().map(|o| o.shots).sum::<usize>());
    let worst = |value: fn(&Outcome) -> f64| fights.iter().map(value).fold(0.0, f64::max);
    println!("{what}: {decided} of {} decided, blue lost {}, red lost {}, {:.1} missiles each, {:.0} s long at most, {:.0} s in turns without a shot at most", fights.len(), count("blue"), count("red"), shots as f64 / fights.len() as f64, worst(Outcome::lasts), worst(|o| o.circling));
    for (i, o) in fights.iter().enumerate() {
        assert!(o.accidents.is_empty(), "{what}, seed {i}: {o:?}");
        assert!(o.shots > 0 || o.apart == 0.0, "{what}, seed {i}: they meet and nobody shoots");
        // A close fight without a shot, the evasions in it and the turn away together.
        assert!(o.circling < 60.0, "{what}, seed {i}: a pilot circles for {:.0} s without a shot", o.circling);
    }
}

#[test]
fn one_against_one_ends_within_five_minutes() {
    let library = library();
    let fights = all(48, |seed| watch(arena(&library, "test:sea", 1, 1, [HUNTER; 2], seed), 9.0));
    judge("one against one", &fights);
    assert!(fights.iter().all(|o| o.lasts() < 300.0), "{:?}", fights.iter().map(|o| o.lasts() as u32).collect::<Vec<_>>());
    let decided = fights.iter().filter(|o| !o.lost.is_empty()).count();
    assert!(decided >= 20, "{decided} of 48 are decided");
    let lost = |side: &str| fights.iter().filter(|o| o.lost.iter().any(|l| l.0.starts_with(side))).count();
    assert!(lost("blue") >= 5 && lost("red") >= 5, "both sides have a chance: blue lost {}, red lost {}", lost("blue"), lost("red"));
}

#[test]
fn pairs_fight_over_mountains_without_flying_into_them() {
    let library = library();
    let fights = all(24, |seed| watch(arena(&library, "test:archipelago", 2, 2, [HUNTER; 2], seed), 8.0));
    judge("two against two", &fights);
    assert!(fights.iter().all(|o| o.lasts() < 360.0), "{:?}", fights.iter().map(|o| o.lasts() as u32).collect::<Vec<_>>());
}

/// A mission at sea with a zone for a hunt and units written in the test.
fn at_sea(units: &str) -> World {
    try_world(library(), "test:sea", &format!("[zones]\narena = {{ at = [0, 0], radius = '90km' }}\n[routes]\nnorth = {{ points = [[0, 200000]], speed = '220m/s', altitude = '3km' }}\n{units}"), 5).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_pilot_decides_by_what_he_knows() {
    // The enemy flies without a radar far behind the hunter, where nobody sees him.
    let flight = |east: i32| {
        let mut w = at_sea(&format!("[units.hunter]\nunit = 'std:interceptor_air'\nside = 'blue'\nstart = {{ at = [0, 0], altitude = '3km', speed = '230m/s' }}\norders = {{ route = 'north', {HUNTER} }}\n[units.enemy]\nunit = 'std:red_fighter'\nside = 'red'\nstart = {{ at = [{east}, -30000], heading = '180deg', altitude = '3km', speed = '230m/s' }}\norders = {{ switches = {{ radar = false }} }}"));
        let hunter = id(&w, "hunter");
        run(&mut w, 60.0, |_| {});
        assert!(w.known(hunter).is_empty());
        let u = w.get(hunter).unwrap();
        (u.position, u.velocity)
    };
    assert_eq!(flight(-20_000), flight(15_000));
}

#[test]
fn a_red_fighter_is_led_to_an_enemy_behind_it_by_its_radar_plane() {
    let flight = |plane: &str| {
        let mut w = at_sea(&format!("[units.hunter]\nunit = 'std:red_fighter'\nside = 'red'\nstart = {{ at = [0, 0], altitude = '4km', speed = '230m/s' }}\norders = {{ route = 'north', {HUNTER} }}\n[units.enemy]\nunit = 'std:interceptor_air'\nside = 'blue'\nstart = {{ at = [0, -35000], altitude = '4km', speed = '220m/s' }}\norders = {{ route = 'north', switches = {{ radar = false }} }}\n{plane}"));
        let hunter = id(&w, "hunter");
        run(&mut w, 60.0, |_| {});
        (w.known(hunter).iter().any(|c| c.hostile), w.get(hunter).unwrap().velocity.z)
    };
    let (knows, south) = flight("[units.plane]\nunit = 'std:red_radar_plane'\nside = 'red'\nstart = { at = [-60000, -20000], altitude = '7km', speed = '150m/s' }\norders = { route = 'north' }\n");
    assert!(knows && south > 150.0, "{south:.0} m/s to the south");
    let (knows, south) = flight("");
    assert!(!knows && south < -150.0, "{south:.0} m/s to the south");
}

#[test]
fn a_hunter_attacks_helicopters() {
    // One hovers over the open sea, and the other flies along.
    let shots = [(0, "", 6), (60, "orders = { route = 'aside' }", 9)].map(|(speed, route, enough)| {
        let results = all(12, |seed| {
            let (east, height) = (seed as i32 * 700 - 3500, 60 + 40 * seed);
            let mut w = at_sea(&format!("aside = {{ points = [[{0}, 20000], [{1}, 20000]], repeat = true, speed = '60m/s', altitude = '{height}m' }}\n[units.hunter]\nunit = 'std:interceptor_air'\nside = 'blue'\nstart = {{ at = [0, 0], altitude = '3km', speed = '230m/s' }}\norders = {{ route = 'north', {HUNTER} }}\n[units.enemy]\nunit = 'std:red_helicopter'\nside = 'red'\nstart = {{ at = [{east}, 20000], altitude = '{height}m', speed = '{speed}m/s' }}\n{route}", east + 4000, east - 4000));
            let (hunter, enemy) = (id(&w, "hunter"), id(&w, "enemy"));
            let events = run(&mut w, 240.0, |_| {});
            let shots = events.iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == hunter)).count();
            let lost = |unit: UnitId| events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit: u, .. } if *u == unit));
            (shots, lost(enemy), lost(hunter))
        });
        let destroyed = results.iter().filter(|r| r.1).count();
        assert!(results.iter().all(|r| r.0 > 0 && !r.2) && destroyed >= enough, "{destroyed} of 12 destroyed at {speed} m/s");
        results.iter().map(|r| r.0).sum::<usize>()
    });
    // The seekers of the missiles hardly see the one that stands still between its decoys.
    assert!(shots[0] > 2 * shots[1], "{} missiles at those that hover, {} at those that fly", shots[0], shots[1]);
}

#[test]
fn what_hovers_is_told_from_decoys_by_the_time_that_it_stays() {
    let units = "[units.hunter]\nunit = 'std:interceptor_air'\nside = 'blue'\nstart = { at = [0, 0], altitude = '3km', speed = '230m/s' }\norders = { route = 'north' }\n[units.jet]\nunit = 'std:red_fighter'\nside = 'red'\nstart = { at = [4000, 18000], heading = '90deg', altitude = '4km', speed = '230m/s' }\norders = { route = 'north' }\n[units.first]\nunit = 'std:red_helicopter'\nside = 'red'\nstart = { at = [0, 16000], altitude = '300m' }\n[units.second]\nunit = 'std:red_helicopter'\nside = 'red'\nstart = { at = [300, 16000], altitude = '300m' }";
    let mut w = at_sea(units);
    let (hunter, jet) = (id(&w, "hunter"), id(&w, "jet"));
    run(&mut w, 17.0, |_| {});
    let real: Vec<_> = w.known(hunter).iter().map(|c| c.id).collect();
    assert_eq!(real.len(), 3);
    // The clouds of the standard pack last for 14 s.
    let (mut clouds, mut mistakes) = (0, 0);
    for i in 0..10 {
        if i < 4 {
            w.step(&[Command { unit: jet, order: Order::Launch("chaff".into()) }]);
        }
        run(&mut w, 3.0, |_| {});
        for c in w.known(hunter).iter().filter(|c| c.class == Class::Aircraft) {
            clouds += !real.contains(&c.id) as usize;
            mistakes += (c.seems_decoy(14.0) == real.contains(&c.id)) as usize;
        }
    }
    assert!(clouds >= 12 && mistakes == 0, "{mistakes} mistakes with {clouds} looks at clouds");
}

#[test]
fn a_hunter_follows_an_enemy_whom_he_finds_late() {
    // For two minutes the enemy waits out of reach, and then he appears ahead and flies away.
    let units = format!("[units.hunter]\nunit = 'std:interceptor_air'\nside = 'blue'\nstart = {{ at = [0, 0], altitude = '4km', speed = '230m/s' }}\norders = {{ route = 'north', {HUNTER} }}\n[units.enemy]\nunit = 'std:red_fighter'\nside = 'red'\nstart = {{ at = [0, 45000], heading = '0deg', altitude = '4km', speed = '220m/s' }}\norders = {{ route = 'north', switches = {{ radar = false }} }}\nwaits = true\n[triggers.enemy]\nwhen = {{ time = '120s' }}\ndo = [{{ spawn = ['enemy'] }}]");
    let mut w = at_sea(&units);
    let hunter = id(&w, "hunter");
    run(&mut w, 125.0, |_| {});
    assert!(!w.known(hunter).is_empty());
    // Whoever gives up turns to the south.
    run(&mut w, 20.0, |w| assert!(w.get(hunter).unwrap().velocity.z < -150.0, "at {:.0} s: {:.0}", w.time(), w.get(hunter).unwrap().velocity));
}

#[test]
fn a_hunter_leaves_alone_what_is_not_in_his_zone() {
    let launches = |radius: &str| {
        let mut w = try_world(library(), "test:sea", &format!("[zones]\narena = {{ at = [0, 0], radius = '{radius}' }}\n[units.hunter]\nunit = 'std:interceptor_air'\nside = 'blue'\nstart = {{ at = [0, 0], altitude = '5km', speed = '230m/s' }}\norders = {{ {HUNTER} }}\n[units.enemy]\nunit = 'std:red_fighter'\nside = 'red'\nstart = {{ at = [0, 25000], heading = '90deg', altitude = '5km', speed = '230m/s' }}"), 5).unwrap();
        let hunter = id(&w, "hunter");
        run(&mut w, 40.0, |_| {}).iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == hunter)).count()
    };
    assert_eq!(launches("10km"), 0);
    assert!(launches("40km") > 0);
}

#[test]
fn an_escort_stays_beside_its_ward_and_protects_it() {
    let pair = "[units.ward]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { at = [0, 0], altitude = '3km', speed = '220m/s' }\norders = { route = 'north' }\n[units.guard]\nunit = 'std:interceptor_air'\nside = 'blue'\nstart = { at = [4000, -3000], altitude = '2km', speed = '220m/s' }\norders = { escort = 'ward' }\n";
    let mut w = at_sea(pair);
    let (ward, guard) = (id(&w, "ward"), id(&w, "guard"));
    run(&mut w, 120.0, |_| {});
    let apart = |w: &World| w.get(guard).unwrap().position - w.get(ward).unwrap().position;
    assert!(apart(&w).x.abs() > 600.0 && apart(&w).length() < 2200.0 && apart(&w).y > 700.0, "{:.0}", apart(&w));
    // An enemy who comes near is attacked, and one who stays far away is not.
    for (distance, attacked) in [(20_000, true), (60_000, false)] {
        let mut w = at_sea(&format!("{pair}[units.enemy]\nunit = 'std:red_fighter'\nside = 'red'\nstart = {{ at = [0, {distance}], heading = '0deg', altitude = '4km', speed = '220m/s' }}\norders = {{ route = 'north' }}"));
        let guard = id(&w, "guard");
        let shots = run(&mut w, 60.0, |_| {}).iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == guard)).count();
        assert_eq!(shots > 0, attacked, "{shots} missiles at an enemy {distance} m away");
    }
}

#[test]
fn an_escort_stays_near_a_ward_that_flies_very_slowly() {
    let mut w = at_sea("[units.ward]\nunit = 'test:trainer'\nside = 'blue'\nstart = { at = [0, 0], altitude = '2km', speed = '90m/s' }\norders = { route = 'slow' }\n[units.guard]\nunit = 'std:interceptor_air'\nside = 'blue'\nstart = { at = [1000, -1000], altitude = '3km', speed = '180m/s' }\norders = { escort = 'ward' }\n[routes.slow]\npoints = [[0, 200000]]\nspeed = '68m/s'\naltitude = '2km'");
    let (ward, guard) = (id(&w, "ward"), id(&w, "guard"));
    let mut farthest = 0.0f64;
    run(&mut w, 240.0, |w| farthest = farthest.max(w.get(ward).unwrap().position.distance(w.get(guard).unwrap().position)));
    assert!(w.get(ward).unwrap().velocity.length() < 74.0 && farthest < 8000.0, "{farthest:.0} m apart");
}

#[test]
fn an_escort_without_weapons_hides_behind_its_ward() {
    let mut w = at_sea("[units.ward]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { at = [0, 0], altitude = '3km', speed = '150m/s' }\norders = { route = 'slow' }\n[units.follower]\nunit = 'test:trainer'\nside = 'blue'\nstart = { at = [2000, -4000], altitude = '2km', speed = '150m/s' }\norders = { escort = 'ward' }\n[routes.slow]\npoints = [[0, 200000]]\nspeed = '150m/s'\naltitude = '3km'\n[units.enemy]\nunit = 'std:red_fighter'\nside = 'red'\nstart = { at = [15000, 0], heading = '0deg', altitude = '3km', speed = '180m/s' }\norders = { route = 'north' }\n");
    let (ward, follower) = (id(&w, "ward"), id(&w, "follower"));
    run(&mut w, 260.0, |_| {});
    let behind = w.get(ward).unwrap().position - w.get(follower).unwrap().position;
    assert!((1000.0..2000.0).contains(&-behind.z) && behind.x.abs() < 400.0 && behind.y.abs() < 200.0, "{behind:.0}");
}

#[test]
fn a_pilot_keeps_his_radar_silent_while_others_report_the_enemy() {
    let mut w = at_sea(&format!("[units.hunter]\nunit = 'std:interceptor_air'\nside = 'blue'\nstart = {{ at = [0, 0], heading = '180deg', altitude = '5km', speed = '230m/s' }}\norders = {{ {HUNTER} }}\n[units.scout]\nunit = 'std:interceptor'\nside = 'blue'\nstart = {{ at = [9000, 0], altitude = '6km', speed = '100m/s' }}\n[units.enemy]\nunit = 'std:red_fighter'\nside = 'red'\nstart = {{ at = [0, 52000], heading = '180deg', altitude = '5km', speed = '230m/s' }}\norders = {{ switches = {{ radar = false }} }}"));
    let hunter = id(&w, "hunter");
    let radar = part(&w, hunter, "radar");
    let (mut silent, mut launch) = (0.0, None);
    for (time, event) in run(&mut w, 160.0, |w| silent += w.get(hunter).map_or(0.0, |u| u.equipment[radar].hushed as u8 as f64 * STEP)) {
        if let Event::Launched { by, .. } = event
            && by == hunter
        {
            launch = launch.or(Some(time));
        }
    }
    assert!(silent > 5.0 && launch.is_some(), "silent for {silent:.0} s, launch at {launch:?}");
    assert!(!w.get(hunter).unwrap().equipment[radar].hushed);
}
