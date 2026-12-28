//! Conditions, actions and outcomes of missions, and the missions of the standard pack from start to end.

mod support;

use kazakiri_data::unit::Class;
use kazakiri_sim::event::Status;
use kazakiri_sim::glam::{DQuat, DVec2, DVec3};
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Controls, Course, Defence, Drive, Event, Kinds, Order, STEP, Unit, UnitId, Way, World, rotor};
use std::f64::consts::FRAC_PI_2;
use support::*;

fn messages(events: &[(f64, Event)]) -> Vec<(f64, String)> {
    events.iter().filter_map(|(t, e)| if let Event::Message { text, .. } = e { Some((*t, text.get("en").to_string())) } else { None }).collect()
}

/// Triggers that say their name when their condition becomes true.
fn announce(conditions: &[(&str, &str)]) -> String {
    conditions.iter().map(|(name, when)| format!("[triggers.{name}]\nwhen = {when}\ndo = [{{ message = {{ text = '{name}' }} }}]\n")).collect()
}

const UNITS: &str = "[units.a]\nunit = 'test:target'\nside = 'red'\nstart = { at = [0, 0] }\n[units.b]\nunit = 'test:target'\nside = 'red'\nstart = { at = [1000, 0] }\n[units.jet]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { at = [0, 20000], altitude = '2km', speed = '200m/s' }\n[zones.box]\nat = [5000, 5000]\nradius = '500m'\naltitude = ['100m', '200m']\n[objectives.one]\ntext = 'One'\n";

/// Destroys a unit, and returns what happens meanwhile.
fn kill(w: &mut World, name: &str) -> Vec<(f64, Event)> {
    let unit = id(w, name);
    let u = w.get_mut(unit).unwrap();
    u.health = 1.0;
    let above = DVec3::Y * (u.kind.hull.high.y + 8.0);
    let mut at = u.position + above;
    let bomb = w.insert(&"test:bomb".into(), w.side("blue"), at, DVec3::ZERO).unwrap();
    // It stays above what moves.
    let events = run(w, 1.2, |w| {
        at = w.get(unit).map_or(at, |u| u.position + above);
        if w.get(bomb).is_some() {
            put(w, bomb, at, DVec3::ZERO);
        }
    });
    assert!(w.get(unit).is_none_or(|u| !u.alive()));
    events
}

#[test]
fn conditions_about_time_and_logic() {
    let mut w = world(&format!(
        "{UNITS}{}",
        announce(&[
            ("start", "'start'"),
            ("late", "{ time = '3s' }"),
            ("both", "{ all = ['start', { time = '2s' }] }"),
            ("either", "{ any = [{ time = '60min' }, { time = '1s' }] }"),
            ("never", "{ all = [{ not = 'start' }, { time = '1s' }] }"),
            ("after", "{ done = 'late' }"),
        ])
    ));
    let said = messages(&run(&mut w, 5.0, |_| {}));
    let names: Vec<&str> = said.iter().map(|m| m.1.as_str()).collect();
    assert_eq!(names, ["start", "either", "both", "late", "after"]);
    for (i, time) in [(0, 0.05), (1, 1.0), (2, 2.0), (3, 3.0), (4, 3.0)] {
        assert!((said[i].0 - time).abs() < 0.06, "{said:?}");
    }
}

#[test]
fn conditions_about_destruction() {
    let mut w = world(&format!("{UNITS}{}", announce(&[("a_gone", "{ destroyed = ['a'] }"), ("both_gone", "{ destroyed = ['a', 'b'] }"), ("side_gone", "{ side_destroyed = 'red' }")])));
    assert_eq!(messages(&run(&mut w, 1.0, |_| {})).len(), 0);
    let mut heard = vec![];
    for name in ["a", "b"] {
        let unit = id(&w, name);
        w.get_mut(unit).unwrap().health = 1.0;
        let at = w.get(unit).unwrap().position + DVec3::Y * 8.0;
        let bomb = w.insert(&"test:bomb".into(), w.side("blue"), at, DVec3::ZERO).unwrap();
        // Missiles and clouds in the air do not keep their side alive.
        for kind in ["test:puff", "test:dart"] {
            w.insert(&kind.into(), w.side("red"), DVec3::Y * 5000.0, DVec3::ZERO).unwrap();
        }
        let events = run(&mut w, 1.5, |w| {
            if w.get(bomb).is_some() {
                put(w, bomb, at, DVec3::ZERO);
            }
        });
        heard.push(messages(&events).into_iter().map(|m| m.1).collect::<Vec<_>>());
    }
    assert_eq!(heard, [vec!["a_gone"], vec!["both_gone", "side_gone"]]);
    assert!(w.units().iter().any(|u| u.side == w.side("red") && u.class() == Class::Missile && u.alive()));
}

#[test]
fn a_unit_counts_as_damaged_from_the_first_scratch_until_it_is_whole_again() {
    let mut w = world(&format!("{UNITS}{}", announce(&[("hurt", "{ damaged = 'a' }"), ("whole", "{ all = [{ done = 'hurt' }, { not = { damaged = 'a' } }] }"), ("other", "{ damaged = 'b' }")])));
    let said = |w: &mut World| messages(&run(w, 1.0, |_| {})).into_iter().map(|m| m.1).collect::<Vec<_>>();
    assert_eq!(said(&mut w), [""; 0]);
    let unit = id(&w, "a");
    let full = w.get(unit).unwrap().health;
    w.get_mut(unit).unwrap().health = full - 1.0;
    assert_eq!(said(&mut w), ["hurt"]);
    w.get_mut(unit).unwrap().health = full;
    assert_eq!(said(&mut w), ["whole"]);
    let events = kill(&mut w, "b");
    assert!(messages(&events).iter().any(|m| m.1 == "other"), "a destroyed unit is damaged as well");
}

#[test]
fn a_side_that_only_has_missiles_is_not_destroyed() {
    let dart = "[units.dart]\nunit = 'test:dart'\nside = 'red'\nstart = { at = [0, 0], altitude = '5km' }\n";
    let mut w = world(&format!("{dart}{}", announce(&[("gone", "{ side_destroyed = 'red' }")])));
    assert_eq!(messages(&run(&mut w, 40.0, |_| {})).len(), 0);
    assert!(w.find("dart").is_none());
}

#[test]
fn a_launched_aircraft_keeps_its_side_alive() {
    let mut library = library();
    let carrier = "name = 'Carrier'\nclass = 'structure'\nhealth = 1\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed', height = '900m' }\n[components.deck]\ntype = 'launcher'\nunit = 'std:interceptor'\ncount = 1\nneeds_target = false\nspeed = '200m/s'";
    add_unit(&mut library, "test:carrier", carrier);
    let text = format!("[units.carrier]\nunit = 'test:carrier'\nside = 'red'\nstart = {{ at = [0, 0] }}\n{}", announce(&[("gone", "{ side_destroyed = 'red' }")]));
    let mut w = try_world(library, "test:sea", &text, 1).unwrap();
    let carrier = id(&w, "carrier");
    w.step(&[Command { unit: carrier, order: Order::Launch("deck".into()) }]);
    let jet = w.units().iter().find(|u| u.class() == Class::Aircraft && u.side == w.side("red")).unwrap().id;
    kill(&mut w, "carrier");
    assert_eq!(messages(&run(&mut w, 1.0, |_| {})).len(), 0);
    w.get_mut(jet).unwrap().health = 1.0;
    let at = w.get(jet).unwrap().position + DVec3::Y * 25.0;
    w.insert(&"test:bomb".into(), w.side("blue"), at, w.get(jet).unwrap().velocity).unwrap();
    let said = messages(&run(&mut w, 2.0, |_| {}));
    assert!(w.get(jet).is_none_or(|u| !u.alive()) && said.len() == 1, "{said:?}");
}

#[test]
fn a_unit_that_is_named_twice_appears_once() {
    let mut w = world("[units.late]\nunit = 'std:destroyer'\nside = 'red'\nstart = { at = [0, 0] }\nwaits = true\n[triggers.go]\nwhen = 'start'\ndo = [{ spawn = ['late', 'late'] }]");
    run(&mut w, 1.0, |_| {});
    assert_eq!(w.units().iter().filter(|u| u.name == "late").count(), 1);
}

#[test]
fn conditions_about_places_detection_and_launches() {
    let conditions = [("inside", "{ inside = { unit = 'b', zone = 'box' } }"), ("seen", "{ detected = { unit = 'jet', by = 'red' } }"), ("shot", "{ launched = { by = 'jet', class = 'missile' } }"), ("chaff", "{ launched = { by = 'jet', class = 'decoy' } }")];
    let mut w = world(&format!("{UNITS}{}", announce(&conditions)));
    let (b, jet) = (id(&w, "b"), id(&w, "jet"));
    let heard = |w: &mut World| messages(&run(w, 0.2, |_| {})).into_iter().map(|m| m.1).collect::<Vec<_>>();
    put(&mut w, b, DVec3::new(5000.0, 50.0, -5000.0), DVec3::ZERO);
    assert_eq!(heard(&mut w), [""; 0], "below the zone");
    put(&mut w, b, DVec3::new(5400.0, 150.0, -5000.0), DVec3::ZERO);
    assert_eq!(heard(&mut w), ["inside"]);
    w.observe(w.side("red").unwrap(), jet);
    assert_eq!(heard(&mut w), ["seen"]);
    w.step(&[Command { unit: jet, order: Order::Launch("chaff".into()) }]);
    assert_eq!(heard(&mut w), ["chaff"]);
}

#[test]
fn launcher_is_spent_when_its_last_release_is_gone() {
    let jet = "[units.jet]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { at = [0, 0], altitude = '2km', speed = '200m/s' }\nloads = { chaff = 1 }\n";
    let mut w = world(&format!("{jet}{}", announce(&[("spent", "{ spent = { unit = 'jet', launcher = 'chaff' } }")])));
    let jet = id(&w, "jet");
    assert_eq!(messages(&run(&mut w, 2.0, |_| {})).len(), 0);
    w.step(&[Command { unit: jet, order: Order::Launch("chaff".into()) }]);
    let released = w.time();
    let events = run(&mut w, 40.0, |_| {});
    let gone = events.iter().find(|(_, e)| matches!(e, Event::Gone { .. })).expect("the chaff fades").0;
    let said = messages(&events);
    assert!(said.len() == 1 && (said[0].0 - gone).abs() < 0.1 && gone > released + 5.0, "{said:?} after {gone:.1} s");
}

#[test]
fn a_broken_launcher_counts_as_spent() {
    let jet = "[units.jet]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { at = [0, 0], altitude = '2km', speed = '200m/s' }\n";
    let mut w = world(&format!("{jet}{}", announce(&[("spent", "{ spent = { unit = 'jet', launcher = 'chaff' } }")])));
    let jet = id(&w, "jet");
    let chaff = part(&w, jet, "chaff");
    // A launcher that is only switched off may release again.
    w.get_mut(jet).unwrap().equipment[chaff].on = false;
    assert_eq!(messages(&run(&mut w, 1.0, |_| {})).len(), 0);
    w.get_mut(jet).unwrap().equipment[chaff].on = true;
    w.step(&[Command { unit: jet, order: Order::Launch("chaff".into()) }]);
    w.get_mut(jet).unwrap().equipment[chaff].working = false;
    assert_eq!(messages(&run(&mut w, 5.0, |_| {})).len(), 0, "the last cloud is still in the air");
    assert_eq!(messages(&run(&mut w, 20.0, |_| {})).len(), 1);
}

#[test]
fn conditions_about_flying() {
    let text = format!(
        "[units.player]\nunit = 'std:interceptor'\nside = 'blue'\nstart = {{ runway = 'home' }}\n{}",
        announce(&[("up", "{ airborne = 'player' }"), ("down", "{ landed = { unit = 'player', airfield = 'home' } }"), ("anywhere", "{ landed = { unit = 'player' } }")])
    );
    let mut w = try_world(library(), "test:archipelago", &text, 1).unwrap();
    let player = w.player();
    // Standing on the runway before the flight is not a landing.
    assert_eq!(messages(&run(&mut w, 2.0, |_| {})).len(), 0);
    let parked = w.get(player).unwrap().position;
    let place = |w: &mut World, height: f64| {
        let unit = w.get_mut(player).unwrap();
        let MotionState::Aircraft(s) = &mut unit.motion else { panic!() };
        (s.position, s.velocity, s.spin) = (parked + DVec3::Y * height, DVec3::ZERO, DVec3::ZERO);
    };
    place(&mut w, 20.0);
    let said = messages(&run(&mut w, 0.2, |_| {}));
    assert_eq!(said[0].1, "up");
    place(&mut w, 0.0);
    let said = messages(&run(&mut w, 5.0, |_| {}));
    assert!(said.len() == 2 && said[0].1 == "down" && said[1].1 == "anywhere", "{said:?}");
}

