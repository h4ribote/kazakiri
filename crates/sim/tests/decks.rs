//! Helicopters on the decks of ships under way: starts, landings by hand and by the automatic pilot, and the edges and the island.

mod support;

use kazakiri_data::problem::Problem;
use kazakiri_data::unit::Component;
use kazakiri_data::{Id, Mission};
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::rotor::{Steer, Wish};
use kazakiri_sim::{Command, Controls, Event, Order, UnitId, World};
use support::*;

/// A carrier that sails to the east at 28 kt, or turns after a while.
fn fleet(route: &str, more: &str) -> World {
    let text = format!(
        "[units.carrier]\nunit = 'std:carrier'\nside = 'blue'\nstart = {{ at = [0, 0], heading = '90deg', speed = '28kt' }}\norders = {{ route = 'way' }}\n[routes.way]\npoints = {route}\nspeed = '28kt'\n{more}"
    );
    let mut library = library();
    let sea = "name = 'Sea'\nsize = '200km'";
    add_map(&mut library, "test:wide", sea);
    try_world(library, "test:wide", &text, 1).unwrap()
}

const STRAIGHT: &str = "[[60000, 0]]";
const TURNING: &str = "[[2500, 0], [2500, -9000], [-9000, -9000]]";

fn helicopter(name: &str, kind: &str, start: &str, orders: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = 'blue'\nstart = {start}\norders = {{ {orders} }}\n")
}

/// Place of a unit in the model of the carrier.
fn on_ship(w: &World, id: UnitId) -> DVec3 {
    let (ship, u) = (w.find("carrier").unwrap(), w.get(id).unwrap());
    ship.attitude.inverse() * (u.position - ship.position) + ship.kind.center
}

fn mount(w: &World, name: &str) -> DVec3 {
    w.find("carrier").unwrap().kind.model.as_ref().unwrap().mounts[name].at
}

fn alive(w: &World, id: UnitId) -> bool {
    w.get(id).is_some_and(|u| u.alive() && u.crash().is_none())
}

#[test]
fn a_tied_helicopter_stays_on_its_place_while_the_ship_turns() {
    let mut w = fleet(TURNING, &helicopter("bird", "std:helicopter", "{ deck = { ship = 'carrier', place = 'pad_2' } }", ""));
    let bird = id(&w, "bird");
    let (at, heading) = (on_ship(&w, bird), w.find("carrier").unwrap().forward());
    assert!((at - mount(&w, "pad_2")).with_y(0.0).length() < 1e-6 && w.get(bird).unwrap().grounded());
    let mut farthest = 0.0f64;
    run(&mut w, 600.0, |w| farthest = farthest.max(on_ship(w, bird).distance(at)));
    let (ship, u) = (w.find("carrier").unwrap(), w.get(bird).unwrap());
    assert!(ship.forward().dot(heading) < 0.2 && ship.position.length() > 6000.0, "the ship has turned and gone far");
    // Ships move after what stands on them, which is the way of one step.
    assert!(farthest < 0.25, "it has moved by {farthest:.2} m on the deck");
    assert!((u.velocity - ship.velocity).length() < 3.0 && u.input("rotor_speed") == Some(0.0));
}

#[test]
fn an_automatic_helicopter_lands_on_a_ship_under_way_and_starts_again() {
    for (kind, route) in [("std:helicopter", STRAIGHT), ("std:helicopter", TURNING), ("std:red_helicopter", TURNING)] {
        for start in ["[-6000, 3000]", "[7000, -2500]", "[1000, 5000]"] {
            let mut w = fleet(route, &helicopter("bird", kind, &format!("{{ at = {start}, altitude = '100m' }}"), "land = 'carrier'"));
            let bird = id(&w, "bird");
            let mut down = None;
            run(&mut w, 420.0, |w| {
                assert!(alive(w, bird), "{kind} from {start} is lost after {:.0} s at {:.1}", w.time(), w.get(bird).map_or(DVec3::NAN, |_| on_ship(w, bird)));
                if w.get(bird).unwrap().grounded() {
                    down.get_or_insert(w.time());
                }
            });
            let place = on_ship(&w, bird);
            assert!(down.is_some(), "{kind} from {start} is still at {place:.0}");
            assert!((place - mount(&w, "pad_1")).with_y(0.0).length() < 3.5, "{kind} from {start} stands at {place:.1}");
            assert_eq!(w.get(bird).unwrap().input("rotor_speed"), Some(0.0));
        }
    }
}

