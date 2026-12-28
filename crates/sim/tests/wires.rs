//! Aircraft with wings on the decks of ships under way: starts by catapult and over a ski jump, landings on the wires, and the crew that moves them.

mod support;

use kazakiri_sim::deck::{Act, Deck};
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Command, Controls, Event, Order, UnitId, World};
use support::*;

const STRAIGHT: &str = "[[60000, 0]]";
/// The turns come while aircraft are on their way.
const TURNING: &str = "[[1500, 0], [1500, -2500], [-1500, -2500], [-1500, 0]]";

/// A carrier that sails to the east at 28 kt, or turns after a while.
fn fleet(ship: &str, route: &str, more: &str, seed: u64) -> World {
    let text = format!(
        "[units.carrier]\nunit = '{ship}'\nside = 'blue'\nstart = {{ at = [0, 0], heading = '90deg', speed = '28kt' }}\norders = {{ route = 'way' }}\n[routes.way]\npoints = {route}\nspeed = '28kt'\nrepeat = true\n[routes.out]\npoints = [[90000, -3000]]\nspeed = '180m/s'\naltitude = '1km'\n{more}"
    );
    let mut library = library();
    add_map(&mut library, "test:wide", "name = 'Sea'\nsize = '200km'");
    try_world(library, "test:wide", &text, seed).unwrap()
}

fn fighter(name: &str, start: &str, orders: &str) -> String {
    format!("[units.{name}]\nunit = 'std:interceptor'\nside = 'blue'\nstart = {start}\norders = {{ {orders} }}\n")
}

/// Place of a unit in the model of the carrier.
fn on_ship(w: &World, id: UnitId) -> DVec3 {
    let (ship, u) = (w.find("carrier").unwrap(), w.get(id).unwrap());
    ship.attitude.inverse() * (u.position - ship.position) + ship.kind.center
}

fn alive(w: &World, id: UnitId) -> bool {
    w.get(id).is_some_and(|u| u.alive() && u.crash().is_none())
}

fn is_held(w: &World, id: UnitId) -> bool {
    w.get(id).unwrap().flight().unwrap().tied.is_some_and(|t| t.act == Act::Hold)
}

#[test]
fn a_catapult_throws_an_automatic_aircraft_into_the_air() {
    for place in ["catapult_1", "catapult_2", "catapult_3", "catapult_4"] {
        let mut w = fleet("std:carrier", STRAIGHT, &fighter("jet", &format!("{{ deck = {{ ship = 'carrier', place = '{place}' }} }}"), "route = 'out'"), 1);
        let jet = id(&w, "jet");
        let (mut hardest, mut lowest, mut flew) = (0.0f64, f64::MAX, None);
        let number = place.strip_prefix("catapult_").unwrap();
        let part = |w: &World, name: &str| w.find("carrier").unwrap().input(&format!("flight_deck.{name}_{number}")).unwrap();
        let mut ahead = None;
        run(&mut w, 60.0, |w| {
            assert!(alive(w, jet), "{place}: lost after {:.1} s at {:.1}", w.time(), on_ship(w, jet));
            // The shuttle stays below the front wheel, and the shield stands behind the engines.
            if let Some(Act::Launch { from, to, .. }) = w.get(jet).unwrap().flight().unwrap().tied.map(|t| t.act) {
                let gap = part(w, "shuttle") * to.distance(from) - on_ship(w, jet).distance(from);
                let least = *ahead.get_or_insert(gap);
                assert!((gap - least).abs() < 1.0 && part(w, "shield") == 1.0, "{place}: {gap:.2} m");
            }
            let s = w.get(jet).unwrap().flight().unwrap();
            hardest = hardest.max(-s.load.z);
            if !s.on_wheels {
                flew.get_or_insert(w.time());
                lowest = lowest.min(s.position.y);
            }
        });
        assert!((3.0..5.0).contains(&hardest), "{place}: {hardest:.1} g");
        assert!(flew.is_some_and(|t| t < 20.0) && lowest > 15.0, "{place}: flew at {flew:?}, lowest at {lowest:.1} m");
        assert!(w.get(jet).unwrap().position.y > 300.0, "{place}: at {:.0} m", w.get(jet).unwrap().position.y);
        assert!(ahead.is_some() && part(&w, "shuttle") == 0.0 && part(&w, "shield") == 0.0, "both are back at rest");
    }
}