#[test]
fn a_helicopter_lands_in_a_field() {
    let start = "[units.player]\nunit = 'std:helicopter'\nside = 'blue'\nstart = { at = [-4300, -1450] }\n";
    let text = start.to_owned() + &announce(&[("field", "{ landed = { unit = 'player' } }"), ("runway", "{ landed = { unit = 'player', airfield = 'west' } }")]);
    let mut w = try_world(library(), "std:lowlands", &text, 1).unwrap();
    let player = w.player();
    assert_eq!(messages(&run(&mut w, 2.0, |_| {})).len(), 0, "it has not flown yet");
    hover(&mut w, player, [-4300.0, 1450.0], 30.0);
    assert_eq!(messages(&run(&mut w, 1.0, |_| {})).len(), 0);
    hover(&mut w, player, [-4300.0, 1450.0], 0.0);
    let said = messages(&run(&mut w, 3.0, |_| {}));
    assert!(said.len() == 1 && said[0].1 == "field", "{said:?}");
}

#[test]
fn delay_and_repeat() {
    let text = format!("{UNITS}[triggers.often]\nwhen = {{ inside = {{ unit = 'b', zone = 'box' }} }}\nrepeat = true\ndelay = '1s'\ndo = [{{ message = {{ text = 'often' }} }}]\n[triggers.once]\nwhen = {{ inside = {{ unit = 'b', zone = 'box' }} }}\ndo = [{{ message = {{ text = 'once' }} }}]\n");
    let mut w = world(&text);
    let b = id(&w, "b");
    let mut said = vec![];
    for _ in 0..3 {
        put(&mut w, b, DVec3::new(5000.0, 150.0, -5000.0), DVec3::ZERO);
        let start = w.time();
        said.extend(messages(&run(&mut w, 2.0, |_| {})).into_iter().map(|(t, m)| (t - start, m)));
        put(&mut w, b, DVec3::ZERO, DVec3::ZERO);
        run(&mut w, 0.5, |_| {});
    }
    let times = |name: &str| said.iter().filter(|m| m.1 == name).map(|m| m.0).collect::<Vec<_>>();
    assert_eq!((times("often").len(), times("once").len()), (3, 1));
    assert!(times("often").iter().all(|t| (t - 1.0).abs() < 0.11) && times("once")[0] < 0.1);
}

#[test]
fn actions_change_units_and_objectives() {
    let text = format!(
        "{UNITS}[units.late]\nunit = 'std:destroyer'\nside = 'red'\nstart = {{ at = [30000, 0] }}\nwaits = true\n[routes.north]\npoints = [[30000, 50000]]\nspeed = '20kt'\n[objectives.two]\ntext = 'Two'\nhidden = true\n[objectives.three]\ntext = 'Three'\nrequired = false\n[triggers.go]\nwhen = {{ time = '1s' }}\ndo = [{{ order = {{ unit = 'late', orders = {{ route = 'north', switches = {{ air_radar = false }} }} }} }}, {{ reveal = 'two' }}, {{ fail = 'three' }}, {{ complete = 'three' }}]\n[triggers.appear]\nwhen = {{ time = '2s' }}\ndo = [{{ spawn = ['late'] }}, {{ complete = 'one' }}]\n[triggers.calm]\nwhen = {{ time = '30s' }}\ndo = [{{ order = {{ unit = 'late', orders = {{ switches = {{ air_radar = true }} }} }} }}, {{ complete = 'two' }}]\n"
    );
    let mut w = world(&text);
    assert_eq!(w.mission().objectives, [Status::Open, Status::Hidden, Status::Open]);
    let events = run(&mut w, 1.5, |_| {});
    assert_eq!(w.mission().objectives, [Status::Open, Status::Open, Status::Failed], "a failed objective stays failed");
    assert!(w.find("late").is_none() && !events.iter().any(|(_, e)| matches!(e, Event::Ended { .. })), "optional objectives do not decide");
    run(&mut w, 20.0, |_| {});
    let late = id(&w, "late");
    let radar = part(&w, late, "air_radar");
    assert!(!w.get(late).unwrap().equipment[radar].on && w.get(late).unwrap().velocity.length() > 2.0, "follows the orders that it got while waiting");
    assert_eq!(w.mission().outcome, None);
    let events = run(&mut w, 10.0, |_| {});
    assert!(w.get(late).unwrap().equipment[radar].on);
    assert_eq!(w.mission().outcome, Some(true));
    assert_eq!(events.iter().filter(|(_, e)| matches!(e, Event::Ended { success: true })).count(), 1);
}

#[test]
fn failed_objectives_and_the_end_action_decide() {
    let mut w = world(&format!("{UNITS}[triggers.x]\nwhen = {{ time = '1s' }}\ndo = [{{ fail = 'one' }}]\n[triggers.y]\nwhen = {{ time = '2s' }}\ndo = [{{ end = {{ success = true }} }}]"));
    run(&mut w, 3.0, |_| {});
    assert_eq!(w.mission().outcome, Some(false), "the first decision counts");
    let mut w = world(&format!("{UNITS}[triggers.y]\nwhen = {{ time = '1s' }}\ndo = [{{ end = {{ success = true }} }}]"));
    run(&mut w, 2.0, |_| {});
    assert_eq!((w.mission().outcome, w.mission().objectives[0]), (Some(true), Status::Open));
}

#[test]
fn the_radio_is_silent_after_the_decision() {
    let bonus = "[objectives.bonus]\ntext = 'Bonus'\nrequired = false\n[units.late]\nunit = 'test:target'\nside = 'red'\nstart = { at = [0, 9000] }\nwaits = true\n";
    let decision = "[triggers.first]\nwhen = { time = '1s' }\ndo = [{ complete = 'one' }, { message = { text = 'won' } }]\n[triggers.same]\nwhen = { complete = 'one' }\ndo = [{ message = { text = 'well done' } }]\n";
    let later = "[triggers.later]\nwhen = { time = '1s' }\ndelay = '1s'\ndo = [{ message = { text = 'too late' } }, { complete = 'bonus' }, { spawn = ['late'] }]\n";
    let mut w = world(&format!("{UNITS}{bonus}{decision}{later}"));
    let events = run(&mut w, 4.0, |_| {});
    assert_eq!(messages(&events).into_iter().map(|m| m.1).collect::<Vec<_>>(), ["won", "well done"]);
    assert_eq!((w.mission().outcome, w.mission().objectives[1]), (Some(true), Status::Complete), "the player who goes on may still do more");
    assert!(w.find("late").is_some());
}

#[test]
fn loss_of_the_player_fails_the_mission_unless_the_file_says_otherwise() {
    let mut w = world(UNITS);
    kill(&mut w, "player");
    assert_eq!(w.mission().outcome, Some(false));
    let mut library = library();
    let id = mission(&mut library, "test:sea", UNITS);
    let text = format!("player_must_survive = false\n{}", mission_text("test:sea", UNITS));
    library.missions.get_mut(&id).unwrap().value = std::sync::Arc::new(toml::from_str(&text).unwrap());
    let mut w = World::new(&library, &Kinds::new(&library).unwrap(), &id, 1).unwrap();
    kill(&mut w, "player");
    assert_eq!(w.mission().outcome, None);
}

#[test]
fn the_player_takes_over_playable_units() {
    let ship = |name: &str, side: &str, at: i32, more: &str| format!("[units.{name}]\nunit = 'std:destroyer'\nside = '{side}'\nstart = {{ at = [{at}, 0], speed = '10m/s' }}\n{more}\n");
    let text = ship("player", "blue", 0, "") + &ship("second", "blue", 5000, "playable = true") + &ship("other", "blue", 10000, "") + &ship("foe", "red", 90000, "");
    let mut w = world(&text);
    let [first, second, other, foe] = ["player", "second", "other", "foe"].map(|n| id(&w, n));
    assert_eq!(w.seats(), [first, second]);
    for unit in [other, foe, first] {
        w.step(&[Command { unit, order: Order::Board }]);
        assert!(w.player() == first && w.events().is_empty(), "takes over {unit:?}");
    }
    w.step(&[Command { unit: first, order: Order::Defend(Defence::Hold) }, Command { unit: second, order: Order::Board }]);
    assert!(w.player() == second && matches!(w.events(), [Event::Boarded(u)] if *u == second));
    let manned = |w: &World| w.units().iter().filter(|u| u.manned).map(|u| u.id).collect::<Vec<_>>();
    assert_eq!(manned(&w), [second]);
    assert_eq!(w.get(first).unwrap().defence, Defence::Free, "the automatic pilot may shoot again");
    assert!((w.get(second).unwrap().drive.throttle - 10.0 / (31.0 * 1852.0 / 3600.0)).abs() < 0.01, "the ship stays at its speed");

    kill(&mut w, "second");
    assert_eq!((w.mission().outcome, w.seats()), (None, vec![first]), "the mission goes on in the other ship");
    w.step(&[Command { unit: first, order: Order::Board }]);
    assert_eq!((w.player(), manned(&w)), (first, vec![first]));
    kill(&mut w, "player");
    assert_eq!(w.mission().outcome, Some(false));
}

#[test]
fn a_human_keeps_the_switches_until_leaving() {
    let ship = |name: &str, east: f64, more: &str| format!("[units.{name}]\nunit = 'std:destroyer'\nside = 'blue'\nstart = {{ at = [{east}, 0] }}\n{more}\n");
    let text = ship("player", 0.0, "orders = { switches = { sea_radar = false } }") + &ship("second", 5000.0, "playable = true") + "[triggers.order]\nwhen = { time = '5s' }\ndo = [{ order = { unit = 'player', orders = { switches = { air_radar = false, sea_radar = true } } } }]\n";
    let mut w = world(&text);
    let (me, second) = (id(&w, "player"), id(&w, "second"));
    let on = |w: &World| ["air_radar", "surface_radar", "sea_radar"].map(|name| w.get(me).unwrap().equipment[part(w, me, name)].on);
    assert_eq!(on(&w), [true, true, false], "the orders at the start count for everybody");
    w.step(&[Command { unit: me, order: Order::Switch("surface_radar".into(), false) }]);
    run(&mut w, 10.0, |_| {});
    assert_eq!(on(&w), [true, false, false], "a trigger changes nothing under the hands of a human");
    w.step(&[Command { unit: second, order: Order::Board }]);
    assert_eq!(on(&w), [false, true, true], "the last orders count now, and the definition for everything else");
}

#[test]
fn unknown_names_are_reported_with_their_place_and_the_known_ones() {
    let cases = [
        ("[units.x]\nunit = 'std:interceptor'\nside = 'green'\nstart = { at = [0, 0] }", vec!["units.x", "side \"green\"", "blue, red"]),
        ("[units.x]\nunit = 'std:zeppelin'\nside = 'red'\nstart = { at = [0, 0] }", vec!["units.x", "\"std:zeppelin\"", "std:interceptor"]),
        ("[units.x]\nunit = 'std:interceptor'\nside = 'red'\nstart = { runway = 'mars' }", vec!["units.x", "airfield \"mars\""]),
        ("[units.x]\nunit = 'std:interceptor'\nside = 'red'\nstart = { at = [0, 0] }\norders = { route = 'r', attack = ['q'], switches = { laser = true } }", vec!["route \"r\"", "unit \"q\"", "component \"laser\"", "jammer"]),
        ("[units.x]\nunit = 'std:interceptor'\nside = 'red'\nstart = { at = [0, 0] }\nloads = { radar = 2 }", vec!["units.x.loads", "launcher \"radar\"", "gannet, chaff"]),
        ("[units.x]\nunit = 'std:interceptor'\nside = 'red'\nstart = { at = [0, 0] }\nloads = { gannet = 9 }", vec!["holds only 4"]),
        ("[objectives.o]\ntext = 'O'\nmark = { zone = 'z' }", vec!["objectives.o.mark", "zone \"z\"", "none"]),
        ("[routes.r]\npoints = []\nspeed = '1m/s'", vec!["routes.r"]),
        ("[triggers.t]\nwhen = { all = [{ not = { destroyed = ['u1'] } }, { any = [{ side_destroyed = 's' }] }] }\ndo = [{ spawn = ['u2'] }, { spawn = ['player'] }]", vec!["triggers.t.when", "\"u1\"", "side \"s\"", "do[0]", "\"u2\"", "do[1]", "waits = true"]),
        ("[triggers.t]\nwhen = { inside = { unit = 'u1', zone = 'z' } }\ndo = [{ reveal = 'o1' }, { complete = 'o2' }, { fail = 'o3' }]", vec!["\"u1\"", "zone \"z\"", "\"o1\"", "\"o2\"", "\"o3\""]),
        ("[triggers.t]\nwhen = { any = [{ done = 't2' }, { complete = 'o' }, { airborne = 'u1' }, { landed = { unit = 'u2', airfield = 'f' } }, { launched = { by = 'u3', class = 'missile' } }, { detected = { unit = 'u4', by = 's' } }] }\ndo = [{ order = { unit = 'u5', orders = { route = 'r' } } }]", vec!["trigger \"t2\"", "objective \"o\"", "\"u1\"", "\"u2\"", "airfield \"f\"", "\"u3\"", "\"u4\"", "side \"s\"", "\"u5\"", "route \"r\""]),
        ("[units.player]\nunit = 'test:target'\nside = 'blue'\nstart = { at = [0, 0] }\nwaits = true", vec!["player", "waits"]),
        ("[units.x]\nunit = 'std:interceptor'\nside = 'red'\nstart = { at = [0, 0] }\n[triggers.t]\nwhen = { spent = { unit = 'x', launcher = 'radar' } }\ndo = []", vec!["triggers.t.when", "launcher \"radar\"", "gannet, chaff"]),
    ];
    for (text, parts) in cases {
        let error = try_world(library(), "test:sea", text, 1).err().unwrap_or_else(|| panic!("no error for {text}"));
        for part in parts {
            assert!(error.contains(part), "\"{part}\" is missing in:\n{error}");
        }
    }
}

