//! Helicopters that look for submarines: what they drop, the sonar that they let down, and the deck of the corvette.

mod support;

use kazakiri_data::Library;
use kazakiri_data::unit::{Class, Component, Motion};
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::rotor::{Steer, Wish};
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Controls, Event, Order, Unit, UnitId, World};
use std::sync::Arc;
use support::*;

const KINDS: [&str; 2] = ["std:helicopter_sea", "std:red_helicopter_sea"];
const FIELD: &str = "name = 'Field'\nsize = '30km'\nlayers.field = { type = 'plateau', at = [0, 0], radius = '10km', height = '20m', blend = '500m' }";

/// Open water with a depth of 200 m and a layer, or a mission on another map.
fn sea(layer: f64, text: &str) -> World {
    let mut library = library();
    add_map(&mut library, "test:map", "name = 'Sea'\nsize = '80km'\ndepth = '200m'");
    let environment = if layer > 0.0 { format!("[environment]\nlayer = '{layer}m'\n") } else { String::new() };
    try_world(library, "test:map", &(environment + text), 1).unwrap()
}

fn unit(name: &str, kind: &str, side: &str, start: &str, more: &str) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = '{side}'\nstart = {{ {start} }}\n{more}\n")
}

fn helicopter(kind: &str, height: f64) -> String {
    unit("player", kind, "blue", &format!("at = [0, 0], altitude = '{height}m'"), "")
}

/// Submarine at a depth that goes north slowly.
fn boat(at: [i32; 2], depth: f64) -> String {
    unit("boat", "std:red_submarine", "red", &format!("at = {at:?}, depth = '{depth}m', speed = '6kt'"), "orders = { route = 'way', hold_fire = true }") + "[routes.way]\npoints = [[0, -30000]]\nspeed = '6kt'\n"
}

fn order(w: &mut World, unit: UnitId, order: Order) {
    w.step(&[Command { unit, order }]);
}

/// Holds a wish for a time like a human.
fn hold(w: &mut World, unit: UnitId, seconds: f64, wish: Wish) -> Vec<(f64, Event)> {
    order(w, unit, Order::Fly(Controls { wish, ..Controls::default() }));
    run(w, seconds, |_| {})
}

fn released<'a>(w: &'a World, kind: &str) -> Vec<&'a Unit> {
    w.units().iter().filter(|u| u.alive() && u.kind.id.0 == kind).collect()
}

#[test]
fn a_torpedo_falls_on_its_parachute_and_then_finds_the_boat() {
    let mut w = sea(0.0, &(helicopter(KINDS[0], 120.0) + &boat([700, 0], 60.0)));
    let (me, prey) = (id(&w, "player"), id(&w, "boat"));
    let blue = w.side("blue").unwrap();
    let contact = w.observe(blue, prey).unwrap();
    order(&mut w, me, Order::Target(Some(contact)));
    order(&mut w, me, Order::Launch("torpedo".into()));
    let shot = released(&w, "std:light_torpedo")[0].id;
    let (mut opened, mut entry, mut deepest) = (None, 0.0f64, 0.0f64);
    let events = run(&mut w, 150.0, |w| {
        let Some(t) = w.get(shot) else { return };
        if t.input("deployed") == Some(1.0) {
            opened.get_or_insert(w.time() - t.born);
            entry = t.velocity.length();
        } else if w.time() < 20.0 && t.input("power") == Some(1.0) {
            deepest = deepest.max(-t.position.y);
        }
    });
    assert!(opened.is_some_and(|t| (0.4..2.0).contains(&t)), "the parachute opens below the helicopter after {opened:?}");
    assert!((entry - 25.0).abs() < 1.0, "it meets the water with {entry:.1} m/s");
    assert!(deepest > 5.0 && deepest < 110.0, "it goes to its target and not to the ground, {deepest:.0} m deep");
    assert!(events.iter().any(|(_, e)| matches!(e, Event::Exploded { on_water: true, .. })) && w.get(prey).is_none_or(|u| u.health < u.kind.def.health), "it hits the boat");
}