#[test]
fn a_ski_jump_throws_an_aircraft_upward() {
    for place in ["start_1", "start_2"] {
        let mut w = fleet("std:red_carrier", STRAIGHT, &fighter("jet", &format!("{{ deck = {{ ship = 'carrier', place = '{place}' }} }}"), "route = 'out'"), 1);
        let jet = id(&w, "jet");
        let (mut steepest, mut lowest) = (0.0f64, f64::MAX);
        run(&mut w, 60.0, |w| {
            assert!(alive(w, jet), "{place}: lost after {:.1} s at {:.1}, {:.1}", w.time(), on_ship(w, jet), w.get(jet).unwrap().velocity);
            let s = w.get(jet).unwrap().flight().unwrap();
            if !s.on_wheels && s.tied.is_none() {
                lowest = lowest.min(s.position.y);
                steepest = steepest.max(s.velocity.y);
            }
        });
        assert!(steepest > 8.0 && lowest > 18.0, "{place}: climbs with {steepest:.1} m/s, lowest at {lowest:.1} m");
        assert!(w.get(jet).unwrap().position.y > 300.0, "{place}: at {:.0} m", w.get(jet).unwrap().position.y);
    }
}

#[test]
fn automatic_aircraft_land_on_the_wires_of_ships_under_way() {
    let starts = ["[-16000, 4000]", "[12000, -8000]", "[3000, 14000]", "[-9000, -9000]", "[0, 9000]"];
    for (ship, route) in [("std:carrier", STRAIGHT), ("std:carrier", TURNING), ("std:red_carrier", STRAIGHT), ("std:red_carrier", TURNING)] {
        for (seed, start) in starts.iter().enumerate() {
            let mut w = fleet(ship, route, &fighter("jet", &format!("{{ at = {start}, altitude = '900m', heading = '20deg', speed = '180m/s' }}"), "land = 'carrier'"), seed as u64 + 1);
            let jet = id(&w, "jet");
            let mut down = None;
            let mut hardest = 0.0f64;
            run(&mut w, 700.0, |w| {
                assert!(alive(w, jet), "{ship} {route} from {start}: lost after {:.0} s at {:.1} with {:.1}, {:?}", w.time(), on_ship(w, jet), w.get(jet).unwrap().velocity, w.get(jet).unwrap().approach());
                let s = w.get(jet).unwrap().flight().unwrap();
                hardest = hardest.max(s.wire.unwrap_or(0.0));
                if s.tied.is_some() {
                    down.get_or_insert(w.time());
                }
            });
            assert!(down.is_some(), "{ship} {route} from {start} is still at {:.0}, {:?}", on_ship(&w, jet), w.get(jet).unwrap().approach());
            assert!((8.0..28.0).contains(&hardest), "{ship}: a wire with {hardest:.1} m/s2");
        }
    }
}

#[test]
fn a_held_aircraft_stays_on_its_place_while_the_ship_turns() {
    let mut w = fleet("std:carrier", TURNING, &fighter("jet", "{ deck = { ship = 'carrier', place = 'park_9' } }", ""), 1);
    let jet = id(&w, "jet");
    let (at, heading) = (on_ship(&w, jet), w.find("carrier").unwrap().forward());
    let mut farthest = 0.0f64;
    run(&mut w, 600.0, |w| farthest = farthest.max(on_ship(w, jet).distance(at)));
    assert!(w.find("carrier").unwrap().forward().dot(heading) < 0.2, "the ship has turned");
    // Ships move after what stands on them, which is the way of one step.
    assert!(is_held(&w, jet) && farthest < 0.25, "it has moved by {farthest:.2} m on the deck");
}