#[test]
fn components_that_refer_to_nothing_are_reported() {
    let base = "name = 'X'\nclass = 'structure'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed' }\n";
    for (text, part) in [
        ("[components.f]\ntype = 'fire_control'\nweapons = ['cannon']\nengages = []\nreaction = '1s'", "cannon"),
        ("[components.f]\ntype = 'fire_control'\nweapons = []\nengages = []\nreaction = '1s'\ndirectors = ['f']", "directors"),
        ("[components.l]\ntype = 'launcher'\nunit = 'test:nothing'\ncount = 1", "test:nothing"),
    ] {
        let mut library = library();
        add_unit(&mut library, "test:x", &format!("{base}{text}"));
        let error = format!("{:#}", Kinds::new(&library).err().expect("an error"));
        assert!(error.contains(part) && error.contains("test:x"), "{error}");
    }
}

#[test]
fn missions_of_the_standard_pack_load() {
    let library = library();
    let kinds = Kinds::new(&library).unwrap();
    for id in ["std:training", "std:strike", "std:reinforcement"] {
        let w = World::new(&library, &kinds, &id.into(), 1).unwrap_or_else(|e| panic!("{e:#}"));
        assert!(w.get(w.player()).unwrap().manned);
    }
}

fn standard(id: &str, seed: u64) -> World {
    let library = library();
    World::new(&library, &Kinds::new(&library).unwrap(), &id.into(), seed).unwrap()
}

/// Hands the unit of the player to the automatic pilot and runs the mission until it is decided.
fn play(w: &mut World, minutes: f64) -> Vec<(f64, Event)> {
    let mut all = vec![];
    w.step(&[Command { unit: w.player(), order: Order::Release }]);
    while w.time() < minutes * 60.0 && w.mission().outcome.is_none() {
        all.extend(run(w, 1.0, |_| {}));
    }
    all
}

/// English messages of which a part is given.
fn said(events: &[(f64, Event)], part: &str) -> usize {
    messages(events).iter().filter(|m| m.1.contains(part)).count()
}

#[test]
fn tank_training_can_be_done_in_any_order() {
    let to_flag = |w: &mut World| {
        let tank = w.player();
        let y = w.terrain.ground(-6300.0, 3800.0) + 1.5;
        w.get_mut(tank).unwrap().position = DVec3::new(-6300.0, y, 3800.0);
        run(w, 1.0, |_| {})
    };
    for shoots_first in [false, true] {
        let mut w = standard("std:tank_training", 1);
        let mut events = run(&mut w, 3.0, |_| {});
        if !shoots_first {
            events.extend(to_flag(&mut w));
        }
        for target in ["target_1", "target_2", "target_3", "runner"] {
            events.extend(kill(&mut w, target));
        }
        assert_eq!(w.mission().outcome, (!shoots_first).then_some(true));
        if shoots_first {
            assert_eq!(said(&events, "Now drive to the marker"), 1);
            events.extend(to_flag(&mut w));
        }
        assert_eq!(w.mission().outcome, Some(true));
        assert_eq!([said(&events, "in the southeast"), said(&events, "The last one drives"), said(&events, "Now drive to the marker")], [!shoots_first as usize, 1, shoots_first as usize]);
    }
}

#[test]
fn a_player_is_led_through_the_first_steps_behind_the_hills() {
    let mut w = standard("std:behind_the_hills", 1);
    let own = w.player();
    let gun = part(&w, own, "gun");
    let step = |w: &mut World, orders: &[Order]| {
        w.step(&orders.iter().map(|o| Command { unit: own, order: o.clone() }).collect::<Vec<_>>());
        w.events().iter().map(|e| (w.time(), e.clone())).collect::<Vec<_>>()
    };
    let mut events = step(&mut w, &[Order::Drive(Drive { brake: true, ..Drive::default() }), Order::SetUp(true)]);
    events.extend(run(&mut w, 25.0, |_| {}));
    assert_eq!([said(&events, "press G to set up"), said(&events, "Your gun is set up"), said(&events, "Open the map")], [1, 1, 0]);
    // The scout finds the trucks, and the player fires at one after the other.
    let mut shots = 0;
    while w.time() < 600.0 && w.mission().objectives[0] == Status::Open {
        let truck = ["column_1", "column_2", "column_3"].into_iter().filter_map(|n| w.find(n)).find(|u| u.alive()).map(|u| u.position);
        let contact = truck.and_then(|at| w.known(own).iter().find(|c| c.position.distance(at) < 15.0)).map(|c| c.id);
        let mut orders = vec![];
        if contact.is_some() && w.get(own).unwrap().target != contact {
            orders.push(Order::Target(contact));
        } else if contact.is_some() && w.can_launch(own, gun).is_ok() {
            orders.push(Order::Launch("gun".into()));
            shots += 1;
        }
        events.extend(step(&mut w, &orders));
    }
    assert_eq!(w.mission().objectives[0], Status::Complete);
    assert!(shots >= 5, "{shots} shots");
    assert_eq!([said(&events, "Open the map"), said(&events, "I am watching for your shells")], [1, 1]);
    // The answer comes, and the crew packs and drives away.
    events.extend(run(&mut w, 150.0, |_| {}));
    assert_eq!([said(&events, "Two howitzers are driving"), said(&events, "Enemy shells in the air"), said(&events, "Stop when you are far enough")], [1, 1, 0]);
    events.extend(step(&mut w, &[Order::SetUp(false)]));
    events.extend(run(&mut w, 16.0, |_| {}));
    events.extend(step(&mut w, &[Order::Drive(Drive { throttle: 1.0, ..Drive::default() })]));
    events.extend(run(&mut w, 40.0, |_| {}));
    assert_eq!(said(&events, "Stop when you are far enough"), 1);
}

#[test]
fn ship_training_does_not_name_targets_that_are_gone() {
    let mut w = standard("std:ship_training", 1);
    let events: Vec<_> = ["far_hulk", "near_hulk"].into_iter().flat_map(|t| kill(&mut w, t)).collect();
    assert_eq!([said(&events, "The next one lies in the north"), said(&events, "Now run to the buoys")], [0, 1]);
}

#[test]
fn the_guards_of_the_diving_practice_find_only_a_boat_that_comes_up() {
    for (depth, unseen) in [(100.0, Status::Complete), (9.6, Status::Failed)] {
        let mut w = standard("std:submarine_training", 1);
        let own = w.player();
        let dive = |w: &mut World, depth: f64| w.step(&[Command { unit: own, order: Order::Dive(depth) }]);
        run(&mut w, 3.0, |_| {});
        dive(&mut w, 9.6);
        let mut events = run(&mut w, 60.0, |_| {});
        assert_eq!(said(&events, "Look around through the periscope"), 1);
        dive(&mut w, 100.0);
        events = run(&mut w, 120.0, |_| {});
        assert!(said(&events, "Two patrol boats") == 1 && w.find("guard_2").is_some());
        dive(&mut w, depth);
        events = play(&mut w, 20.0);
        let progress = w.mission();
        let status = progress.mission.objectives.get_index_of("unseen").map(|i| progress.objectives[i]);
        assert_eq!((progress.outcome, status), (Some(true), Some(unseen)), "at {depth} m after {:.0} s", w.time());
        assert_eq!(said(&events, "Submarine sighted"), (unseen == Status::Failed) as usize);
    }
}

/// State of an objective of the mission by its name.
fn objective(w: &World, name: &str) -> Status {
    let progress = w.mission();
    progress.objectives[progress.mission.objectives.get_index_of(name).unwrap()]
}

#[test]
fn nobody_disturbs_the_practice_of_a_player_who_waits() {
    let mut w = standard("std:practice", 1);
    let events = run(&mut w, 1200.0, |_| {});
    assert_eq!(messages(&events).len(), 1, "only the welcome is said: {:?}", messages(&events));
    let losses = events.iter().filter(|(_, e)| matches!(e, Event::Damaged { .. } | Event::Destroyed { .. } | Event::Launched { .. } | Event::Fired { .. })).count();
    assert_eq!((losses, w.mission().outcome), (0, None));
    // The ferry and the carrier are under way all the time.
    for name in ["ferry", "carrier"] {
        assert!(w.get(id(&w, name)).unwrap().velocity.length() > 2.0, "{name} stands still");
    }
}

#[test]
fn nobody_disturbs_the_carrier_training_and_every_aircraft_is_replaced() {
    let mut w = standard("std:carrier_training", 1);
    // Without the player, the aircraft on the approach circles until its fuel is low, and lands.
    let events = run(&mut w, 1500.0, |_| {});
    assert_eq!(messages(&events).len(), 1, "only the welcome is said: {:?}", messages(&events));
    let losses = events.iter().filter(|(_, e)| matches!(e, Event::Damaged { .. } | Event::Destroyed { .. })).count();
    assert_eq!((losses, w.mission().outcome), (0, None));
    assert!(["viper", "kite", "heron"].iter().all(|u| w.find(u).unwrap().lashed().is_some()), "all stand on the deck");
    assert!(w.find("carrier").unwrap().velocity.length() > 9.0);

    for (name, words) in [("kite", "A new Kite"), ("heron", "A new Heron"), ("viper", "A new Viper")] {
        let old = id(&w, name);
        w.step(&[Command { unit: old, order: Order::Board }]);
        run(&mut w, 1.0, |_| {});
        let (seat, now) = (w.player(), w.time());
        let unit = w.get_mut(seat).unwrap();
        (unit.health, unit.destroyed) = (0.0, Some(now));
        let events = run(&mut w, 8.0, |_| {});
        assert_eq!(said(&events, words), 1, "{name}");
        let new = w.find(name).unwrap();
        assert!(new.alive() && new.id != seat && new.id == w.player() && w.mission().outcome.is_none(), "{name} is back with the player in it");
    }

    let kite = id(&w, "kite");
    w.step(&[Command { unit: kite, order: Order::Board }]);
    run(&mut w, 2.0, |_| {});
    let kite = w.player();
    w.put(kite, DVec3::new(14000.0, 600.0, 33000.0), DVec3::X * 150.0);
    run(&mut w, 2.0, |_| {});
    assert_eq!(w.mission().outcome, Some(true));
}

#[test]
fn kite_lands_straight_in_when_the_player_asks_at_once() {
    let mut w = standard("std:carrier_training", 1);
    let kite = id(&w, "kite");
    w.step(&[Command { unit: kite, order: Order::Board }]);
    run(&mut w, 2.0, |_| {});
    // It has begun its approach anew with the player in it.
    let kite = w.player();
    w.step(&[Command { unit: kite, order: Order::Land(None) }]);
    let ahead = w.find("carrier").unwrap().forward();
    let begin = w.time();
    while w.get(kite).unwrap().lashed().is_none() {
        run(&mut w, 0.5, |_| {});
        let u = w.get(kite).unwrap();
        assert!(w.time() < begin + 100.0 && (u.lashed().is_some() || u.controls.gear && u.forward().dot(ahead) > 0.9), "after {:.0} s: {:?}", w.time() - begin, u.approach());
    }
}