#[test]
fn ships_release_the_same_torpedo_without_a_parachute() {
    let mut w = sea(0.0, &(unit("player", "std:corvette", "blue", "at = [0, 0], heading = '0deg'", "") + &boat([1500, 0], 40.0)));
    let (me, prey) = (id(&w, "player"), id(&w, "boat"));
    let blue = w.side("blue").unwrap();
    let contact = w.observe(blue, prey).unwrap();
    order(&mut w, me, Order::Target(Some(contact)));
    run(&mut w, 10.0, |_| {});
    order(&mut w, me, Order::Launch("torpedo_r".into()));
    run(&mut w, 1.0, |w| assert!(released(w, "std:light_torpedo").iter().all(|t| !t.is_under_parachute())));
    assert!(!released(&w, "std:light_torpedo").is_empty());
}

#[test]
fn releases_have_limits_of_height_and_speed_and_need_water() {
    for kind in KINDS {
        let refused = |height: f64, speed: f64, launcher: &str| {
            let mut w = sea(0.0, &(helicopter(kind, height) + &boat([900, 0], 60.0)));
            let (me, prey) = (id(&w, "player"), id(&w, "boat"));
            w.get_mut(me).unwrap().velocity = DVec3::NEG_Z * speed;
            let blue = w.side("blue").unwrap();
            let contact = w.observe(blue, prey).unwrap();
            w.get_mut(me).unwrap().target = Some(contact);
            w.can_launch(me, part(&w, me, launcher)).err()
        };
        assert_eq!([(100.0, 40.0), (190.0, 40.0), (100.0, 70.0)].map(|(h, v)| refused(h, v, "torpedo")), [None, Some(Refusal::High), Some(Refusal::Fast)]);
        assert_eq!([(100.0, 70.0), (900.0, 40.0)].map(|(h, v)| refused(h, v, "buoy")), [None; 2], "buoys fall from any height");
    }
    let mut library = library();
    add_map(&mut library, "test:field", FIELD);
    let w = try_world(library, "test:field", &helicopter(KINDS[0], 80.0), 1).unwrap();
    let me = id(&w, "player");
    assert_eq!(["torpedo", "buoy"].map(|l| w.can_launch(me, part(&w, me, l))), [Err(Refusal::NoWater); 2]);
}

/// Drops a buoy at a place, as if the helicopter had flown there, and brings the helicopter back.
fn drop_at(w: &mut World, me: UnitId, at: [f64; 2]) {
    let state = |w: &World| (w.get(me).unwrap().position, w.get(me).unwrap().velocity);
    let (home, still) = state(w);
    put_helicopter(w, me, DVec3::new(at[0], 60.0, at[1]));
    order(w, me, Order::Launch("buoy".into()));
    run(w, 3.0, |_| {});
    put_helicopter(w, me, home);
    w.get_mut(me).unwrap().velocity = still;
}

fn put_helicopter(w: &mut World, me: UnitId, at: DVec3) {
    let unit = w.get_mut(me).unwrap();
    unit.position = at;
    if let MotionState::Helicopter(state) = &mut unit.motion {
        state.position = at;
    }
}

#[test]
fn buoys_float_listen_and_together_tell_the_place() {
    let objectives = "[objectives.hear]\ntext = 'Hear it'\n[triggers.heard]\nwhen = { heard = { unit = 'boat', by = 'player' } }\ndo = [{ complete = 'hear' }]\n";
    let mut w = sea(0.0, &(helicopter(KINDS[0], 60.0) + &boat([1500, 0], 20.0) + objectives));
    let (me, prey) = (id(&w, "player"), id(&w, "boat"));
    drop_at(&mut w, me, [0.0, 0.0]);
    let first = released(&w, "std:sonobuoy")[0].id;
    let events = run(&mut w, 60.0, |_| {});
    let buoy = w.get(first).unwrap();
    assert!(buoy.position.y == 0.0 && buoy.velocity == DVec3::ZERO && buoy.listens(part(&w, first, "sonar")));
    assert_eq!((buoy.input("power"), buoy.input("deployed")), (Some(1.0), Some(0.0)));
    assert!(w.charted(me).next().is_none() && !w.is_near_mines(me, 5000.0), "it is no mine");
    assert!(events.iter().any(|(_, e)| matches!(e, Event::Ended { success: true })), "what the buoy hears counts for the helicopter");
    // One buoy tells a direction, which reaches the helicopter over the datalink.
    let sounds = |w: &World| w.sounds(me).iter().map(|s| s.direction).collect::<Vec<_>>();
    assert!(sounds(&w).len() == 1 && sounds(&w)[0].x > 0.98 && !w.sounds(me)[0].is_fixed(), "{:?}", sounds(&w));
    // A second one across gives the place.
    drop_at(&mut w, me, [1500.0, 1200.0]);
    let mut found = None;
    run(&mut w, 90.0, |w| {
        if let Some(s) = w.sounds(me).iter().find(|s| s.is_fixed()) {
            let at = w.get(prey).unwrap().position;
            let plot = s.plot(w.time()).at;
            found = Some(DVec3::new(plot.x, 0.0, plot.y).distance(at.with_y(0.0)));
        }
    });
    assert!(found.is_some_and(|miss| miss < 250.0), "the place is known within {found:?} m");
    assert!(w.known(me).iter().any(|c| c.class == Class::Submarine && c.hostile), "it is a contact, at which a torpedo can be released");
}