/// Flies like a human with a lever and an aim.
fn fly(w: &mut World, id: UnitId, controls: Controls) {
    w.step(&[Command { unit: id, order: Order::Fly(controls) }]);
}

#[test]
fn full_power_brings_a_human_from_a_parking_place_into_the_air() {
    let mut w = fleet("std:carrier", STRAIGHT, &fighter("player", "{ deck = { ship = 'carrier', place = 'park_9' } }", ""), 1);
    let me = id(&w, "player");
    let place = on_ship(&w, me);
    fly(&mut w, me, Controls { lever: 0.5, ..Controls::default() });
    run(&mut w, 15.0, |_| {});
    assert!(is_held(&w, me) && on_ship(&w, me).distance(place) < 0.3, "half power is no wish to start");
    fly(&mut w, me, Controls { lever: 1.1, flaps: true, aim: Some(DVec3::new(1.0, 0.12, 0.0).normalize()), ..Controls::default() });
    let mut started = None;
    run(&mut w, 90.0, |w| {
        assert!(alive(w, me), "lost at {:.1}", on_ship(w, me));
        if w.get(me).unwrap().flies() {
            started.get_or_insert(w.time());
        }
    });
    assert!(started.is_some_and(|t| t > 25.0) && w.get(me).unwrap().position.y > 100.0, "started at {started:?}, at {:.0}", w.get(me).unwrap().position);
}

/// Steers like a human who holds the ball of the lamp in the middle and the nose toward the line, with full power on the deck as long as no wire holds.
fn follow_the_lamp(w: &World, id: UnitId, high: f64) -> Controls {
    let (u, area) = (w.get(id).unwrap(), Deck::of(w.find("carrier").unwrap()).unwrap().area().unwrap());
    let (state, craft) = (u.flight().unwrap(), u.kind.aircraft.as_ref().unwrap());
    let offset = area.begin + area.ahead * area.aim - (state.position - DVec3::Y * (craft.spec.center.y + high));
    if offset.dot(area.ahead) < -150.0 {
        return Controls { aim: Some((area.ahead + DVec3::Y * 0.1).normalize()), lever: 1.1, flaps: true, gear: true, ..Controls::default() };
    }
    let (way, right) = (offset.dot(area.ahead).max(30.0), offset.dot(area.ahead.cross(DVec3::Y)));
    // Past the place the slope stays as it is.
    let slope = if way > 30.0 { -offset.y / way - area.slope } else { 0.0 };
    let over = u.velocity - w.find("carrier").unwrap().velocity;
    let share = over.with_y(0.0).length() / u.velocity.with_y(0.0).length();
    let aim = area.ahead + area.ahead.cross(DVec3::Y) * (right / way * 3.0).clamp(-0.2, 0.2) - DVec3::Y * (area.slope + (slope * 4.0).clamp(-0.05, 0.05)) * share;
    let wanted = 1.02 * craft.approach_speed(state.mass(craft));
    let lever = if state.on_wheels { if state.wire.is_some() || state.tied.is_some() { 0.0 } else { 1.1 } } else { (0.45 + (wanted - u.velocity.length()) * 0.08).clamp(0.0, 1.0) };
    Controls { aim: Some(aim.normalize()), lever, flaps: true, gear: true, ..Controls::default() }
}

#[test]
fn a_human_who_follows_the_lamp_catches_a_wire() {
    // The second one comes in too high by some metres, touches down behind the wires and takes off again.
    for (high, caught) in [(0.0, true), (3.5, false)] {
        let mut w = fleet("std:carrier", STRAIGHT, "[units.player]\nunit = 'std:interceptor'\nside = 'blue'\nstart = { at = [-5500, -650], altitude = '330m', heading = '85deg', speed = '100m/s' }\n", 1);
        let me = id(&w, "player");
        let (mut held, mut touched, mut hook) = (false, false, 0.0f64);
        run(&mut w, 45.0, |w| {
            assert!(alive(w, me), "lost at {:.1}", on_ship(w, me));
            let (controls, place) = (follow_the_lamp(w, me, high), on_ship(w, me));
            w.step(&[Command { unit: me, order: Order::Fly(controls) }]);
            let s = w.get(me).unwrap_or_else(|| panic!("{high} m too high: lost at {place:.1}")).flight().unwrap();
            held |= s.tied.is_some();
            touched |= s.on_wheels;
            hook = hook.max(s.hook);
        });
        assert_eq!((held, touched, hook), (caught, true, 1.0), "{high} m too high: at {:.0}", on_ship(&w, me));
        assert_eq!(w.get(me).unwrap().flies(), !caught);
    }
}