#[test]
fn every_seat_of_the_practice_has_its_own_lesson() {
    let mut w = standard("std:practice", 1);
    run(&mut w, 30.0, |_| {});
    let lessons = [("badger", "carries two teams"), ("otter", "Otter floats"), ("picket", "tall mast"), ("boulder", "Boulder fires"), ("hailstone", "32 rockets"), ("merlin", "guards the sky"), ("gull", "nimble patrol boat"), ("pelican", "carries a tank"), ("ferry", "ferry is heavy"), ("carrier", "285 metres")];
    let board = |w: &mut World, name: &str| {
        let unit = id(w, name);
        w.step(&[Command { unit, order: Order::Board }]);
        assert_eq!(w.player(), unit);
        unit
    };
    let drive = |w: &mut World, unit: UnitId, throttle: f64| w.step(&[Command { unit, order: Order::Drive(Drive { throttle, brake: throttle == 0.0, ..Drive::default() }) }]);
    for (name, lesson) in lessons {
        board(&mut w, name);
        let said = messages(&run(&mut w, 2.0, |_| {}));
        assert!(said.len() == 1 && said[0].1.contains(lesson), "{name}: {said:?}");
    }

    // Straight ahead the carrier that swims crosses the bay.
    let otter = board(&mut w, "otter");
    drive(&mut w, otter, 1.0);
    let mut afloat = false;
    for _ in 0..320 {
        run(&mut w, 1.0, |_| {});
        afloat |= w.terrain.ground(w.get(otter).unwrap().position.x, w.get(otter).unwrap().position.z) < -1.5;
        if objective(&w, "bay") == Status::Complete {
            break;
        }
    }
    assert!(afloat && objective(&w, "bay") == Status::Complete, "at {}", w.get(otter).unwrap().position);
    drive(&mut w, otter, 0.0);

    // The scout car packs, drives to the shore and raises the mast again.
    let picket = board(&mut w, "picket");
    drive(&mut w, picket, 0.0);
    w.step(&[Command { unit: picket, order: Order::SetUp(false) }]);
    run(&mut w, 15.0, |_| {});
    drive(&mut w, picket, 1.0);
    let shore = |w: &World| w.mission().mission.zones["shore"].at.xz();
    let mut events = vec![];
    while w.time() < 1500.0 && said(&events, "That is the place") == 0 {
        events.extend(run(&mut w, 0.2, |_| {}));
        let (at, (x, z)) = (w.get(picket).unwrap().position, shore(&w));
        assert!((at.x - x).hypot(at.z - z) < 460.0, "it drives past the circle: {at}");
    }
    drive(&mut w, picket, 0.0);
    run(&mut w, 5.0, |_| {});
    w.step(&[Command { unit: picket, order: Order::SetUp(true) }]);
    run(&mut w, 15.0, |_| {});
    assert_eq!(objective(&w, "mast"), Status::Complete);

    // The crew of the howitzer has set it up long ago, and the range is within its reach.
    let boulder = board(&mut w, "boulder");
    let (x, z) = w.mission().mission.zones["range"].at.xz();
    w.step(&[Command { unit: boulder, order: Order::Spot(Some(DVec2::new(x, z))) }]);
    run(&mut w, 25.0, |_| {});
    w.step(&[Command { unit: boulder, order: Order::Launch("gun".into()) }]);
    let events = run(&mut w, 100.0, |_| {});
    assert_eq!((objective(&w, "shells"), said(&events, "Rounds out")), (Status::Complete, 1));
    let falls: Vec<DVec3> = events.iter().filter_map(|(_, e)| if let Event::Exploded { at, .. } = e { Some(*at) } else { None }).collect();
    assert!(falls.len() == 1 && (falls[0].x - x).hypot(falls[0].z - z) < 900.0, "{falls:?}");

    // A vehicle in the last circle ends the practice, but only with the player in it.
    let badger = id(&w, "badger");
    let end = DVec3::new(-1200.0, 32.2, 4590.0);
    put(&mut w, badger, end, DVec3::ZERO);
    run(&mut w, 5.0, |_| {});
    assert_eq!(w.mission().outcome, None);
    board(&mut w, "badger");
    run(&mut w, 5.0, |_| {});
    assert_eq!(w.mission().outcome, Some(true));
}

/// Puts a helicopter into a hover at a height above the ground, or onto the ground with a height of zero.
fn hover(w: &mut World, unit: UnitId, [x, z]: [f64; 2], height: f64) {
    let terrain = w.terrain.clone();
    let unit = w.get_mut(unit).unwrap();
    let craft = unit.kind.helicopter.clone().unwrap();
    let state = if height > 0.0 { rotor::State::airborne(&craft, DVec3::new(x, terrain.ground(x, z) + height, z), DVec3::ZERO, DQuat::IDENTITY) } else { rotor::State::landed(&craft, &terrain, x, z, DQuat::IDENTITY) };
    (unit.position, unit.velocity, unit.attitude) = (state.position, state.velocity, state.attitude);
    unit.motion = MotionState::Helicopter(Box::new(state));
}

#[test]
fn the_practice_teaches_to_fly_the_helicopter() {
    let mut w = standard("std:practice", 1);
    let heron = w.player();
    run(&mut w, 4.0, |_| {});
    // Each step from the start over the circles in the north and beside the runway to the landing by itself opens the next one.
    let steps = [(-150.0, 4590.0, 60.0, "rise", "That is the hover"), (-150.0, 3400.0, 60.0, "field", "Return to the airfield"), (450.0, 4580.0, 0.0, "pad", "A fine landing"), (450.0, 4580.0, 40.0, "", "Now press L"), (430.0, 4600.0, 0.0, "by_itself", "mastered the helicopter")];
    for (x, z, height, exercise, lesson) in steps {
        hover(&mut w, heron, [x, z], height);
        let events = run(&mut w, 8.0, |_| {});
        assert!(said(&events, lesson) == 1 && (exercise.is_empty() || objective(&w, exercise) == Status::Complete), "{lesson}: {:?}", messages(&events));
    }
}

#[test]
fn the_practice_in_the_air_teaches_to_lead_the_radar_plane_and_the_drone() {
    let lead = |w: &mut World, unit: UnitId, way: Way, altitude: f64, speed: f64| w.step(&[Command { unit, order: Order::Fly(Controls { course: Some(Course { way, altitude, speed }), ..Controls::default() }) }]);
    // Whoever only circles is left alone.
    let mut w = standard("std:air_practice", 1);
    let argus = w.player();
    lead(&mut w, argus, Way::Around { center: DVec2::new(-4000.0, 14000.0), radius: 5000.0 }, 6000.0, 170.0);
    let events = run(&mut w, 1200.0, |_| {});
    let losses = events.iter().filter(|(_, e)| matches!(e, Event::Damaged { .. } | Event::Destroyed { .. } | Event::Launched { .. })).count();
    assert_eq!((losses, messages(&events).len(), w.mission().outcome), (0, 2, None), "{:?}", messages(&events));

    // The radar plane goes to its station, where it finds what flies low, but not before.
    let mut w = standard("std:air_practice", 1);
    let (x, z) = w.mission().mission.zones["station"].at.xz();
    lead(&mut w, argus, Way::Around { center: DVec2::new(x, z), radius: 5000.0 }, 6000.0, 170.0);
    let mut waited = 0.0;
    while objective(&w, "station") != Status::Complete {
        assert_ne!(objective(&w, "guest"), Status::Complete);
        run(&mut w, 5.0, |_| {});
        waited += 5.0;
        assert!(waited < 400.0, "it never comes to its station, but to {}", w.get(argus).unwrap().position);
    }
    let events = run(&mut w, 120.0, |_| {});
    assert_eq!((objective(&w, "guest"), said(&events, "There it is")), (Status::Complete, 1), "the target plane is at {}", w.find("guest").unwrap().position);
    // It lands by itself, which ends the practice.
    w.step(&[Command { unit: argus, order: Order::Land(None) }]);
    let mut waited = 0.0;
    while w.mission().outcome.is_none() {
        run(&mut w, 10.0, |_| {});
        waited += 10.0;
        assert!(waited < 1500.0 && w.get(argus).unwrap().alive(), "no landing, but at {}", w.get(argus).unwrap().position);
    }
    assert_eq!(w.mission().outcome, Some(true));

    let mut w = standard("std:air_practice", 1);
    // The drone starts toward the castle. Straight on it leaves the circle too early, and around the castle it stays inside.
    let kestrel = id(&w, "kestrel");
    w.step(&[Command { unit: kestrel, order: Order::Board }]);
    let (x, z) = w.mission().mission.zones["castle"].at.xz();
    let center = DVec2::new(x, z);
    let guide = |w: &mut World, way: Way| w.step(&[Command { unit: kestrel, order: Order::Fly(Controls { course: Some(Course { way, altitude: 900.0, speed: 45.0 }), ..Controls::default() }) }]);
    let at = w.get(kestrel).unwrap().position;
    guide(&mut w, Way::Heading((x - at.x).atan2(at.z - z)));
    run(&mut w, 200.0, |_| {});
    assert_eq!(objective(&w, "castle"), Status::Open);
    guide(&mut w, Way::Around { center, radius: 800.0 });
    let events = run(&mut w, 200.0, |_| {});
    assert_eq!((objective(&w, "castle"), said(&events, "A good view")), (Status::Complete, 1));
}

const COLUMN: [&str; 5] = ["fang_1", "fang_2", "fang_3", "fang_4", "fang_5"];

#[test]
fn a_player_is_led_through_the_shadows_of_the_ridge() {
    let mut w = standard("std:ridge", 1);
    let (heron, kestrel) = (w.player(), id(&w, "kestrel"));
    let lance = part(&w, heron, "lance");
    let events = run(&mut w, 3.0, |_| {});
    assert_eq!(said(&events, "Hold Shift to start the engine"), 1);
    hover(&mut w, heron, [-3000.0, 1600.0], 30.0);
    assert_eq!(said(&run(&mut w, 4.0, |_| {}), "Fly east with W"), 1);

    // In both circles the ridge hides the helicopter until it rises, and then its missiles reach the scouts.
    let circle = |w: &World, name: &str| w.mission().mission.zones[name].at.xz();
    let sees = |w: &World, name: &str| !w.terrain.blocks(w.get(heron).unwrap().position, w.find(name).unwrap().position + DVec3::Y);
    for (shadow, scout, lessons) in [("shadow_1", "scout_3", ["Rise slowly with Shift", "Hold still until it hits", "Move east to the circle of shadow 2"]), ("shadow_2", "scout_2", ["", "", ""])] {
        let (x, z) = circle(&w, shadow);
        hover(&mut w, heron, [x, z], 12.0);
        let mut events = run(&mut w, 5.0, |_| {});
        assert!(objective(&w, shadow) == Status::Complete && !sees(&w, scout), "{shadow}");
        let height = (2..=20).map(|i| 6.0 * i as f64).find(|h| {
            hover(&mut w, heron, [x, z], *h);
            sees(&w, scout)
        });
        assert!(height.is_some_and(|h| h <= 110.0), "{shadow}: {height:?}");
        hover(&mut w, heron, [x, z], height.unwrap() + 6.0);
        events.extend(run(&mut w, 1.0, |_| {}));
        let target = w.find(scout).unwrap();
        let (target, at) = (target.id, target.position);
        let contact = w.known(heron).iter().find(|c| c.position.distance(at) < 20.0).map(|c| c.id);
        assert!(contact.is_some(), "{shadow}: {scout} is known");
        w.step(&[Command { unit: heron, order: Order::Target(contact) }]);
        let start = w.time();
        while w.get(target).is_some_and(|u| u.alive()) && w.time() < start + 60.0 {
            let ready = w.can_launch(heron, lance).is_ok() && !w.units().iter().any(|u| u.launch.is_some_and(|l| l.by == heron) && u.class() == Class::Missile);
            let orders: Vec<Command> = ready.then(|| Command { unit: heron, order: Order::Launch("lance".into()) }).into_iter().collect();
            w.step(&orders);
            events.extend(w.events().iter().map(|e| (w.time(), e.clone())));
        }
        assert!(w.get(target).is_none_or(|u| !u.alive()), "{shadow}: {scout} is hit");
        events.extend(run(&mut w, 2.0, |_| {}));
        assert!(lessons.iter().all(|l| l.is_empty() || said(&events, l) == 1), "{shadow}: {:?}", messages(&events));
    }

    // The drone does not see the gap from its first circle, but after a climb, and both times it is safe there.
    hover(&mut w, heron, [-4300.0, 1450.0], 0.0);
    assert!(w.find("flak").is_none());
    kill(&mut w, "scout_1");
    let events = run(&mut w, 100.0, |_| {});
    assert_eq!(["Sink into the shadow at once", "The column has left the town", "Come to my seat with N", "There it is"].map(|part| said(&events, part)), [1, 1, 1, 0]);
    let events = run(&mut w, 330.0, |_| {});
    assert_eq!([said(&events, "There it is"), said(&events, "You may leave it alone")], [1, 1]);
    assert_eq!((objective(&w, "found"), objective(&w, "flak")), (Status::Complete, Status::Open));
    let (post, from) = (w.find("flak").unwrap().position, w.get(kestrel).unwrap().position);
    assert!(post.distance(DVec3::new(900.0, post.y, -100.0)) < 30.0 && post.distance(from) > 7000.0, "it stands at {post}, and the drone is {:.0} m away", post.distance(from));
    // The high hill hides the circles in the south from the gap at every height that a shot needs, and the northern shoulder does not.
    let free = |name: &str, height: f64| {
        let (x, z) = circle(&w, name);
        !w.terrain.blocks(post + DVec3::Y * 2.0, DVec3::new(x, w.terrain.ground(x, z) + height, z))
    };
    assert_eq!([free("shadow_1", 110.0), free("shadow_2", 110.0), free("shoulder", 15.0), free("shoulder", 80.0)], [false, false, false, true]);

    let mut events: Vec<_> = COLUMN.into_iter().flat_map(|name| kill(&mut w, name)).collect();
    events.extend(run(&mut w, 4.0, |_| {}));
    assert_eq!([said(&events, "Your patience has paid off"), said(&events, "Welcome back")], [0, 1], "it already stands in the field");
    assert_eq!((w.mission().outcome, objective(&w, "unhurt"), w.get(kestrel).unwrap().health), (Some(true), Status::Complete, 20.0));
}