#[test]
fn buoys_sink_after_their_time_and_break_on_land() {
    let mut w = sea(0.0, &helicopter(KINDS[0], 60.0));
    let me = id(&w, "player");
    drop_at(&mut w, me, [0.0, 0.0]);
    let buoy = released(&w, "std:sonobuoy")[0].id;
    let Motion::Buoy(spec) = &w.get(buoy).unwrap().kind.def.motion else { panic!() };
    let lifetime = *spec.lifetime.unwrap();
    w.get_mut(buoy).unwrap().born = w.time() - lifetime + 5.0;
    run(&mut w, 3.0, |_| {});
    assert!(w.get(buoy).is_some());
    let events = run(&mut w, 4.0, |_| {});
    assert!(w.get(buoy).is_none() && !events.iter().any(|(_, e)| matches!(e, Event::Exploded { .. })), "it goes without an explosion");

    let mut library = library();
    add_map(&mut library, "test:field", FIELD);
    let mut w = try_world(library, "test:field", &helicopter(KINDS[0], 80.0), 1).unwrap();
    let blue = w.side("blue");
    let buoy = w.insert(&"std:sonobuoy".into(), blue, DVec3::new(0.0, 60.0, 0.0), DVec3::ZERO).unwrap();
    run(&mut w, 2.0, |_| {});
    assert!(w.get(buoy).is_some());
    run(&mut w, 8.0, |_| {});
    assert!(w.get(buoy).is_none(), "the land breaks it");
}

#[test]
fn a_side_is_beaten_although_its_buoys_still_float() {
    let triggers = "[objectives.win]\ntext = 'Win'\n[triggers.won]\nwhen = { side_destroyed = 'red' }\ndo = [{ complete = 'win' }]\n";
    let mut w = sea(0.0, &(unit("player", "std:corvette", "blue", "at = [9000, 0]", "") + &unit("bird", KINDS[1], "red", "at = [0, 0], altitude = '60m'", "") + triggers));
    let bird = id(&w, "bird");
    order(&mut w, bird, Order::Launch("buoy".into()));
    run(&mut w, 10.0, |_| {});
    assert_eq!(released(&w, "std:sonobuoy").len(), 1);
    w.get_mut(bird).unwrap().destroyed = Some(0.0);
    let events = run(&mut w, 5.0, |_| {});
    assert!(events.iter().any(|(_, e)| matches!(e, Event::Ended { success: true })));
}