#[test]
fn a_start_on_the_approach_stays_near_the_slope_while_the_stick_is_in_its_middle() {
    for ship in ["std:carrier", "std:red_carrier"] {
        let mut w = fleet(ship, STRAIGHT, &fighter("player", "{ approach = { to = 'carrier', distance = '4km' } }", ""), 1);
        let me = id(&w, "player");
        let s = w.get(me).unwrap().flight().unwrap();
        assert_eq!((s.gear, s.flaps, s.hook), (1.0, 1.0, 1.0));
        // The stick in its middle and the lever where it is.
        let controls = Controls { pitch: Some(0.0), roll: Some(0.0), ..w.get(me).unwrap().controls.clone() };
        w.step(&[Command { unit: me, order: Order::Fly(controls) }]);
        let area = |w: &World| Deck::of(w.find("carrier").unwrap()).unwrap().area().unwrap();
        run(&mut w, 45.0, |w| {
            let (u, area) = (w.get(me).unwrap(), area(w));
            let offset = area.begin + area.ahead * area.aim - (u.position - DVec3::Y * u.kind.aircraft.as_ref().unwrap().spec.center.y);
            let way = offset.dot(area.ahead);
            let (high, aside) = (-offset.y - way * area.slope, offset.dot(area.ahead.cross(DVec3::Y)));
            assert!(high.abs() < 20.0 && aside.abs() < 20.0, "{ship}: {way:.0} m before the place it is {high:.1} m too high and {aside:.1} m beside the line");
        });
    }
}

#[test]
fn an_aircraft_on_the_approach_goes_straight_down_to_the_deck() {
    // Seconds between the start and the order to land.
    for (ship, delay) in [("std:carrier", 0.1), ("std:carrier", 2.0), ("std:red_carrier", 1.0)] {
        let mut w = fleet(ship, STRAIGHT, &fighter("player", "{ approach = { to = 'carrier', distance = '4km' } }", ""), 1);
        let me = id(&w, "player");
        let controls = Controls { pitch: Some(0.0), roll: Some(0.0), ..w.get(me).unwrap().controls.clone() };
        w.step(&[Command { unit: me, order: Order::Fly(controls) }]);
        run(&mut w, delay, |_| {});
        w.step(&[Command { unit: me, order: Order::Land(None) }]);
        run(&mut w, 110.0, |w| {
            let u = w.get(me).unwrap();
            assert!(alive(w, me) && u.controls.gear, "{ship}: at {:.0}, {:?}", on_ship(w, me), u.approach());
            assert!(u.flight().unwrap().tied.is_some() || u.forward().x > 0.9, "{ship}: it turns away at {:.0}", on_ship(w, me));
        });
        assert!(is_held(&w, me), "{ship}: at {:.0}, {:?}", on_ship(&w, me), w.get(me).unwrap().approach());
    }
}