#[test]
fn the_column_reaches_the_airfield_when_nobody_stops_it() {
    let mut w = standard("std:ridge", 1);
    kill(&mut w, "heron_2");
    let events = run(&mut w, 2400.0, |_| {});
    assert_eq!((w.mission().outcome, objective(&w, "column"), objective(&w, "unhurt")), (Some(false), Status::Failed, Status::Failed));
    assert_eq!([said(&events, "They are in the valley"), said(&events, "They are crossing the western pass")], [1, 1]);
}

#[test]
fn the_ridge_is_lost_with_the_helicopters_although_the_drone_flies_on() {
    let mut w = standard("std:ridge", 1);
    let mut events = kill(&mut w, "heron_1");
    events.extend(run(&mut w, 4.0, |_| {}));
    assert_eq!((said(&events, "Change to Heron 2"), w.mission().outcome), (1, None));
    kill(&mut w, "heron_2");
    let events = run(&mut w, 4.0, |_| {});
    assert_eq!((said(&events, "Both helicopters are lost"), w.mission().outcome), (1, Some(false)));
}

#[test]
fn automatic_pilots_stop_the_column_at_the_ridge() {
    let won = (1..=4).filter(|seed| {
        let mut w = standard("std:ridge", *seed);
        play(&mut w, 32.0);
        w.mission().outcome == Some(true)
    });
    assert!(won.count() >= 2);
}