#[test]
fn the_sonar_goes_down_in_a_low_hover_and_hears_below_the_layer() {
    for kind in KINDS {
        let mut w = sea(60.0, &(helicopter(kind, 60.0) + &boat([1100, 0], 120.0)));
        let (me, prey) = (id(&w, "player"), id(&w, "boat"));
        let sonar = part(&w, me, "sonar");
        let refusal = |w: &World| (w.can_dip(w.get(me).unwrap()).err(), w.can_ping(w.get(me).unwrap()).err());
        run(&mut w, 0.1, |_| {});
        assert_eq!(refusal(&w), (Some(Refusal::High), Some(Refusal::High)));
        // A buoy at the same place hears nothing of a boat below the layer.
        order(&mut w, me, Order::Launch("buoy".into()));
        run(&mut w, 40.0, |_| {});
        assert!(w.sounds(me).is_empty(), "{kind}: the layer hides the boat from the buoy");
        // Down to the height of a hover close to the water.
        run(&mut w, 30.0, |w| {
            let climb = ((18.0 - w.get(me).unwrap().height_over_water()) * 0.1).clamp(-0.6, 0.6);
            w.step(&[Command { unit: me, order: Order::Fly(Controls { wish: Wish { climb, ..Wish::HOVER }, ..Controls::default() }) }]);
        });
        assert_eq!(refusal(&w).0, None);
        hold(&mut w, me, 25.0, Wish::HOVER);
        assert!(w.get(me).unwrap().listens(sonar) && w.get(me).unwrap().input("sonar.out") == Some(1.0));
        run(&mut w, 30.0, |_| {});
        assert!(!w.sounds(me).is_empty(), "{kind}: the sonar hears the boat");
        order(&mut w, me, Order::Ping);
        run(&mut w, 0.5, |_| {});
        let at = w.get(prey).unwrap().position;
        let known = w.known(me).iter().find(|c| c.class == Class::Submarine).expect("the ping finds the boat");
        assert!(known.at(w.time()).distance(at) < 200.0 && known.under);
        // As soon as it flies off, the sonar comes up.
        hold(&mut w, me, 6.0, Wish { steer: Steer::Speed { ahead: 1.0, aside: 0.0 }, ..Wish::HOVER });
        assert_eq!(refusal(&w), (Some(Refusal::Fast), Some(Refusal::Fast)));
        assert!(!w.get(me).unwrap().listens(sonar));
        run(&mut w, 25.0, |_| {});
        assert_eq!(w.get(me).unwrap().input("sonar.out"), Some(0.0));
    }
}

/// Least height of the wheels above the water while a wish is held for a time.
fn lowest(w: &mut World, me: UnitId, seconds: f64, wish: Wish) -> f64 {
    order(w, me, Order::Fly(Controls { wish, ..Controls::default() }));
    let mut least = f64::MAX;
    run(w, seconds, |w| least = least.min(w.get(me).map_or(f64::MIN, Unit::height_over_water)));
    least
}

#[test]
fn a_descent_over_water_ends_in_a_low_hover() {
    let still = Steer::Speed { ahead: 0.0, aside: 0.0 };
    let ways = [still, Steer::Speed { ahead: 1.0, aside: 0.0 }, Steer::Speed { ahead: 0.0, aside: 1.0 }, Steer::Tilt { ahead: 0.0, aside: 0.0 }, Steer::Tilt { ahead: 1.0, aside: 0.0 }, Steer::Tilt { ahead: 0.4, aside: 1.0 }];
    for kind in ["std:helicopter", "std:red_helicopter", KINDS[0], KINDS[1]] {
        for (steer, height) in ways.into_iter().flat_map(|s| [60.0, 300.0].map(|h| (s, h))) {
            let mut w = sea(0.0, &helicopter(kind, height));
            let me = id(&w, "player");
            let least = lowest(&mut w, me, 60.0, Wish { steer, climb: -1.0, ..Wish::HOVER });
            let end = w.get(me).unwrap().height_over_water();
            assert!(least > 13.0 && (14.0..16.5).contains(&end), "{kind} from {height} m with {steer:?}: least {least:.1} m, at last {end:.1} m");
            if steer == still && w.get(me).unwrap().dipped().is_some() {
                assert_eq!(w.can_dip(w.get(me).unwrap()), Ok(()), "{kind}: the sonar works there");
            }
        }
        // Letting go of the key at any height ends the descent as well.
        for seconds in [2.0, 3.0, 4.0, 5.0, 6.0] {
            let mut w = sea(0.0, &helicopter(kind, 60.0));
            let me = id(&w, "player");
            lowest(&mut w, me, seconds, Wish { climb: -1.0, ..Wish::HOVER });
            let least = lowest(&mut w, me, 30.0, Wish::HOVER);
            assert!(least > 13.0, "{kind} let go after {seconds} s: {least:.1} m");
        }
    }
}

#[test]
fn a_helicopter_without_engines_still_falls_into_the_sea() {
    for kind in KINDS {
        for broken in [true, false] {
            let mut w = sea(0.0, &helicopter(kind, 60.0));
            let me = id(&w, "player");
            let MotionState::Helicopter(state) = &mut w.get_mut(me).unwrap().motion else { panic!() };
            if broken { state.broken = true } else { state.fuel = 0.0 }
            let events = run(&mut w, 60.0, |_| {});
            assert!(events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit, .. } if *unit == me)), "{kind}, broken {broken}");
        }
    }
}