#[test]
fn helicopters_share_the_places_and_orders_lead_away_again() {
    let birds: String = (0..3).map(|i| helicopter(&format!("bird_{i}"), "std:helicopter", &format!("{{ at = [{}, 3000], altitude = '{}m' }}", -5000 + 800 * i, 100 + 40 * i), "land = 'carrier'")).collect();
    let triggers = "[routes.out]\npoints = [[9000, 9000]]\nspeed = '60m/s'\n[triggers.down]\nwhen = { on_deck = { unit = 'bird_0', ship = 'carrier' } }\ndelay = '60s'\ndo = [{ order = { unit = 'bird_0', orders = { route = 'out' } } }]\n[triggers.ashore]\nwhen = { landed = { unit = 'bird_1' } }\ndo = [{ message = { text = 'ashore' } }]\n";
    let mut w = fleet(STRAIGHT, &[birds, triggers.into()].concat());
    let all = [0, 1, 2].map(|i| id(&w, &format!("bird_{i}")));
    let mut left = None;
    let mut before = [DVec3::NAN; 3];
    let events = run(&mut w, 480.0, |w| {
        assert!(all.iter().all(|b| alive(w, *b)), "lost after {:.0} s, one of {before:.1?}", w.time());
        before = all.map(|b| on_ship(w, b));
        let u = w.get(all[0]).unwrap();
        if w.time() > 100.0 && u.flies() && w.mission().objectives.is_empty() {
            left.get_or_insert(w.time());
        }
    });
    let places: Vec<DVec3> = all[1..].iter().map(|b| on_ship(&w, *b)).collect();
    assert!(places[0].distance(places[1]) > 15.0 && all[1..].iter().all(|b| w.get(*b).unwrap().grounded()), "{places:?}");
    assert!(left.is_some() && w.get(all[0]).unwrap().position.distance(w.find("carrier").unwrap().position) > 1500.0, "the first one has gone");
    assert!(!events.iter().any(|(_, e)| matches!(e, Event::Message { .. })), "a deck is not the ground");
}

/// Holds a wish for a time like a human.
fn hold(w: &mut World, id: UnitId, seconds: f64, wish: Wish) {
    w.step(&[Command { unit: id, order: Order::Fly(Controls { wish, ..Controls::default() }) }]);
    run(w, seconds, |_| {});
}

#[test]
fn a_human_lifts_off_hovers_over_the_deck_and_lands() {
    let mut w = fleet(STRAIGHT, &helicopter("player", "std:helicopter", "{ deck = { ship = 'carrier', place = 'pad_1' } }", ""));
    let me = id(&w, "player");
    let start = on_ship(&w, me);
    hold(&mut w, me, 9.0, Wish { climb: 0.6, ..Wish::HOVER });
    let up = on_ship(&w, me);
    assert!(w.get(me).unwrap().flies() && up.y > start.y + 8.0, "at {up:.1}");
    // Without a key it stays over its place, although the ship moves on.
    hold(&mut w, me, 40.0, Wish::HOVER);
    let still = on_ship(&w, me);
    assert!((still - up).with_y(0.0).length() < 6.0, "from {up:.1} to {still:.1}");
    hold(&mut w, me, 40.0, Wish { climb: -0.6, ..Wish::HOVER });
    let u = w.get(me).unwrap();
    assert!(u.grounded() && u.crash().is_none() && (on_ship(&w, me).y - start.y).abs() < 0.3, "at {:.1}", on_ship(&w, me));
    // Far from the ship the assistance holds the place over the water.
    hold(&mut w, me, 12.0, Wish { climb: 1.0, ..Wish::HOVER });
    hold(&mut w, me, 20.0, Wish { steer: Steer::Speed { ahead: 0.6, aside: 0.0 }, ..Wish::HOVER });
    hold(&mut w, me, 25.0, Wish::HOVER);
    assert!(w.get(me).unwrap().velocity.length() < 0.5, "{:.1}", w.get(me).unwrap().velocity);
}