/// Middle line of a road of the map from the place nearest to one point to the place nearest to another one.
fn along_the_road(w: &World, name: &str, ends: [[f64; 2]; 2]) -> Vec<DVec2> {
    let line: Vec<DVec2> = w.terrain.layout().roads.iter().filter(|r| r.name == name).flat_map(|r| &r.points).map(|p| DVec2::new(p.at.x, p.at.z)).collect();
    let [from, to] = ends.map(|[east, north]| {
        let far = |i: &usize| line[*i].distance(DVec2::new(east, -north));
        (0..line.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
    });
    if from < to { line[from..=to].to_vec() } else { line[to..=from].iter().rev().copied().collect() }
}

/// Somebody who drives along a line with the keys W, A, D and B alone, which are either pressed or not, and who sees only after a moment what they have done.
struct Hands {
    line: Vec<DVec2>,
    next: usize,
    pressed: Drive,
}

impl Hands {
    /// Keys that are pressed now. The next ones follow from what is seen now.
    fn drive(&mut self, w: &World, unit: &Unit) -> Drive {
        let flat = |v: DVec3| DVec2::new(v.x, v.z);
        let (at, ahead, speed) = (flat(unit.position), flat(unit.forward()).normalize(), unit.velocity.length());
        while self.next + 1 < self.line.len() && at.distance(self.line[self.next]) < 4.0 + 0.6 * speed {
            self.next += 1;
        }
        // Angle to the right toward a place of the line some way ahead.
        let toward = |mut left: f64| {
            let mut from = at;
            for to in &self.line[self.next..] {
                let step = from.distance(*to);
                if step >= left {
                    from = from.lerp(*to, left / step);
                    break;
                }
                (from, left) = (*to, left - step);
            }
            ahead.angle_to(from - at)
        };
        let (aside, bend) = (toward(5.0 + 0.8 * speed), toward(12.0 + 2.5 * speed).abs());
        let mut wanted: f64 = if bend > 0.6 { 4.0 } else if bend > 0.25 { 9.0 } else { 14.0 };
        // Nobody drives into those ahead.
        let gap = |u: &&Unit| (u.id != unit.id && u.grounded()).then(|| flat(u.position) - at).filter(|line| line.dot(ahead) > 0.0 && line.perp_dot(ahead).abs() < 3.5).map(|line| line.length());
        if let Some(gap) = w.units().iter().filter_map(|u| gap(&u)).min_by(f64::total_cmp) {
            wanted = wanted.min((gap - 14.0).max(0.0));
        }
        let turn = if aside.abs() > 0.05 { aside.signum() } else { 0.0 };
        let next = Drive { throttle: if speed < wanted { 1.0 } else { 0.0 }, turn, brake: speed > wanted + 2.0 };
        std::mem::replace(&mut self.pressed, next)
    }
}

/// Plays the mission of the umbrella in the radar vehicle and does what the radio says, while the crews do everything else.
fn follow_the_umbrella(seed: u64) -> (World, Vec<(f64, Event)>) {
    let mut w = standard("std:umbrella", seed);
    let lantern = w.player();
    let (mut all, mut news) = (vec![], vec![]);
    let (mut hidden, mut packed) = (None, None);
    // Over the field to the main road, which leads into the circle.
    let field = [[6655.0, -1170.0], [6635.0, -1160.0], [6590.0, -1165.0]].map(|[east, north]| DVec2::new(east, -north));
    let line = [field.to_vec(), along_the_road(&w, "south_coast", [[6545.0, -1140.0], [6400.0, -560.0]])].concat();
    let mut hands = Hands { line, next: 0, pressed: Drive::default() };
    while w.time() < 2700.0 && w.mission().outcome.is_none() {
        // At the wheel the player looks more often.
        let drives = packed.is_some() && said(&all, "This is the place") == 0;
        news.extend(run(&mut w, if drives { 0.25 } else { 1.0 }, |_| {}));
        let hears = |part: &str| said(&news, part) > 0;
        let now = w.time();
        let mut orders = vec![];
        if hears("set up with G. Until your antenna stands") {
            orders.extend([Order::Drive(Drive { brake: true, ..Drive::default() }), Order::SetUp(true)]);
        }
        if hears("switch the radar off with R") || hears("The radar of Lantern stays off") {
            orders.push(Order::Switch("radar".into(), false));
        }
        if hears("Now, radar on with R") || hears("With the radar on you can fire") || (packed.is_none() && hidden.is_some_and(|since| now > since + 60.0)) {
            orders.push(Order::Switch("radar".into(), true));
            hidden = None;
        }
        if hears("A missile is following the radio waves") {
            hidden = Some(now);
        }
        if hears("Pack up with G") {
            orders.push(Order::SetUp(false));
            packed = Some(now);
        }
        if drives && let Some(unit) = w.get(lantern).filter(|u| u.is_packed()) {
            orders.push(Order::Drive(hands.drive(&w, unit)));
        }
        if hears("This is the place") {
            orders.push(Order::Drive(Drive { brake: true, ..Drive::default() }));
        }
        if said(&all, "This is the place") > 0 && w.get(lantern).is_some_and(|u| u.is_packed() && u.velocity.length() < 0.1) {
            orders.extend([Order::Switch("radar".into(), true), Order::SetUp(true)]);
        }
        all.append(&mut news);
        w.step(&orders.into_iter().map(|order| Command { unit: lantern, order }).collect::<Vec<_>>());
        news.extend(w.events().iter().map(|e| (now, e.clone())));
    }
    all.append(&mut news);
    (w, all)
}

#[test]
fn a_player_who_follows_the_radio_survives_below_the_umbrella() {
    let mut won = 0;
    for seed in 1..=4 {
        let (w, events) = follow_the_umbrella(seed);
        let lantern = w.find("lantern").filter(|u| u.alive()).unwrap_or_else(|| panic!("seed {seed}: the radar vehicle is lost"));
        assert_eq!(lantern.health, lantern.kind.def.health, "seed {seed}");
        let steps = ["It turns toward the nearest enemy", "a reconnaissance drone", "two fighters come from the east", "Now, radar on with R", "a jammer behind it", "A missile is following", "Pack up with G", "The ship has launched", "You are set up again", "Now everything comes at once"];
        assert_eq!(steps.map(|part| said(&events, part)), [1; 10], "seed {seed}: {:?}", messages(&events));
        // The first missile falls on the place that the battery has left, about a minute after its launch. Of the four minutes for the move, one is left.
        let time = |part: &str| messages(&events).iter().find(|m| m.1.contains(part)).unwrap().0;
        assert!(time("This is the place") < time("The ship has launched") + 45.0 && objective(&w, "move") == Status::Complete, "seed {seed}: {:?}", messages(&events));
        assert!(time("You are set up again") < time("Pack up with G") + 180.0, "seed {seed}: {:?}", messages(&events));
        won += (w.mission().outcome == Some(true)) as u32;
    }
    assert!(won >= 2, "{won} of 4");
}

#[test]
fn automatic_crews_hold_the_umbrella() {
    let won = (1..=4).filter(|seed| {
        let mut w = standard("std:umbrella", *seed);
        play(&mut w, 45.0);
        w.mission().outcome == Some(true)
    });
    assert!(won.count() >= 2);
}

#[test]
fn the_umbrella_is_lost_with_a_store() {
    for (store, name) in [("port_store", "port"), ("airfield_store", "airfield")] {
        let mut w = standard("std:umbrella", 1);
        let events = kill(&mut w, store);
        assert_eq!((w.mission().outcome, objective(&w, name), said(&events, "has blown up")), (Some(false), Status::Failed, 1));
    }
}

/// Plays the mission of the landing as the radio says: hunts the submarine in the corvette, turns away from its torpedo, takes the port in a tank and returns to the guns of the corvette against the hovercraft. The crews do everything else.
fn follow_the_first_wave(seed: u64) -> (World, Vec<(f64, Event)>) {
    let mut w = standard("std:first_wave", seed);
    let ship = w.player();
    let mut all = run(&mut w, 3.0, |_| {});
    let mut pinged = f64::NEG_INFINITY;
    while w.time() < 2700.0 && w.mission().outcome.is_none() {
        let now = w.time();
        let seat = w.player();
        let mut orders = vec![];
        if seat == ship && w.get(ship).is_some_and(|u| u.manned) {
            if now > pinged + 20.0 {
                orders.push(Order::Ping);
                pinged = now;
            }
            orders.push(Order::Target(w.known(ship).iter().find(|c| c.hostile && c.class == Class::Submarine).map(|c| c.id)));
            let hunted = w.units().iter().any(|u| u.alive() && u.kind.id.0 == "std:light_torpedo");
            let launcher = ["torpedo_r", "torpedo_l"].into_iter().find(|name| w.can_launch(ship, part(&w, ship, name)).is_ok());
            orders.extend(launcher.filter(|_| !hunted).map(|name| Order::Launch(name.into())));
            if let Some(line) = w.torpedoes_near(ship).first().map(|l| l.with_y(0.0)) {
                let off = w.get(ship).unwrap().forward().cross(-line.normalize_or(DVec3::X)).y;
                orders.push(Order::Drive(Drive { throttle: 1.0, turn: (-3.0 * off).clamp(-1.0, 1.0), brake: false }));
                if line.length() < 1800.0 && (now as u64).is_multiple_of(20) {
                    orders.push(Order::Launch("noisemaker".into()));
                }
            }
            if said(&all, "The submarine is sunk") > 0 && now > 420.0 {
                orders.push(Order::Release);
            }
        }
        let mut commands: Vec<Command> = orders.into_iter().map(|order| Command { unit: seat, order }).collect();
        let returns = said(&all, "The guns of the corvettes (1) can stop") > 0;
        if seat == ship && said(&all, "Change to a tank with N") > 0 && !returns {
            let tank = ["anvil_1", "anvil_2", "anvil_3"].into_iter().find_map(|name| w.find(name)).unwrap().id;
            commands.extend([Order::Board, Order::Release].map(|order| Command { unit: tank, order }));
        }
        // The guns of the corvettes are wanted against the hovercraft.
        if returns && let Some(gunner) = ["cormorant", "petrel"].into_iter().find_map(|name| w.find(name)).filter(|u| u.id != seat && u.alive()) {
            commands.extend([Order::Board, Order::Release].map(|order| Command { unit: gunner.id, order }));
        }
        w.step(&commands);
        all.extend(w.events().iter().map(|e| (now, e.clone())));
        all.extend(run(&mut w, 1.0, |_| {}));
    }
    (w, all)
}

#[test]
fn a_player_who_follows_the_radio_lands_with_the_first_wave() {
    let (mut won, mut survived) = (0, 0);
    for seed in 1..=4 {
        let (w, events) = follow_the_first_wave(seed);
        // Whether or not the submarine is sunk by then, the landing force sets off.
        assert!(said(&events, "through the swept way: between") + said(&events, "We cannot wait any longer") > 0, "seed {seed}: {:?}", messages(&events));
        let steps = ["find its place with a ping", "We have the submarine", "Two patrol boats come", "is through the minefield", "Anvil is ashore", "take the port. Expect", "The port is ours"];
        assert_eq!(steps.map(|part| said(&events, part)), [1; 7], "seed {seed}: {:?}", messages(&events));
        let time = |part: &str| messages(&events).iter().find(|m| m.1.contains(part)).unwrap().0;
        assert!(steps.windows(2).all(|s| time(s[0]) < time(s[1])), "seed {seed}: {:?}", messages(&events));
        won += (w.mission().outcome == Some(true)) as u32;
        survived += w.get(w.player()).is_some_and(|u| u.alive()) as u32;
    }
    assert!(won >= 2 && survived >= 3, "{won} won and {survived} survived of 4");
}

#[test]
fn automatic_crews_land_and_hold_the_port() {
    let won = (1..=4).filter(|seed| {
        let mut w = standard("std:first_wave", *seed);
        play(&mut w, 45.0);
        w.mission().outcome == Some(true)
    });
    assert!(won.count() >= 2);
}

#[test]
fn the_first_wave_is_lost_with_the_ships_that_carry_its_tanks() {
    let mut w = standard("std:first_wave", 1);
    let mut events = vec![];
    for ship in ["crab_1", "albatross", "crab_2"] {
        assert_eq!(w.mission().outcome, None, "before the loss of {ship}");
        events.extend(kill(&mut w, ship));
    }
    events.extend(run(&mut w, 6.0, |_| {}));
    assert_eq!((w.mission().outcome, objective(&w, "fleet"), objective(&w, "hold")), (Some(false), Status::Failed, Status::Failed));
    assert_eq!((said(&events, "One of our landing ships is sunk"), said(&events, "All tanks are lost")), (1, 1));
}

#[test]
fn every_seat_comes_back_in_missions_that_nobody_can_fail() {
    // Two of them also need the ship on whose deck the seats begin.
    for (mission, ship) in [("practice", None), ("air_practice", None), ("carrier_training", Some("carrier")), ("bomb_training", None), ("torpedo_training", None), ("hunter_training", Some("cormorant"))] {
        let mut w = standard(&format!("std:{mission}"), 1);
        run(&mut w, 1.0, |_| {});
        let all = w.mission().mission.clone();
        let seats: Vec<&str> = all.units.iter().filter(|(name, p)| p.playable || **name == all.player).map(|(name, _)| name.as_str()).collect();
        for name in seats.iter().copied().chain(ship) {
            let (old, load) = (id(&w, name), w.find(name).unwrap().cargo.len());
            if w.get(old).unwrap().submerged() {
                // No bomb reaches it.
                let now = w.time();
                let boat = w.get_mut(old).unwrap();
                (boat.health, boat.destroyed) = (0.0, Some(now));
            } else {
                kill(&mut w, name);
            }
            run(&mut w, 8.0, |_| {});
            let new = w.find(name).filter(|u| u.alive() && u.id != old);
            assert!(new.is_some_and(|u| u.cargo.len() == load), "{name} of {mission} does not come back with everything");
            assert_eq!((w.mission().outcome, w.seats().len()), (None, seats.len()), "after the loss of {name} in {mission}");
        }
    }
}

#[test]
fn a_drone_that_lands_on_any_airfield_ends_the_practice_in_the_air() {
    for (airfield, [x, z]) in [("main", [2600.0, 4700.0]), ("castrana", [600.0, 1500.0])] {
        let mut w = standard("std:air_practice", 1);
        run(&mut w, 1.0, |_| {});
        let kestrel = id(&w, "kestrel");
        w.step(&[Command { unit: kestrel, order: Order::Board }]);
        w.put(kestrel, DVec3::new(x, 500.0, z), DVec3::NEG_X * 45.0);
        w.step(&[Command { unit: kestrel, order: Order::Land(None) }]);
        let mut waited = 0.0;
        while w.mission().outcome.is_none() {
            run(&mut w, 5.0, |_| {});
            waited += 5.0;
            assert!(waited < 900.0, "no end after the landing near {airfield}, but at {}", w.get(kestrel).unwrap().position);
        }
        let at = w.get(kestrel).unwrap().position;
        assert!(w.mission().outcome == Some(true) && w.terrain.strip(airfield).unwrap().on_runway(at.x, at.z), "it stands at {at} instead of {airfield}");
    }
}

#[test]
fn units_fall_silent_when_they_are_lost() {
    let message = |more: &str, text: &str| format!("{{ message = {{ from = 'Eye', {more}text = '{text}' }} }}");
    let actions = [message("", "free"), message("speaker = ['a'], ", "one"), message("speaker = ['a', 'b'], ", "both"), message("speaker = ['a'], instead = 'Base', ", "news"), message("speaker = ['late'], ", "late")].join(", ");
    let trigger = |name: &str, time: u32| format!("[triggers.{name}]\nwhen = {{ time = '{time}s' }}\ndo = [{actions}]\n");
    let late = "[units.late]\nunit = 'test:target'\nside = 'red'\nstart = { at = [0, 9000] }\nwaits = true\n[triggers.never]\nwhen = { time = '60min' }\ndo = [{ spawn = ['late'] }]\n";
    let mut w = world(&(UNITS.to_owned() + late + &trigger("before", 1) + &trigger("after", 5) + &trigger("last", 10)));
    let heard = |w: &mut World, seconds: f64| -> Vec<String> {
        let events = run(w, seconds, |_| {});
        events.iter().filter_map(|(_, e)| if let Event::Message { from, text } = e { Some(format!("{}: {}", from.as_ref().unwrap().get("en"), text.get("en"))) } else { None }).collect()
    };
    assert_eq!(heard(&mut w, 2.0), ["Eye: free", "Eye: one", "Eye: both", "Eye: news"]);
    kill(&mut w, "a");
    assert_eq!(heard(&mut w, 3.0), ["Eye: free", "Eye: both", "Base: news"]);
    kill(&mut w, "b");
    assert_eq!(heard(&mut w, 5.0), ["Eye: free", "Base: news"]);
}

#[test]
fn the_sonar_practice_teaches_to_turn_and_to_hide_below_the_layer() {
    for (depth, pings, unseen) in [(85.0, false, Status::Complete), (85.0, true, Status::Complete), (40.0, true, Status::Failed)] {
        let mut w = standard("std:sonar_training", 1);
        let own = w.player();
        let steer = |w: &mut World, turn: f64| w.step(&[Command { unit: own, order: Order::Drive(Drive { throttle: 0.4, turn, brake: false }) }]);
        steer(&mut w, 0.0);
        let events = run(&mut w, 20.0, |_| {});
        assert_eq!((said(&events, "You hear it"), said(&events, "Well done")), (1, 0));
        if pings {
            w.step(&[Command { unit: own, order: Order::Ping }]);
        } else {
            // To the west, and then straight on.
            steer(&mut w, -1.0);
            while w.get(own).unwrap().forward().x > -0.98 {
                run(&mut w, 1.0, |_| {});
            }
            steer(&mut w, 0.0);
        }
        let mut waited = 0.0;
        while w.find("hunter").is_none() {
            run(&mut w, 1.0, |_| {});
            waited += 1.0;
            assert!(waited < 180.0, "the place of the freighter stays unknown");
        }
        w.step(&[Command { unit: own, order: Order::Dive(depth) }]);
        let events = play(&mut w, 30.0);
        let progress = w.mission();
        let status = progress.mission.objectives.get_index_of("unseen").map(|i| progress.objectives[i]);
        assert_eq!((status, said(&events, "They have found you")), (Some(unseen), (unseen == Status::Failed) as usize), "at {depth} m after {:.0} s", w.time());
        assert_eq!(progress.outcome, (depth > 60.0).then_some(true), "the boat has to go below the layer");
    }
}

/// Plays the mission below the layer in the submarine and does what the radio says, from nothing but what the boat hears.
fn follow_below_the_layer(seed: u64) -> (World, Vec<(f64, Event)>) {
    const KNOT: f64 = 1852.0 / 3600.0;
    const DEEP: f64 = 85.0;
    let mut w = standard("std:below_the_layer", seed);
    let own = w.player();
    let tubes = part(&w, own, "torpedo");
    let toward = |w: &World, zone: &str| {
        let ((x, z), p) = (w.mission().mission.zones[zone].at.xz(), w.get(own).unwrap().position);
        (x - p.x).atan2(p.z - z)
    };
    let (mut all, mut news) = (vec![], vec![]);
    // Heading, speed in knots and depth that the player holds, and the torpedoes that are still to be fired at the carrier.
    let (mut heading, mut knots, mut depth, mut salvo) = (10f64.to_radians(), 6.0, 40.0, 0);
    let (mut fired, mut side, mut waits, mut turns, mut advised) = (f64::NEG_INFINITY, 1.0, false, None, f64::INFINITY);
    while w.time() < 7200.0 && w.mission().outcome.is_none() && w.get(own).is_some_and(|u| u.alive()) {
        news.extend(run(&mut w, 1.0, |_| {}));
        let hears = |part: &str| said(&news, part) > 0;
        let now = w.time();
        let mut orders = vec![];
        if hears("Hold A until we head west") {
            heading = -100f64.to_radians();
        }
        if hears("turn to the other side once more") {
            heading = 30f64.to_radians();
        }
        if hears("dive below the layer with Q") {
            depth = DEEP;
        }
        if hears("wait beside its way") {
            waits = true;
        }
        if waits && fired < 0.0 && turns.is_none() {
            (heading, knots) = (toward(&w, "ambush"), if objective(&w, "ambush") == Status::Complete { 0.0 } else { 6.0 });
        }
        if hears("Press W once for 6 knots and turn west") {
            turns = Some(now);
        }
        if let Some(since) = turns.filter(|_| fired < 0.0) {
            (heading, knots) = (if (((now - since) / 130.0) as u64).is_multiple_of(2) { -FRAC_PI_2 } else { FRAC_PI_2 }, 6.0);
        }
        if hears("fire four torpedoes") {
            (salvo, advised) = (4, now);
        }
        // The loud ship, or after a while the one that is heard best.
        let placed = || w.sounds(own).iter().filter(|s| s.hostile == Some(true) && s.is_fixed());
        let loud = placed().find(|s| w.loudness(s).is_some_and(|n| n > 38.0));
        let known = loud.or_else(|| placed().filter(|_| now > advised + 60.0).max_by(|a, b| a.strength.total_cmp(&b.strength))).map(|s| s.id);
        let runs = w.units().iter().any(|u| u.alive() && u.class() == Class::Torpedo && u.launch.is_some_and(|l| l.by == own));
        let sunk = objective(&w, "carrier") == Status::Complete;
        if salvo == 0 && fired > 0.0 && !sunk && !runs && now > fired + 60.0 {
            salvo = 2;
        }
        if salvo > 0 && known.is_some() {
            orders.push(Order::Target(known));
            if w.get(own).unwrap().target == known && w.can_launch(own, tubes).is_ok() {
                orders.push(Order::Launch("torpedo".into()));
                (salvo, fired) = (salvo - 1, now);
                heading = toward(&w, "exit");
            }
        }
        if hears("time to go home") || sunk {
            (heading, knots) = (toward(&w, "exit"), 6.0);
        }
        // Away from a torpedo at full speed, and aside behind a noisemaker.
        let mut flees = None;
        if let Some(line) = w.torpedoes_near(own).first().copied() {
            let away = (-line.x).atan2(line.z);
            let near = line.length() < 2000.0;
            flees = Some(away + if near { side } else { 0.0 });
            if near && (now as u64).is_multiple_of(20) {
                side = -side;
                orders.push(Order::Launch("noisemaker".into()));
            }
        }
        let unit = w.get(own).unwrap();
        let bow = unit.forward();
        let off = kazakiri_sim::ship::wrap(flees.unwrap_or(heading) - bow.x.atan2(-bow.z));
        let throttle = if flees.is_some() { 1.0 } else { knots * KNOT / (30.0 * KNOT) };
        orders.extend([Order::Drive(Drive { throttle, turn: (1.5 * off).clamp(-1.0, 1.0), brake: false }), Order::Dive(if flees.is_some() { 150.0 } else { depth })]);
        all.append(&mut news);
        w.step(&orders.into_iter().map(|order| Command { unit: own, order }).collect::<Vec<_>>());
        news.extend(w.events().iter().map(|e| (now, e.clone())));
    }
    all.append(&mut news);
    (w, all)
}

#[test]
fn a_player_who_follows_the_radio_comes_home_from_below_the_layer() {
    let (mut won, mut alive) = (0, 0);
    for seed in 1..=4 {
        let (w, events) = follow_below_the_layer(seed);
        let steps = ["train our ears", "One slow screw", "There it is", "Fast screws", "dive below the layer with Q", "That is the carrier", "wait beside its way", "This is the place", "The first corvette passes", "The carrier comes within reach", "The torpedoes run on their wires", "lowers a sonar on a cable"];
        assert_eq!(steps.map(|part| said(&events, part)), [1; 12], "seed {seed}: {:?}", messages(&events));
        // No silence is longer than a minute and a half at the highest speed of time.
        let times: Vec<f64> = messages(&events).iter().map(|m| m.0).take_while(|t| *t < 1500.0).collect();
        assert!(times.windows(2).all(|t| t[1] - t[0] < 720.0), "seed {seed}: {times:.0?}");
        alive += w.find("manta").is_some_and(|u| u.alive()) as u32;
        won += (w.mission().outcome == Some(true)) as u32;
    }
    assert!(alive >= 3 && won >= 2, "won {won}, alive {alive}");
}

#[test]
fn automatic_crews_sink_the_carrier_and_come_home() {
    let won = (1..=4).filter(|seed| {
        let mut w = standard("std:below_the_layer", *seed);
        play(&mut w, 100.0);
        w.mission().outcome == Some(true)
    });
    assert!(won.count() >= 2);
}

#[test]
fn whoever_only_waits_below_the_layer_loses_the_carrier_and_nothing_else() {
    let mut w = standard("std:below_the_layer", 1);
    let own = w.player();
    w.step(&[Command { unit: own, order: Order::Drive(Drive::default()) }, Command { unit: own, order: Order::Dive(85.0) }]);
    let mut events = vec![];
    while w.mission().outcome.is_none() && w.time() < 6000.0 {
        events.extend(run(&mut w, 1.0, |_| {}));
    }
    assert_eq!((w.mission().outcome, objective(&w, "carrier"), objective(&w, "listen")), (Some(false), Status::Failed, Status::Complete));
    assert_eq!((said(&events, "reached the open sea"), said(&events, "They have found us")), (1, 0));
    assert!(w.get(own).is_some_and(|u| u.alive()));
}

#[test]
fn sinking_the_freighter_ends_the_hunt_for_the_carrier() {
    let mut w = standard("std:below_the_layer", 1);
    let events = kill(&mut w, "halcyon");
    assert_eq!((w.mission().outcome, said(&events, "a civilian freighter")), (Some(false), 1));
}

/// Attacks a target from a ship like a player who pings again and again, with a number of shots after every ping, and gives what happens until the target is gone.
fn attack(w: &mut World, seat: &str, target: &str, weapon: &str, shots: u32) -> Vec<(f64, Event)> {
    let (own, start) = (id(w, seat), w.time());
    let launcher = part(w, own, weapon);
    let mut events = vec![];
    while w.find(target).is_some_and(|u| u.alive()) {
        assert!(w.time() - start < 900.0, "{target} is still there");
        w.step(&[Command { unit: own, order: Order::Ping }]);
        events.extend(run(w, 1.0, |_| {}));
        let Some(place) = w.find(target).map(|u| u.position) else { break };
        let contact = w.known(own).iter().find(|c| c.hostile && c.position.distance(place) < 400.0).map(|c| c.id);
        w.step(&[Command { unit: own, order: Order::Target(contact) }]);
        let mut left = shots;
        // Everything is over before the next ping.
        for _ in 0..400 {
            if contact.is_some() && left > 0 && w.can_launch(own, launcher).is_ok() {
                w.step(&[Command { unit: own, order: Order::Launch(weapon.into()) }]);
                left -= 1;
            }
            events.extend(run(w, 0.1, |_| {}));
        }
    }
    events.extend(run(w, 3.0, |_| {}));
    events
}

#[test]
fn the_torpedo_practice_leads_from_the_first_ping_to_the_escape() {
    for dodges in [true, false] {
        let mut w = standard("std:torpedo_training", 1);
        let mut events = run(&mut w, 3.0, |_| {});
        assert_eq!(said(&events, "a target ship crosses"), 1);
        events.extend(attack(&mut w, "manta", "target_ship", "torpedo", 1));
        assert_eq!((objective(&w, "ship"), said(&events, "hangs on a wire"), said(&events, "change to Cormorant")), (Status::Complete, 1, 1));

        let own = id(&w, "cormorant");
        w.step(&[Command { unit: own, order: Order::Board }]);
        events.extend(run(&mut w, 2.0, |_| {}));
        assert_eq!(said(&events, "hunts submarines"), 1);
        events.extend(attack(&mut w, "cormorant", "shallow_boat", "rocket", 10));
        assert_eq!((objective(&w, "rockets"), said(&events, "runs 100 m deep")), (Status::Complete, 1));
        assert!(w.get(own).is_some(), "the first load of rockets is enough");
        events.extend(attack(&mut w, "cormorant", "deep_boat", "torpedo_r", 1));
        assert_eq!((objective(&w, "deep"), said(&events, "your turn to run")), (Status::Complete, 1));

        let steer = |w: &mut World, throttle: f64, turn: f64| w.step(&[Command { unit: own, order: Order::Drive(Drive { throttle, turn, brake: false }) }]);
        let mut releases = vec![1900.0, 900.0];
        let mut turn = 0.0;
        steer(&mut w, if dodges { 1.0 } else { 0.0 }, 0.0);
        while w.mission().outcome.is_none() {
            assert!(w.time() < 3600.0, "the practice does not end");
            events.extend(run(&mut w, 0.5, |_| {}));
            let (place, ahead) = (w.get(own).unwrap().position, w.get(own).unwrap().forward());
            let line = w.units().iter().find(|u| u.alive() && u.class() == Class::Torpedo).map(|t| (place - t.position).with_y(0.0));
            let Some(line) = line.filter(|_| dodges) else { continue };
            if releases.first().is_some_and(|r| line.length() < *r) {
                releases.remove(0);
                w.step(&[Command { unit: own, order: Order::Launch("noisemaker".into()) }]);
                turn = if releases.is_empty() { -1.0 } else { 1.0 };
            }
            // Away from the torpedo, and to one side after every noisemaker.
            let off = ahead.cross(line.normalize()).y;
            let wanted = if turn != 0.0 { turn } else { (-3.0 * off).clamp(-1.0, 1.0) };
            steer(&mut w, 1.0, wanted);
        }
        assert_eq!((w.mission().outcome, said(&events, "Turn your stern")), (Some(true), 1));
        let unhurt = if dodges { Status::Complete } else { Status::Failed };
        assert_eq!((objective(&w, "unhurt"), said(&events, "You got away"), said(&events, "It has hit you")), (unhurt, dodges as usize, !dodges as usize));
        assert!(w.get(own).unwrap().health > 0.9 * w.get(own).unwrap().kind.def.health, "a practice torpedo only scratches");
    }
}

#[test]
fn whoever_has_fired_everything_starts_the_torpedo_practice_again() {
    let mut w = standard("std:torpedo_training", 1);
    let own = id(&w, "cormorant");
    w.step(&[Command { unit: own, order: Order::Board }]);
    run(&mut w, 3.0, |_| {});
    for _ in 0..2 {
        let own = id(&w, "cormorant");
        let rocket = part(&w, own, "rocket");
        w.get_mut(own).unwrap().equipment[rocket].count = 0;
        let events = run(&mut w, 1.0, |_| {});
        let new = id(&w, "cormorant");
        assert_eq!((said(&events, "loaded again"), w.get(new).unwrap().equipment[rocket].count), (1, 36));
        assert!(new != own && w.player() == new && w.get(new).unwrap().manned);
    }
    for (name, weapon) in [("cormorant", "test:bomb"), ("manta", "std:depth_charge")] {
        let unit = id(&w, name);
        w.get_mut(unit).unwrap().health = 1.0;
        let above = w.get(unit).unwrap().position + DVec3::Y * (w.get(unit).unwrap().kind.hull.high.y + 12.0);
        w.insert(&weapon.into(), w.side("red"), above, DVec3::ZERO).unwrap();
        let events = run(&mut w, 6.0, |_| {});
        assert!(events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit: u, .. } if *u == unit)), "{name} is still whole");
        assert!(w.find(name).is_some_and(|u| u.alive() && u.id != unit));
    }
    assert_eq!(w.mission().outcome, None);
}