/// A corvette that sails east, with a helicopter somewhere.
fn escort(kind: &str, start: &str, orders: &str) -> World {
    let ship = "[units.ship]\nunit = 'std:corvette'\nside = 'blue'\nstart = { at = [0, 0], heading = '90deg', speed = '14kt' }\norders = { route = 'way' }\n[routes.way]\npoints = [[30000, 0]]\nspeed = '14kt'\n";
    sea(0.0, &format!("{ship}[units.player]\nunit = '{kind}'\nside = 'blue'\nstart = {start}\norders = {{ {orders} }}\n"))
}

/// Place of a unit in the model of the ship.
fn on_ship(w: &World, unit: UnitId) -> DVec3 {
    let (ship, u) = (w.find("ship").unwrap(), w.get(unit).unwrap());
    ship.attitude.inverse() * (u.position - ship.position) + ship.kind.center
}

#[test]
fn a_helicopter_starts_from_the_corvette_and_comes_back() {
    for kind in ["std:helicopter_sea", "std:helicopter", "std:red_helicopter_sea"] {
        let mut w = escort(kind, "{ deck = { ship = 'ship', place = 'helipad' } }", "");
        let me = id(&w, "player");
        run(&mut w, 60.0, |_| {});
        let u = w.get(me).unwrap();
        assert!(u.grounded() && (on_ship(&w, me) - DVec3::new(0.0, on_ship(&w, me).y, 77.6)).length() < 0.3, "{kind} stands at {:.1}", on_ship(&w, me));
        if u.dipped().is_some() {
            assert_eq!((w.can_dip(u), u.input("sonar.out")), (Err(Refusal::NoWater), Some(0.0)), "the deck is no water");
        }
        hold(&mut w, me, 9.0, Wish { climb: 0.7, ..Wish::HOVER });
        hold(&mut w, me, 40.0, Wish { steer: Steer::Speed { ahead: 0.0, aside: 0.4 }, ..Wish::HOVER });
        assert!(w.get(me).unwrap().flies() && on_ship(&w, me).with_y(0.0).length() > 200.0, "{kind} has left, but is at {:.0}", on_ship(&w, me));
        // The key for the landing brings it back.
        order(&mut w, me, Order::Land(None));
        let mut down = false;
        run(&mut w, 240.0, |w| {
            assert!(w.get(me).is_some_and(Unit::alive), "{kind} is lost after {:.0} s", w.time());
            down |= w.get(me).unwrap().grounded();
        });
        assert!(down && (on_ship(&w, me) - DVec3::new(0.0, on_ship(&w, me).y, 77.6)).length() < 3.5, "{kind} stands at {:.1}", on_ship(&w, me));
    }
}

#[test]
fn a_human_comes_down_onto_the_deck_from_the_hover_over_the_water() {
    for kind in ["std:helicopter_sea", "std:helicopter", "std:red_helicopter_sea"] {
        let mut w = escort(kind, "{ deck = { ship = 'ship', place = 'helipad' } }", "");
        let me = id(&w, "player");
        let deck = on_ship(&w, me).y;
        hold(&mut w, me, 9.0, Wish { climb: 0.7, ..Wish::HOVER });
        // Beside the ship the descent ends above the height of its deck.
        hold(&mut w, me, 6.0, Wish { steer: Steer::Speed { ahead: 0.0, aside: 0.4 }, ..Wish::HOVER });
        let least = lowest(&mut w, me, 25.0, Wish { climb: -1.0, ..Wish::HOVER });
        let beside = on_ship(&w, me);
        assert!(least > 13.0 && beside.x > 12.0 && beside.y > deck + 5.0, "{kind} hovers at {beside:.1}");
        // Then it goes back over the deck by small corrections and sinks onto it.
        let mut down = false;
        run(&mut w, 60.0, |w| {
            assert!(w.get(me).is_some_and(Unit::alive), "{kind} is lost at {:.1} s", w.time());
            if w.get(me).unwrap().grounded() {
                down = true;
                return;
            }
            let at = on_ship(w, me);
            let steer = Steer::Speed { ahead: ((at.z - 77.6) * 0.004).clamp(-0.1, 0.1), aside: (at.x * -0.03).clamp(-0.4, 0.4) };
            let climb = if (at - DVec3::new(0.0, at.y, 77.6)).length() < 1.5 { -0.6 } else { 0.0 };
            w.step(&[Command { unit: me, order: Order::Fly(Controls { wish: Wish { steer, climb, ..Wish::HOVER }, ..Controls::default() }) }]);
        });
        assert!(down && (on_ship(&w, me).y - deck).abs() < 0.4, "{kind} is at {:.1}", on_ship(&w, me));
    }
}