#[test]
fn a_restart_brings_a_unit_back_to_its_start_with_the_player() {
    let restart = "[triggers.again]\nwhen = { any = [{ on_deck = { unit = 'player', ship = 'carrier' } }, { destroyed = ['player'] }] }\ndelay = '3s'\nrepeat = true\ndo = [{ restart = ['player'] }]\n";
    let mut w = fleet("std:carrier", STRAIGHT, &[fighter("player", "{ approach = { to = 'carrier', distance = '4km' } }", ""), restart.into()].concat(), 1);
    // A landing, a crash into the sea and another landing.
    for lands in [true, false, true] {
        let before = w.player();
        assert!(on_ship(&w, before).z > 3500.0 && w.get(before).unwrap().manned);
        let order = if lands { Order::Land(None) } else { Order::Fly(Controls { aim: Some(DVec3::new(1.0, -0.5, 0.0).normalize()), ..Controls::default() }) };
        w.step(&[Command { unit: before, order }]);
        let events: Vec<_> = (0..500).flat_map(|_| if w.player() == before { run(&mut w, 1.0, |_| {}) } else { vec![] }).collect();
        assert_ne!(w.player(), before, "nothing has begun again, with lands = {lands}");
        assert!(events.iter().any(|(_, e)| matches!(e, Event::Boarded(id) if *id == w.player())), "the hands of the player learn of it");
        assert!(w.get(before).is_none() && w.units().iter().filter(|u| u.name == "player").count() == 1, "the old one has gone");
    }
}

#[test]
fn an_idle_aircraft_is_towed_off_the_landing_area_and_a_second_one_lands() {
    let jets: String = (0..3).map(|i| fighter(&format!("jet_{i}"), &format!("{{ at = [{}, 6000], altitude = '{}m', heading = '0deg', speed = '180m/s' }}", -14000 + 3000 * i, 900 + 200 * i), "land = 'carrier'")).collect();
    let mut w = fleet("std:carrier", STRAIGHT, &jets, 1);
    let all = [0, 1, 2].map(|i| id(&w, &format!("jet_{i}")));
    run(&mut w, 1100.0, |w| assert!(all.iter().all(|j| alive(w, *j)), "lost after {:.0} s: {:?}", w.time(), all.map(|j| w.get(j).map(|u| u.position))));
    let ship = w.find("carrier").unwrap();
    let parking = |name: &str| ship.kind.model.as_ref().unwrap().mounts[name].at;
    for jet in all {
        assert!(is_held(&w, jet), "{:?}", w.get(jet).unwrap().approach());
        let nose = on_ship(&w, jet) + ship.attitude.inverse() * w.get(jet).unwrap().forward() * 11.35;
        assert!((1..=19).any(|i| (parking(&format!("park_{i}")) - nose).with_y(0.0).length() < 1.0), "nose at {nose:.1}");
    }
}

#[test]
fn a_missed_deck_leads_to_another_approach() {
    let mut w = fleet("std:carrier", STRAIGHT, &[fighter("jet", "{ at = [-16000, 1000], altitude = '700m', heading = '90deg', speed = '160m/s' }", "land = 'carrier'"), fighter("late", "{ deck = { ship = 'carrier', place = 'catapult_3' } }", "")].concat(), 1);
    let (jet, late) = (id(&w, "jet"), id(&w, "late"));
    run(&mut w, 400.0, |w| assert!(alive(w, jet)));
    assert!(w.get(jet).unwrap().flies() && is_held(&w, late), "an aircraft on the landing area keeps the others away");
    // The one in the way starts, and the other one comes down.
    w.step(&[Command { unit: late, order: Order::Fly(Controls { lever: 1.1, flaps: true, aim: Some(DVec3::new(1.0, 0.12, 0.0).normalize()), ..Controls::default() }) }]);
    run(&mut w, 500.0, |w| assert!(alive(w, jet)));
    assert!(w.get(jet).unwrap().lashed().is_some(), "{:?}", w.get(jet).unwrap().approach());
}

#[test]
fn an_aircraft_without_a_hook_finds_no_deck() {
    let mut w = fleet("std:carrier", STRAIGHT, "[units.player]\nunit = 'std:drone'\nside = 'blue'\nstart = { at = [-4000, 0], altitude = '600m', speed = '60m/s' }\n", 1);
    let me = id(&w, "player");
    w.step(&[Command { unit: me, order: Order::Land(None) }]);
    assert!(w.events().iter().any(|e| matches!(e, Event::Refused { reason: Refusal::NoRunway, .. })));
}