#[test]
fn nobody_disturbs_the_torpedo_practice_of_a_player_who_waits() {
    let mut w = standard("std:torpedo_training", 1);
    let own = id(&w, "cormorant");
    let mut events = run(&mut w, 900.0, |_| {});
    w.step(&[Command { unit: own, order: Order::Board }]);
    events.extend(run(&mut w, 900.0, |_| {}));
    let shots = events.iter().filter(|(_, e)| matches!(e, Event::Damaged { .. } | Event::Destroyed { .. } | Event::Launched { .. } | Event::Fired { .. })).count();
    assert_eq!((shots, w.mission().outcome), (0, None));
    for name in ["target_ship", "shallow_boat"] {
        let unit = w.find(name).unwrap();
        assert!(unit.velocity.length() > 1.0 && unit.position.distance(w.get(own).unwrap().position) < 14_000.0, "{name} at {}", unit.position);
    }
}

#[test]
fn a_crash_is_no_failed_attack() {
    let mut w = standard("std:strike", 1);
    let mut events = run(&mut w, 1.0, |_| {});
    events.extend(kill(&mut w, "viper"));
    assert_eq!(w.mission().outcome, Some(false));
    events.extend(run(&mut w, 15.0, |_| {}));
    assert_eq!([said(&events, "no missile left"), said(&events, "The attack has failed")], [0, 0]);
}

#[test]
fn an_attack_without_missiles_fails_only_when_a_ship_is_left_to_sink() {
    let mut w = standard("std:reinforcement", 1);
    let mut events = kill(&mut w, "first");
    for name in ["viper", "cobra"] {
        let unit = id(&w, name);
        let gannet = part(&w, unit, "gannet");
        w.get_mut(unit).unwrap().equipment[gannet].count = 0;
    }
    events.extend(run(&mut w, 30.0, |_| {}));
    let time = |part: &str| messages(&events).iter().find(|m| m.1.contains(part)).map(|m| m.0).unwrap_or_else(|| panic!("nobody says {part}"));
    assert!((time("The attack has failed") - time("a second destroyer") - 5.0).abs() < 0.2);
    assert_eq!(w.mission().outcome, Some(false));
}

#[test]
fn nobody_asks_to_protect_a_freighter_that_is_home() {
    let mut w = standard("std:convoy", 1);
    let halcyon = id(&w, "halcyon");
    let MotionState::Ship(_) = w.get(halcyon).unwrap().motion else { panic!("not a ship") };
    w.get_mut(halcyon).unwrap().position = DVec3::new(300.0, 0.0, -9000.0);
    run(&mut w, 0.5, |_| {});
    let events = kill(&mut w, "petrel");
    assert_eq!([said(&events, "At least one of them is safe"), said(&events, "Protect the other one")], [1, 0]);
    let mut w = standard("std:convoy", 1);
    let events = kill(&mut w, "petrel");
    assert_eq!([said(&events, "At least one of them is safe"), said(&events, "Protect the other one")], [0, 1]);
}

#[test]
fn the_trucks_do_not_turn_back_when_the_ridge_falls_late() {
    let mut w = standard("std:relief", 1);
    let route = |w: &World| w.find("mule_1").unwrap().orders.given.route.clone();
    assert_eq!(route(&w), None);
    // Everything but the ridge has fallen, which alone does not open the road.
    for name in ["ring_1", "ring_2", "sentry"] {
        kill(&mut w, name);
    }
    for name in ["ridge_1", "ridge_2", "ridge_3"] {
        kill(&mut w, name);
    }
    run(&mut w, 31.0, |_| {});
    assert_eq!(route(&w).as_deref(), Some("first_leg"));
    run(&mut w, 31.0, |_| {});
    for name in ["reserve_1", "reserve_2", "reserve_3"] {
        kill(&mut w, name);
    }
    let events = run(&mut w, 6.0, |_| {});
    assert_eq!(route(&w).as_deref(), Some("second_leg"));
    assert_eq!(said(&events, "go for the enemy south"), 0, "nobody is left there");
}

fn lost(events: &[(f64, Event)], unit: UnitId) -> bool {
    events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit: u, .. } if *u == unit))
}