#[test]
fn whoever_slides_off_a_deck_with_the_key_down_stays_above_the_water() {
    let mut w = escort(KINDS[0], "{ deck = { ship = 'ship', place = 'helipad' } }", "");
    let me = id(&w, "player");
    hold(&mut w, me, 8.0, Wish { climb: 0.5, ..Wish::HOVER });
    hold(&mut w, me, 5.0, Wish { steer: Steer::Speed { ahead: 0.0, aside: 0.5 }, climb: -0.3, ..Wish::HOVER });
    let least = lowest(&mut w, me, 30.0, Wish { climb: -1.0, ..Wish::HOVER });
    assert!(least > 5.0 && w.get(me).unwrap().flies(), "{least:.1} m");
}

#[test]
fn automatic_helicopters_land_on_the_corvette_from_every_side() {
    for start in ["[-4000, 1500]", "[4000, -1500]", "[0, 3000]"] {
        let mut w = escort(KINDS[0], &format!("{{ at = {start}, altitude = '100m' }}"), "land = 'ship'");
        let me = id(&w, "player");
        w.get_mut(me).unwrap().manned = false;
        run(&mut w, 300.0, |w| assert!(w.get(me).is_some_and(Unit::alive), "from {start}, lost after {:.0} s", w.time()));
        assert!(w.get(me).unwrap().grounded() && on_ship(&w, me).y > 6.0, "from {start} it is at {:.0}", on_ship(&w, me));
    }
}

#[test]
fn contradictions_are_mistakes() {
    let mistakes = |text: &str| {
        let mut library: Library = library();
        add_unit(&mut library, "test:odd", text);
        library.check().into_iter().map(|p| p.to_string()).filter(|p| p.contains("test:odd")).collect::<Vec<_>>().join("\n")
    };
    let buoy = "name = 'Buoy'\nclass = 'structure'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'buoy', depth = '0m' }\n";
    let ear = "[components.ear]\ntype = 'sonar'\nrange = '1km'\n";
    let bang = "[components.head]\ntype = 'warhead'\ndamage = 9\nradius = '9m'\nfuse = '1m'\n";
    assert_eq!(mistakes(&(buoy.to_string() + ear)), "");
    let expect = |text: String, part: &str| {
        let found = mistakes(&text);
        assert!(found.contains(part), "{part}\nbut: {found}");
    };
    expect(buoy.to_string() + bang, "a buoy with a warhead is a mine; give it the class \"mine\"");
    expect(buoy.replace("structure", "mine"), "a mine without a warhead does no harm");
    let dips = "dipped = { depth = '50m', below = '20m', slower = '2m/s' }\n";
    expect(buoy.to_string() + ear + "setup = '9s'\n" + dips, "only units with the motion \"helicopter\" let a sonar hang into the water");
    expect(buoy.to_string() + "[components.tube]\ntype = 'launcher'\nunit = 'std:sonobuoy'\ncount = 2\nbelow = '50m'\n", "\"below\" limits the releases of aircraft and helicopters");
    let helicopter = |sonar: &str| {
        let mut library: Library = library();
        let mut odd = library.units[&KINDS[0].into()].clone();
        let sonar = kazakiri_testing::entry::<Component>(&format!("type = 'sonar'\nrange = '1km'\n{sonar}")).value;
        Arc::make_mut(&mut odd.value).components.insert("sonar".into(), (*sonar).clone());
        library.units.insert("test:odd".into(), odd);
        library.check().into_iter().map(|p| p.to_string()).filter(|p| p.contains("test:odd")).collect::<Vec<_>>().join("\n")
    };
    assert!(helicopter("").contains("the sonar of a helicopter hangs on a cable; it needs an entry \"dipped\""));
    assert!(helicopter(dips).contains("needs a time \"setup\" in which it goes down"));
    assert_eq!(helicopter(&format!("setup = '9s'\n{dips}")), "");
}