#[test]
fn the_island_and_the_hull_break_a_helicopter() {
    let ship = "[units.carrier]\nunit = 'std:carrier'\nside = 'blue'\nstart = { at = [0, 0], heading = '0deg' }\n";
    // The bow points to the north. The first two fly to the right into the island and into the side, and the third one passes above the mast.
    for (at, altitude, lost) in [([-45.0, -30.0], 32, true), ([-95.0, 0.0], 9, true), ([-45.0, -18.0], 75, false)] {
        let mut w = world(&[ship.into(), helicopter("player", "std:helicopter", &format!("{{ at = {at:?}, altitude = '{altitude}m' }}"), "")].concat());
        let me = id(&w, "player");
        w.step(&[Command { unit: me, order: Order::Fly(Controls { wish: Wish { steer: Steer::Speed { ahead: 0.0, aside: 0.6 }, ..Wish::HOVER }, ..Controls::default() }) }]);
        let events = run(&mut w, 25.0, |_| {});
        assert_eq!(events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit, .. } if *unit == me)), lost, "from {at:?} at {altitude} m");
    }
}

#[test]
fn the_landing_key_prefers_a_ship_near_by() {
    let far = helicopter("player", "std:helicopter", "{ at = [-900, 600], altitude = '80m' }", "");
    let mut w = fleet(STRAIGHT, &far);
    let me = id(&w, "player");
    w.step(&[Command { unit: me, order: Order::Land(None) }]);
    run(&mut w, 200.0, |w| assert!(alive(w, me)));
    assert!(w.get(me).unwrap().grounded() && w.get(me).unwrap().manned && on_ship(&w, me).y > 18.0, "at {:.0}", on_ship(&w, me));

    // Over the open sea and too far from the ship there is nothing to land on.
    let mut w = fleet(STRAIGHT, &far.replace("[-900, 600]", "[-9000, 600]"));
    let me = id(&w, "player");
    w.step(&[Command { unit: me, order: Order::Land(None) }]);
    assert!(w.events().iter().any(|e| matches!(e, Event::Refused { reason: Refusal::NoGround, .. })));
}

/// Holds a ship beside the carrier, at a way to the right and to the stern from its middle.
fn escort(w: &mut World, ship: UnitId, [right, aft]: [f64; 2]) {
    let carrier = w.find("carrier").unwrap();
    let (at, velocity, attitude) = (carrier.position + carrier.attitude * DVec3::new(right, 0.0, aft).with_y(0.0), carrier.velocity, carrier.attitude);
    let height = w.get(ship).unwrap().position.y;
    put(w, ship, at.with_y(height), velocity);
    w.get_mut(ship).unwrap().attitude = attitude;
}

const ESCORT: &str = "[units.escort]\nunit = 'std:corvette'\nside = 'blue'\nstart = { at = [0, -4000], heading = '90deg', speed = '28kt' }\n";

#[test]
fn a_ship_with_a_deck_beside_the_carrier_takes_nothing_from_it() {
    // At both ends of the carrier the middle of the other ship is nearer than that of the own one.
    let names = ["bird", "last", "jet", "first"];
    let parked = |name: &str, kind: &str, place: &str| helicopter(name, kind, &format!("{{ deck = {{ ship = 'carrier', place = '{place}' }} }}"), "");
    let crew = [parked("bird", "std:helicopter", "pad_1"), parked("last", "std:helicopter", "pad_3"), parked("jet", "std:interceptor", "park_7"), parked("first", "std:interceptor", "park_1")].concat();
    for side in [70.0, -70.0, 100.0] {
        let mut w = fleet(STRAIGHT, &(crew.clone() + ESCORT));
        let ship = id(&w, "escort");
        let all = names.map(|n| (n, id(&w, n), on_ship(&w, id(&w, n))));
        let middle = w.find("carrier").unwrap().kind.center;
        for (beside, _, place) in &all {
            run(&mut w, 4.0, |w| escort(w, ship, [side, place.z - middle.z]));
            for (name, unit, before) in &all {
                let stands = w.get(*unit).is_some_and(|u| u.alive() && u.lashed().is_some()) && on_ship(&w, *unit).distance(*before) < 0.3;
                assert!(stands, "{name} is lost while the escort sails {side} m beside {beside}");
            }
        }
    }
}