#[test]
fn automatic_pilot_completes_the_strike() {
    let mut won = 0;
    for seed in 1..=6 {
        let mut w = standard("std:strike", seed);
        let (viper, ship) = (w.player(), id(&w, "destroyer"));
        let events = play(&mut w, 12.0);
        let shots = events.iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == viper)).count();
        let defence = events.iter().filter(|(_, e)| matches!(e, Event::Launched { by, .. } if *by == ship)).count();
        assert!(shots >= 4 && defence >= 1, "seed {seed}: {shots} launches against {defence}");
        assert!(!lost(&events, viper), "seed {seed}: the aircraft was lost");
        if w.mission().outcome == Some(true) {
            won += 1;
            assert!(lost(&events, ship) && w.time() > 150.0, "seed {seed}: after {:.0} s", w.time());
        }
        println!("seed {seed}: {:?} after {:.0} s, {shots} launches against {defence}", w.mission().outcome, w.time());
    }
    assert!(won >= 3, "{won} of 6 strikes succeed");
}

#[test]
fn automatic_pilots_hardly_push() {
    for seed in [1, 2] {
        let mut w = standard("std:reinforcement", seed);
        w.step(&[Command { unit: w.player(), order: Order::Release }]);
        let mut pushed = std::collections::BTreeMap::new();
        while w.time() < 600.0 && w.mission().outcome.is_none() {
            w.step(&[]);
            for u in w.units().iter().filter(|u| u.alive()) {
                if u.flight().is_some_and(|s| s.load.y < -1.0) {
                    *pushed.entry(u.name.clone()).or_insert(0.0) += STEP;
                }
            }
        }
        assert!(pushed.values().all(|t| *t < 12.0), "seconds below -1 g: {pushed:.1?}");
    }
}

#[test]
fn second_ship_arrives_after_the_first_is_sunk() {
    let mut w = standard("std:reinforcement", 2);
    let first = id(&w, "first");
    assert!(w.find("second").is_none());
    w.step(&[Command { unit: w.player(), order: Order::Release }]);
    run(&mut w, 60.0, |_| {});
    w.get_mut(first).unwrap().health = 1.0;
    let at = w.get(first).unwrap().position + DVec3::Y * 25.0;
    let bomb = w.insert(&"test:bomb".into(), w.side("blue"), at, DVec3::ZERO).unwrap();
    let events = run(&mut w, 30.0, |w| {
        if w.get(bomb).is_some() {
            put(w, bomb, at, DVec3::ZERO);
        }
    });
    let sunk = events.iter().find(|(_, e)| matches!(e, Event::Destroyed { unit, .. } if *unit == first)).unwrap().0;
    let second = id(&w, "second");
    let appeared = events.iter().find(|(_, e)| matches!(e, Event::Appeared(unit) if *unit == second)).unwrap().0;
    assert!((appeared - sunk - 15.0).abs() < 0.2, "after {:.1} s", appeared - sunk);
    let (from, to) = (w.get(first).unwrap().position, w.get(second).unwrap().position);
    assert!(from.with_y(0.0).angle_between(to.with_y(0.0)).to_degrees() > 60.0, "from another direction");
    assert_eq!(w.mission().objectives, [Status::Complete, Status::Open]);
    assert_eq!(w.mission().outcome, None);
    kill(&mut w, "second");
    run(&mut w, 1.0, |_| {});
    assert_eq!(w.mission().outcome, Some(true));
}

/// Flies the approach from the south and stops on the runway.
fn land(w: &World, unit: UnitId) -> Controls {
    let s = w.get(unit).unwrap().flight().unwrap();
    let strip = &w.terrain.strips[0];
    let p = strip.local(s.position.x, s.position.z);
    let height = s.position.y - strip.center.y - w.get(unit).unwrap().kind.center.y;
    let before = p.y - (strip.half_length - 300.0);
    let speed = 77.0;
    let mut c = Controls { gear: true, flaps: true, ..Default::default() };
    if s.on_wheels {
        (c.brake, c.aim) = (true, Some(DVec3::NEG_Z));
    } else if height < 9.0 {
        (c.lever, c.aim) = (0.15, Some(DVec3::new(0.0, -0.021, -1.0)));
    } else {
        c.lever = (0.4 + (speed - s.velocity.length()) * 0.08).clamp(0.0, 1.0);
        c.brake = s.velocity.length() > speed + 25.0;
        let wanted = before.min(6000.0) * 0.0524;
        if before > 6500.0 {
            // First to a point in front of the runway at the height of the glide path.
            let join = strip.place(0.0, strip.half_length + 5700.0) + DVec3::Y * 330.0 - s.position;
            c.aim = Some(join.with_y(0.0).normalize() + DVec3::Y * (join.y / 1500.0).clamp(-0.12, 0.08));
            return c;
        }
        c.aim =Some(DVec3::new((-p.x / 1500.0).clamp(-0.4, 0.4), (-0.0524 + (wanted - height) / 600.0).clamp(-0.12, 0.08), -1.0));
    }
    c
}

#[test]
fn training_can_be_flown_from_takeoff_to_landing() {
    let mut w = standard("std:training", 1);
    let viper = w.player();
    let mut all = run(&mut w, 1.0, |_| {});
    w.step(&[Command { unit: viper, order: Order::Release }]);
    while w.mission().objectives[2] != Status::Complete && w.time() < 600.0 {
        all.extend(run(&mut w, 1.0, |_| {}));
        assert!(w.get(viper).is_some_and(|u| u.alive()), "lost after {:.0} s", w.time());
    }
    assert_eq!(w.mission().objectives, [Status::Complete, Status::Complete, Status::Complete, Status::Open]);
    // The route leads to a point south of the field, from which the approach begins.
    while w.get(viper).unwrap().position.z < 10_500.0 && w.time() < 600.0 {
        run(&mut w, 1.0, |_| {});
    }
    while w.mission().outcome.is_none() && w.time() < 900.0 {
        let c = land(&w, viper);
        w.step(&[Command { unit: viper, order: Order::Fly(c) }]);
    }
    let u = w.get(viper).expect("the aircraft is still there");
    assert_eq!(w.mission().outcome, Some(true), "at {:?} with {:.0} m/s after {:.0} s", u.position, u.velocity.length(), w.time());
    assert!((180.0..900.0).contains(&w.time()), "took {:.0} s", w.time());
    assert_eq!(messages(&all).first().map(|m| m.1.as_str()), Some("Viper, cleared for takeoff. Wind calm."));
}

#[test]
fn automatic_pilot_takes_off_and_keeps_clear_of_mountains() {
    let route = "[units.player]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { runway = 'home' }\norders = { route = 'over' }\n[routes.over]\npoints = [[0, 9000], [7000, 600], [24000, -6000], [9000, 24000], [-15500, 13000]]\nspeed = '230m/s'\naltitude = '150m'\n";
    let mut w = try_world(library(), "test:archipelago", route, 1).unwrap();
    let player = w.player();
    w.step(&[Command { unit: player, order: Order::Release }]);
    let (mut lowest, mut highest, mut near) = (f64::MAX, 0.0f64, vec![f64::MAX; 5]);
    let points = [[0.0, 9000.0], [7000.0, 600.0], [24000.0, -6000.0], [9000.0, 24000.0], [-15500.0, 13000.0]];
    run(&mut w, 420.0, |w| {
        let Some(u) = w.get(player) else { return };
        let height = u.position.y - w.terrain.surface(u.position.x, u.position.z);
        if w.time() > 60.0 {
            lowest = lowest.min(height);
            highest = highest.max(u.position.y);
        }
        for (n, p) in near.iter_mut().zip(points) {
            *n = n.min((u.position.x - p[0]).hypot(u.position.z + p[1]));
        }
    });
    let u = w.get(player).expect("the aircraft hit something");
    assert!(u.alive() && lowest > 40.0, "came down to {lowest:.0} m above the ground");
    assert!(highest > 500.0, "the route leads over mountains, but the aircraft stayed below {highest:.0} m");
    assert!(near.iter().all(|d| *d < 4000.0), "{near:?}");
    let last = DVec3::new(-15500.0, u.position.y, -13000.0);
    assert!(u.position.distance(last) < 7000.0, "waits {:.0} m from the last point", u.position.distance(last));
    assert!(u.flight().unwrap().gear == 0.0);
}

#[test]
fn automatic_pilot_takes_off_with_full_tanks() {
    for unit in ["std:interceptor", "test:trainer", "test:freighter"] {
        let text = format!("[units.plane]\nunit = '{unit}'\nside = 'blue'\nstart = {{ runway = 'home' }}\norders = {{ route = 'out' }}\n[routes.out]\npoints = [[0, 90000]]\nspeed = '180m/s'\naltitude = '900m'\n");
        let mut w = try_world(library(), "test:archipelago", &text, 1).unwrap();
        let plane = id(&w, "plane");
        let (mut off, mut slowest, mut lowest) = (None, f64::MAX, f64::MAX);
        run(&mut w, 240.0, |w| {
            let Some((u, s, craft)) = w.get(plane).and_then(|u| Some((u, u.flight()?, u.kind.aircraft.as_ref()?))) else { return };
            if !s.on_wheels {
                off.get_or_insert(w.time());
                slowest = slowest.min(s.indicated_speed() / craft.approach_speed(s.mass(craft)));
            }
            lowest = craft.spec.hull.iter().map(|p| u.position + u.attitude * (*p - craft.spec.center)).map(|p| p.y - w.terrain.surface(p.x, p.z)).fold(lowest, f64::min);
        });
        let u = w.get(plane).unwrap_or_else(|| panic!("{unit} is lost"));
        let s = u.flight().unwrap();
        assert!(u.alive() && off.is_some() && lowest > 0.0, "{unit}: lowest hull {lowest:.2} m");
        assert!(slowest > 0.9, "{unit} slows down to {slowest:.2} of its approach speed");
        assert!((u.position.y - 900.0).abs() < 60.0 && s.gear == 0.0 && s.flaps == 0.0, "{unit} at {:.0} m with flaps {:.1}", u.position.y, s.flaps);
    }
}

#[test]
fn automatic_pilot_flies_over_narrow_ridges() {
    let mut library = library();
    // A row of rocks right on the route, each about as wide as it is high.
    let rocks: String = (0..6).map(|i| format!("[layers.rock{i}]\ntype = 'plateau'\nat = [0, {}]\nradius = '15m'\nheight = '300m'\nblend = '120m'\n", 9000 + i * 2550)).collect();
    add_map(&mut library, "test:rocks", &format!("name = 'Rocks'\nsize = '60km'\n{rocks}"));
    let text = "[units.jet]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { at = [0, 0], altitude = '60m', speed = '280m/s' }\norders = { route = 'over' }\n[routes.over]\npoints = [[0, 29000]]\nspeed = '320m/s'\naltitude = '60m'";
    let mut w = try_world(library, "test:rocks", text, 1).unwrap();
    let jet = id(&w, "jet");
    let mut lowest = f64::MAX;
    run(&mut w, 85.0, |w| {
        let u = w.get(jet).expect("the aircraft is gone");
        assert!(u.alive(), "hit a rock at {}", u.position);
        lowest = lowest.min(u.position.y - w.terrain.surface(u.position.x, u.position.z));
    });
    assert!(lowest > 25.0, "down to {lowest:.0} m above the ground");
}

/// Everything about the units of a world that a difference would show up in.
fn fingerprint(w: &World) -> Vec<u64> {
    let bits = |v: DVec3| [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()];
    w.units().iter().flat_map(|u| [u.id.0 as u64, u.health.to_bits()].into_iter().chain(bits(u.position)).chain(bits(u.velocity)).chain(u.equipment.iter().map(|e| e.count as u64 ^ e.azimuth.to_bits()))).collect()
}

#[test]
fn equal_seeds_and_commands_give_identical_worlds() {
    let go = |seed: u64| {
        let mut w = standard("std:strike", seed);
        let viper = w.player();
        let mut shots = 0;
        let mut prints = vec![];
        for i in 0..(330.0 / STEP) as u64 {
            let commands: &[Command] = match i {
                0 => &[Command { unit: viper, order: Order::Release }],
                20_000 => &[Command { unit: viper, order: Order::Launch("chaff".into()) }],
                _ => &[],
            };
            w.step(commands);
            shots += w.events().iter().filter(|e| matches!(e, Event::Fired { .. })).count();
            if i % 1200 == 0 {
                prints.push(fingerprint(&w));
            }
        }
        (prints, shots, w.units().iter().filter(|u| u.class() == Class::Ship).count())
    };
    let (a, b) = (go(5), go(5));
    assert_eq!(a, b);
    assert!(a.1 > 0, "the guns fired, so that random numbers were involved");
    assert_ne!(a.0, go(6).0, "another seed gives another course");
}