#[test]
fn a_jet_lands_and_a_helicopter_hovers_beside_another_deck() {
    // A corvette sails close beside the landing area.
    for beside in [[-90.0, -60.0], [-90.0, 120.0], [-120.0, 100.0]] {
        let mut w = fleet(STRAIGHT, &(helicopter("jet", "std:interceptor", "{ approach = { to = 'carrier', distance = '4km' } }", "land = 'carrier'") + ESCORT));
        let (jet, ship) = (id(&w, "jet"), id(&w, "escort"));
        run(&mut w, 120.0, |w| {
            escort(w, ship, beside);
            assert!(alive(w, jet), "lost beside {beside:?} after {:.0} s", w.time());
        });
        assert!(w.get(jet).unwrap().lashed().is_some_and(|l| l.ship == id(&w, "carrier")), "beside {beside:?}");
    }
    // A helicopter over the end of the carrier counts its height from there, and lands there by itself as well as by hand.
    for lands in [false, true] {
        let mut w = fleet(STRAIGHT, &(helicopter("player", "std:helicopter", "{ deck = { ship = 'carrier', place = 'pad_3' } }", "") + ESCORT));
        let (me, ship) = (id(&w, "player"), id(&w, "escort"));
        let start = on_ship(&w, me);
        let beside = [80.0, start.z - w.find("carrier").unwrap().kind.center.z];
        let fly = |w: &mut World, seconds: f64, wish: Wish| {
            w.step(&[Command { unit: me, order: Order::Fly(Controls { wish, ..Controls::default() }) }]);
            run(w, seconds, |w| escort(w, ship, beside));
        };
        fly(&mut w, 9.0, Wish { climb: 0.6, ..Wish::HOVER });
        assert!(w.get(me).is_some_and(|u| u.alive() && u.flies()), "it is lost over its own deck");
        fly(&mut w, 20.0, Wish::HOVER);
        if lands {
            w.step(&[Command { unit: me, order: Order::Land(None) }]);
        } else {
            w.step(&[Command { unit: me, order: Order::Fly(Controls { wish: Wish { climb: -0.6, ..Wish::HOVER }, ..Controls::default() }) }]);
        }
        run(&mut w, 120.0, |w| escort(w, ship, beside));
        let u = w.get(me).unwrap();
        assert!(alive(&w, me) && u.lashed().is_some_and(|l| l.ship == id(&w, "carrier")), "by itself {lands}: at {:.1}", on_ship(&w, me));
    }
}

#[test]
fn a_ship_that_sinks_lets_go_of_what_stands_on_it() {
    let mut w = fleet(STRAIGHT, &(helicopter("bird", "std:helicopter", "{ deck = { ship = 'carrier', place = 'pad_1' } }", "") + &helicopter("jet", "std:interceptor", "{ deck = { ship = 'carrier', place = 'park_7' } }", "") + ESCORT));
    let (carrier, ship) = (id(&w, "carrier"), id(&w, "escort"));
    run(&mut w, 2.0, |w| escort(w, ship, [80.0, 0.0]));
    w.get_mut(carrier).unwrap().destroyed = Some(w.time());
    run(&mut w, 1.0, |_| {});
    for name in ["bird", "jet"] {
        assert!(w.find(name).is_none_or(|u| u.lashed().is_none()), "{name}");
    }
}

#[test]
fn a_ship_without_a_working_deck_takes_nobody() {
    let mut w = fleet(STRAIGHT, &helicopter("bird", "std:helicopter", "{ at = [-3000, 500], altitude = '80m' }", "land = 'carrier'"));
    let (ship, bird) = (id(&w, "carrier"), id(&w, "bird"));
    let deck = w.get(ship).unwrap().kind.equipment.iter().position(|e| matches!(e.spec, Component::Deck(_))).unwrap();
    w.get_mut(ship).unwrap().equipment[deck].working = false;
    run(&mut w, 240.0, |w| assert!(alive(w, bird)));
    let u = w.get(bird).unwrap();
    let off = (u.position - w.get(ship).unwrap().position).with_y(0.0).length();
    assert!(u.flies() && (100.0..260.0).contains(&off), "it waits beside the ship, {off:.0} m from its middle");
    // As soon as the deck works again, it lands.
    w.get_mut(ship).unwrap().equipment[deck].working = true;
    run(&mut w, 120.0, |_| {});
    assert!(w.get(bird).unwrap().grounded());
}

#[test]
fn starts_and_landings_that_cannot_work_are_mistakes() {
    let ship = "[units.carrier]\nunit = 'std:carrier'\nside = 'blue'\nstart = { at = [0, 0] }\n[units.boat]\nunit = 'std:missile_boat'\nside = 'blue'\nstart = { at = [2000, 0] }\n[units.foe]\nunit = 'std:red_carrier'\nside = 'red'\nstart = { at = [9000, 0] }\n";
    let stands = |ship: &str, place: &str| helicopter("bird", "std:helicopter", &format!("{{ deck = {{ ship = '{ship}', place = '{place}' }} }}"), "");
    let cases = [
        (stands("carrier", "pad_1"), ""),
        (stands("carrier", "pad_51"), "units.bird.start.deck.place: the deck of \"carrier\" has no place \"pad_51\""),
        (stands("boat", "pad_1"), "units.bird.start.deck.ship: \"boat\" has no component of the type \"deck\""),
        (stands("foe", "pad_1"), "units.bird.start.deck.ship: \"foe\" belongs to the other side \"red\""),
        (stands("carier", "pad_1"), "units.bird.start.deck.ship: the mission has no unit \"carier\""),
        (stands("carrier", "park_15").replace("std:helicopter", "std:interceptor"), ""),
        (stands("carrier", "catapult_2").replace("std:helicopter", "std:interceptor"), ""),
        (stands("carrier", "catapult_2"), "units.bird.start.deck.place: the deck of \"carrier\" has no place \"catapult_2\" for this unit"),
        (stands("carrier", "pad_1").replace("std:helicopter", "std:tank"), "units.bird.start.deck.ship: \"bird\" is no aircraft"),
        ([stands("carrier", "pad_1"), stands("carrier", "pad_1").replace("bird", "other")].concat(), "units.other.start.deck.place: the unit \"bird\" already starts there"),
        (helicopter("bird", "std:helicopter", "{ at = [0, 900], altitude = '90m' }", "land = 'boat'"), "units.bird.orders.land: \"boat\" has no component of the type \"deck\""),
        (helicopter("bird", "std:interceptor", "{ at = [0, 900], altitude = '900m', speed = '200m/s' }", "land = 'carrier'"), ""),
        (helicopter("bird", "std:drone", "{ at = [0, 900], altitude = '900m', speed = '50m/s' }", "land = 'carrier'"), "units.bird.orders.land: \"bird\" has no \"hook\""),
    ];
    // All missions are checked together, because a check goes through the whole library.
    let mut library = library();
    let name = |i: usize| Id::from(format!("test:case_{i}").as_str());
    for (i, (text, _)) in cases.iter().enumerate() {
        library.missions.insert(name(i), kazakiri_testing::entry::<Mission>(&mission_text("test:sea", &[ship, text].concat())));
    }
    let problems = library.check();
    for (i, (_, expected)) in cases.iter().enumerate() {
        // The player of these missions is only a post far away.
        let concerns = |p: &&Problem| p.definition.as_ref().is_some_and(|d| d.1 == name(i)) && !p.item.to_string().contains("player");
        let found: Vec<String> = problems.iter().filter(concerns).map(|p| format!("{}: {}", p.item, p.message)).collect();
        assert!(if expected.is_empty() { found.is_empty() } else { found.iter().any(|f| f.contains(expected)) }, "{expected}\nbut: {found:?}");
    }
}
