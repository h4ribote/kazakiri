//! Helicopters as units of a mission: starts, automatic flights, things in their way, damage and weapons.

mod support;

use kazakiri_data::Unit;
use kazakiri_data::unit::{Class, Component};
use kazakiri_sim::event::Refusal;
use kazakiri_sim::glam::{DQuat, DVec3};
use kazakiri_sim::rotor::{State, Steer, Wish};
use kazakiri_sim::unit::MotionState;
use kazakiri_sim::{Command, Controls, Event, Order, STEP, UnitId, World};
use support::*;

/// A level field with a wood in the west, a house in the east and a steep hill in the north.
const FIELD: &str = "name = 'Field'\nsize = '30km'\nlayers.field = { type = 'plateau', at = [0, 0], radius = '9km', height = '20m', blend = '500m' }\nlayers.hill = { type = 'plateau', at = [0, 4000], radius = '50m', height = '250m', blend = '600m' }\nareas.wood = { cover = 'test:wood', outline = [[-1200, -300], [-700, -300], [-700, 300], [-1200, 300]] }\nobjects.house = { prop = 'test:cottage', at = [900, 0] }";

/// Warhead without a missile that does little harm.
const SQUIB: &str = "name = 'Squib'\nclass = 'missile'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'missile', stages = [], drag = 0.0, max_load = 30, lifetime = '9s' }\ncomponents.head = { type = 'warhead', damage = 12, penetration = 900, radius = '60m', fuse = '20m', arming = '0s' }";

fn field(text: &str) -> World {
    let mut library = library();
    add_unit(&mut library, "test:squib", SQUIB);
    add_map(&mut library, "test:field", FIELD);
    try_world(library, "test:field", text, 1).unwrap()
}

fn unit(name: &str, start: &str, more: &str) -> String {
    format!("[units.{name}]\nunit = 'std:helicopter'\nside = 'blue'\nstart = {start}\n{more}\n")
}

/// Holds a wish for a time like a human.
fn hold(w: &mut World, id: UnitId, seconds: f64, wish: Wish) -> Vec<(f64, Event)> {
    w.step(&[Command { unit: id, order: Order::Fly(Controls { wish, ..Controls::default() }) }]);
    run(w, seconds, |_| {})
}

fn height(w: &World, id: UnitId) -> f64 {
    let u = w.get(id).unwrap();
    u.position.y - u.kind.center.y - w.terrain.surface(u.position.x, u.position.z)
}

#[test]
fn it_starts_on_the_ground_or_in_the_air() {
    let mut w = field(&[unit("low", "{ at = [0, 0], heading = '90deg' }", ""), unit("high", "{ at = [2000, 0], altitude = '120m', speed = '20m/s' }", "")].concat());
    let (low, high) = (id(&w, "low"), id(&w, "high"));
    assert!(w.get(low).unwrap().grounded() && w.get(low).unwrap().forward().x > 0.99 && height(&w, low).abs() < 0.01);
    assert!(w.get(high).unwrap().flies() && (w.get(high).unwrap().position.y - 120.0).abs() < 0.01);
    run(&mut w, 20.0, |_| {});
    // Nobody has given an order, so that one stays with silent engines and the other hovers.
    assert!(height(&w, low).abs() < 0.01 && w.get(low).unwrap().input("rotor_speed") == Some(0.0));
    let u = w.get(high).unwrap();
    assert!(u.alive() && u.velocity.length() < 0.1 && (u.position.y - 120.0).abs() < 2.0 && u.input("rotor_speed") == Some(1.0));
}

#[test]
fn starts_that_cannot_work_are_mistakes() {
    let text = |start: &str| [unit("x", start, "")].concat();
    let mistakes = |start: &str| {
        let mut library = library();
        add_map(&mut library, "test:field", FIELD);
        let mission = mission(&mut library, "test:field", &text(start));
        let kinds = kazakiri_sim::Kinds::new(&library).unwrap();
        let terrain = kazakiri_terrain::Terrain::new(&library.maps[&"test:field".into()], &library).unwrap();
        kazakiri_sim::places::check(&library, &kinds, &library.missions[&mission].value, &terrain, &|_| false).into_iter().map(|(_, m)| m).filter(|m| m.contains("helicopter")).collect::<Vec<_>>()
    };
    assert_eq!(mistakes("{ at = [0, 0] }"), Vec::<String>::new());
    assert_eq!(mistakes("{ at = [14000, 0], altitude = '60m' }"), Vec::<String>::new());
    assert!(mistakes("{ at = [14000, 0] }")[0].contains("starts on water"));
    let [slope] = &mistakes("{ at = [0, 3700] }")[..] else { panic!("one mistake is expected") };
    assert!(slope.contains("the helicopter starts on a slope of") && slope.ends_with("it can only stand on 12deg"), "{slope}");
}

#[test]
fn an_automatic_flight_leads_over_a_hill_and_ends_on_the_ground() {
    let route = "orders = { route = 'way' }\n[routes.way]\npoints = [[0, 1500], [0, 4000], [2500, 5500], [-900, 0]]\nspeed = '60m/s'\n";
    let mut w = field(&unit("bird", "{ at = [0, 0] }", route));
    let bird = id(&w, "bird");
    let (mut lowest, mut near, mut landed) = (f64::MAX, f64::MAX, None);
    run(&mut w, 480.0, |w| {
        let Some(u) = w.get(bird).filter(|u| u.alive()) else { return };
        near = near.min((u.position - DVec3::new(0.0, u.position.y, -4000.0)).length());
        if near < 200.0 && u.position.distance(DVec3::new(-900.0, u.position.y, 0.0)) > 600.0 {
            lowest = lowest.min(height(w, bird));
        }
        if u.grounded() && w.time() > 60.0 {
            landed.get_or_insert(w.time());
        }
    });
    let u = w.get(bird).unwrap_or_else(|| panic!("lost"));
    assert!(u.alive() && landed.is_some(), "stands: {}, at {:?}", u.grounded(), u.position);
    assert!(near < 150.0 && lowest > 15.0, "{near:.0} m past the hill, {lowest:.0} m above the ground");
    // The route ends in a wood, so that the pilot looks for a clearing nearby.
    let off = u.position.distance(DVec3::new(-900.0, u.position.y, 0.0));
    assert!(off < 300.0 && w.time() - landed.unwrap() > 70.0 && u.input("rotor_speed") == Some(0.0), "{off:.0} m from the end, on the ground at {:.0} s, rotor {:?}", landed.unwrap(), u.input("rotor_speed"));
    assert!(w.terrain.trees_near(u.position.x, u.position.z, 7.0).next().is_none(), "between trees");
}

#[test]
fn trees_and_houses_break_the_rotor() {
    let tree = field("").terrain.trees_near(-950.0, 0.0, 200.0).next().unwrap().foot;
    let (down, aside) = (Wish { climb: -1.0, ..Wish::HOVER }, Wish { steer: Steer::Speed { ahead: 0.0, aside: 0.2 }, ..Wish::HOVER });
    // Beside a tree from above, against the wall of a house, and down on an open field.
    for (at, altitude, wish, lost) in [([tree.x + 4.0, -tree.z], 60, down, true), ([870.0, 0.0], 24, aside, true), ([0.0, 0.0], 60, down, false)] {
        let mut w = field(&unit("bird", &format!("{{ at = [{}, {}], altitude = '{altitude}m' }}", at[0], at[1]), ""));
        let bird = id(&w, "bird");
        let events = hold(&mut w, bird, 40.0, wish);
        let destroyed = events.iter().any(|(_, e)| matches!(e, Event::Destroyed { unit, .. } if *unit == bird));
        assert_eq!(destroyed, lost, "at {at:?}");
    }
}

#[test]
fn damage_stops_the_engines_before_the_end() {
    let mut w = field(&[unit("bird", "{ at = [0, 0], altitude = '400m' }", ""), "[units.foe]\nunit = 'std:truck'\nside = 'red'\nstart = { at = [5000, 0] }\n".into()].concat());
    let (bird, foe) = (id(&w, "bird"), id(&w, "foe"));
    hold(&mut w, bird, 5.0, Wish::HOVER);
    let mut hurt = |share: f64| {
        let u = w.get_mut(bird).unwrap();
        u.health = share * u.kind.def.health;
        let (before, place) = (u.health, u.position + DVec3::Y * 15.0);
        w.release(&"test:squib".into(), foe, place, DVec3::ZERO, None).unwrap();
        run(&mut w, 6.0, |_| {});
        let u = w.get(bird).unwrap();
        assert!(u.alive() && u.health < before, "from {before} to {}", u.health);
        u.velocity.y
    };
    assert!(hurt(0.7).abs() < 0.2);
    assert!(hurt(0.36) < -5.0, "it sinks without engines");
}

#[test]
fn missiles_against_aircraft_get_through_the_armor_of_helicopters() {
    // Shares of the health that each missile takes at least by a touch, and when it goes off 4 m beside the helicopter.
    for (missile, touch, near) in [("std:falcon", 1.0, 0.5), ("std:red_falcon", 1.0, 0.5), ("std:kite", 1.0, 0.5), ("std:red_kite", 1.0, 0.5), ("std:shrike", 1.0, 0.5), ("std:shrike_short", 0.5, 0.1), ("std:condor", 1.0, 0.5), ("std:red_condor", 1.0, 0.5)] {
        let hurt = |gap: f64| {
            let mut w = field(&unit("bird", "{ at = [0, 0], altitude = '400m' }", ""));
            let bird = id(&w, "bird");
            hold(&mut w, bird, 1.0, Wish::HOVER);
            let red = w.side("red").unwrap();
            let shooter = w.insert(&"std:red_fighter".into(), Some(red), DVec3::new(9000.0, 3000.0, 0.0), DVec3::X * 230.0).unwrap();
            let u = w.get(bird).unwrap();
            // It comes from behind, and either hits the tail or passes the right side, which is 2.6 m away from the middle.
            let from = u.position + DVec3::X * if gap > 0.0 { 2.6 + gap } else { 0.0 } + DVec3::Z * 1200.0;
            let missile = w.release(&missile.into(), shooter, from, DVec3::NEG_Z * 450.0, None).unwrap();
            let events = run(&mut w, 4.0, |w| {
                // Without a target it goes straight on.
                if let Some(m) = w.get_mut(missile) {
                    (m.position.x, m.position.y, m.velocity) = (from.x, from.y, DVec3::NEG_Z * 450.0);
                }
            });
            let damage: f64 = events.iter().map(|(_, e)| if let Event::Damaged { unit, damage, .. } = e && *unit == bird { *damage } else { 0.0 }).sum();
            damage / w.kinds.get(&"std:helicopter".into()).unwrap().def.health
        };
        let (touched, beside) = (hurt(0.0), hurt(4.0));
        assert!(touched >= touch && (near..touched).contains(&beside), "{missile}: {touched:.2} by a touch, {beside:.2} beside it");
    }
}

/// Whether a helicopter over the field survives a missile that follows heat unharmed, with its automatic pilot or with somebody who only hovers. Returns the decoys that it has released as well.
fn chased(seed: u64, piloted: bool) -> (bool, u32) {
    let mut w = field(&unit("bird", "{ at = [0, 0], altitude = '150m' }", ""));
    let bird = id(&w, "bird");
    if !piloted {
        hold(&mut w, bird, STEP, Wish::HOVER);
    }
    run(&mut w, 2.0, |_| {});
    let angle = seed as f64 / 12.0 * std::f64::consts::TAU;
    let line = DVec3::new(angle.sin(), -0.15, -angle.cos()).normalize();
    let place = w.get(bird).unwrap().position - line * (2500.0 + 100.0 * seed as f64);
    let red = w.side("red").unwrap();
    let shooter = w.insert(&"std:red_fighter".into(), Some(red), place, line * 230.0).unwrap();
    let contact = w.observe(red, bird).unwrap();
    w.release(&"std:red_kite".into(), shooter, place + line * 20.0, line * 230.0, Some(contact)).unwrap();
    // Only the missile counts, and not what its carrier does later.
    w.get_mut(shooter).unwrap().manned = true;
    run(&mut w, 14.0, |_| {});
    let chaff = part(&w, bird, "chaff");
    w.get(bird).map_or((false, 0), |u| (u.alive() && u.health == u.kind.def.health, 30 - u.equipment[chaff].count))
}

#[test]
fn an_automatic_pilot_evades_missiles_that_he_notices() {
    let saved = |piloted: bool| (0..12).filter(|seed| chased(*seed, piloted).0).count();
    let (with, without) = (saved(true), saved(false));
    assert!(with >= 7 && without <= 2, "{with} of 12 saved by the pilot, {without} without him");
    assert!(chased(0, true).1 >= 2, "he releases decoys");
}

/// Fight of a helicopter in the south across a ridge that runs from west to east.
struct Ridge<'a> {
    foes: &'a [(&'a str, [f64; 2])],
    /// Further orders and entries of the helicopter, and a change of its definition.
    orders: &'a str,
    more: &'a str,
    change: fn(&mut Unit),
    /// A drone in the north sees the enemies and shares what it knows.
    scouted: bool,
}

const TANKS: Ridge = Ridge { foes: &[("std:red_tank", [0.0, 5500.0]), ("std:red_tank", [300.0, 5700.0])], orders: "", more: "", change: |_| {}, scouted: true };

fn ridge(Ridge { foes, orders, more, change, scouted }: Ridge, seed: u64) -> World {
    let mut library = library();
    let entry = library.units.get_mut(&"std:helicopter".into()).unwrap();
    let mut changed = (*entry.value).clone();
    change(&mut changed);
    entry.value = changed.into();
    let hills: String = (0..9).map(|i| format!("layers.hill_{i} = {{ type = 'plateau', at = [{}, 3000], radius = '300m', height = '70m', blend = '400m' }}\n", (i - 4) * 600)).collect();
    add_map(&mut library, "test:ridge", &format!("name = 'Ridge'\nsize = '30km'\nlayers.field = {{ type = 'plateau', at = [0, 0], radius = '10km', height = '20m', blend = '500m' }}\n{hills}"));
    let names: Vec<String> = (0..foes.len()).map(|i| format!("'foe_{i}'")).collect();
    let placed: String = foes.iter().enumerate().map(|(i, (unit, at))| format!("[units.foe_{i}]\nunit = '{unit}'\nside = 'red'\nstart = {{ at = {at:?} }}\n")).collect();
    let bird = unit("bird", "{ at = [0, -500] }", &format!("{more}\norders = {{ attack = [{}]{orders} }}", names.join(", ")));
    let scout = "[units.scout]\nunit = 'std:drone'\nside = 'blue'\nstart = { at = [0, 7500], altitude = '1500m', speed = '45m/s' }\norders = { orbit = 'watch' }\n[zones.watch]\nat = [0, 6000]\nradius = '1500m'\n";
    let routes = "[routes.home]\npoints = [[-900, -900], [-1500, -1500]]\nspeed = '60m/s'\n[routes.across]\npoints = [[0, 4000], [0, 9000]]\nspeed = '80m/s'\n";
    try_world(library, "test:ridge", &[bird.as_str(), &placed, if scouted { scout } else { "" }, routes].concat(), seed).unwrap()
}

/// What happened in a fight of the helicopter.
#[derive(Debug)]
struct Fight {
    /// Seconds in the air while enemies were left, and those of them in view of one.
    flown: f64,
    seen: f64,
    /// Speeds of the helicopter over the ground at its launches of missiles.
    launches: Vec<f64>,
    lost: usize,
    /// Least height above the ground in fast flight.
    lowest: f64,
}

fn fight(w: &mut World, seconds: f64) -> Fight {
    let bird = id(w, "bird");
    let foes: Vec<UnitId> = w.units().iter().filter(|u| u.name.starts_with("foe")).map(|u| u.id).collect();
    let mut f = Fight { flown: 0.0, seen: 0.0, launches: vec![], lost: 0, lowest: f64::MAX };
    let events = run(w, seconds, |w| {
        let Some(u) = w.get(bird).filter(|u| u.alive() && u.flies()) else { return };
        f.launches.extend(w.events().iter().filter(|e| matches!(e, Event::Launched { by, .. } if *by == bird)).map(|_| u.velocity.with_y(0.0).length()));
        let eyes: Vec<DVec3> = foes.iter().filter_map(|t| w.get(*t)).filter(|t| t.alive()).map(|t| t.position + DVec3::Y * 2.0).collect();
        if !eyes.is_empty() {
            f.flown += STEP;
            f.seen += if eyes.iter().any(|e| !w.terrain.blocks(*e, u.position)) { STEP } else { 0.0 };
            f.lowest = f.lowest.min(if u.velocity.length() > 15.0 { height(w, bird) } else { f64::MAX });
        }
    });
    f.lost = events.iter().filter(|(_, e)| matches!(e, Event::Destroyed { unit, .. } if foes.contains(unit))).count();
    f
}

/// Demands that the helicopter stands with silent engines near a place on the map.
fn assert_landed(w: &World, east: f64, north: f64) {
    let u = w.get(id(w, "bird")).filter(|u| u.alive()).expect("the helicopter is lost");
    let off = u.position.distance(DVec3::new(east, u.position.y, -north));
    assert!(u.grounded() && off < 60.0 && u.input("rotor_speed") == Some(0.0), "{off:.0} m away, on the ground: {}", u.grounded());
}

#[test]
fn it_fights_tanks_from_cover_and_returns() {
    for seed in 1..=8 {
        let mut w = ridge(TANKS, seed);
        let f = fight(&mut w, 600.0);
        assert!(f.lost == 2 && f.launches.len() <= 8, "seed {seed}: {f:?}");
        assert!(f.seen < 0.5 * f.flown && f.lowest > 15.0, "seed {seed}: {f:?}");
        // The missiles need a target that stays in view, so that none leaves on the way between two places.
        assert!(f.launches.iter().all(|v| *v < 3.0), "seed {seed}: {f:?}");
        assert_landed(&w, 0.0, -500.0);
    }
}

#[test]
fn a_hill_protects_from_anti_aircraft_vehicles() {
    // Damage on the same way beside the ridge at two altitudes, without an automatic pilot.
    let hurt = |altitude: f64| -> f64 {
        let mut w = ridge(Ridge { foes: &[("std:red_aa_vehicle", [0.0, 5000.0])], ..TANKS }, 1);
        let blue = w.side("blue").unwrap();
        let bird = w.insert(&"std:helicopter".into(), Some(blue), DVec3::new(-2700.0, altitude, -2200.0), DVec3::X * 60.0).unwrap();
        let wish = Wish { steer: Steer::Speed { ahead: 0.7, aside: 0.0 }, ..Wish::HOVER };
        hold(&mut w, bird, 40.0, wish).iter().map(|(_, e)| if let Event::Damaged { unit, damage, .. } = e && *unit == bird { *damage } else { 0.0 }).sum()
    };
    let (low, high) = (hurt(45.0), hurt(200.0));
    assert!(low == 0.0 && high > 50.0, "damage {low:.0} behind the ridge and {high:.0} above it");
}

#[test]
fn it_goes_to_the_place_of_its_orders_after_the_fight() {
    let mut w = ridge(Ridge { orders: ", route = 'home'", ..TANKS }, 2);
    let f = fight(&mut w, 450.0);
    assert_eq!(f.lost, 2, "{f:?}");
    assert_landed(&w, -1500.0, -1500.0);
}

#[test]
fn it_breaks_off_when_it_is_damaged_or_has_no_weapons_left() {
    // One missile without a gun is not enough for two tanks.
    let unarmed = |u: &mut Unit| {
        u.components.shift_remove("gun");
        if let Component::FireControl(c) = &mut u.components["crew"] {
            c.weapons.retain(|w| w != "gun");
        }
    };
    let mut w = ridge(Ridge { more: "loads = { lance = 1 }", change: unarmed, ..TANKS }, 1);
    let f = fight(&mut w, 300.0);
    assert!(f.launches.len() == 1 && f.lost <= 1, "{f:?}");
    assert_landed(&w, 0.0, -500.0);

    let mut w = ridge(TANKS, 1);
    let bird = id(&w, "bird");
    run(&mut w, 40.0, |_| {});
    let u = w.get_mut(bird).unwrap();
    assert!(u.flies());
    u.health = 0.5 * u.kind.def.health;
    let f = fight(&mut w, 200.0);
    assert!(f.launches.is_empty(), "{f:?}");
    assert_landed(&w, 0.0, -500.0);
}

#[test]
fn it_fights_with_its_gun_when_it_has_no_missiles() {
    let trucks = &[("std:truck", [0.0, 5500.0]), ("std:truck", [300.0, 5700.0])];
    let mut w = ridge(Ridge { foes: trucks, more: "loads = { lance = 0 }", ..TANKS }, 1);
    let f = fight(&mut w, 450.0);
    assert!(f.lost == 2 && f.launches.is_empty(), "{f:?}");
    assert_landed(&w, 0.0, -500.0);
}

#[test]
fn the_pilot_launches_what_no_fire_control_handles() {
    let loose = |u: &mut Unit| if let Component::FireControl(c) = &mut u.components["crew"] { c.weapons.retain(|w| w != "lance") };
    let mut w = ridge(Ridge { change: loose, ..TANKS }, 1);
    let f = fight(&mut w, 450.0);
    assert!(f.lost == 2 && f.launches.iter().all(|v| *v < 3.0), "{f:?}");
}

#[test]
fn a_target_that_appears_during_fast_flight_does_not_lead_into_a_slope() {
    // Wherever it hears of the tanks on its way, it slows down over the ridge without touching it.
    for seconds in (25..=32).map(|i| 2.0 * i as f64) {
        let mut w = ridge(Ridge { scouted: false, orders: ", route = 'across'", ..TANKS }, 1);
        let bird = id(&w, "bird");
        run(&mut w, seconds, |_| {});
        show_all(&mut w, "blue");
        let mut lowest = f64::MAX;
        run(&mut w, 15.0, |w| lowest = lowest.min(height(w, bird)));
        assert!(w.get(bird).is_some_and(|u| u.alive()) && lowest > 10.0, "after {seconds} s: {lowest:.1} m");
    }
}

#[test]
fn it_only_acts_on_what_its_side_knows() {
    // Nobody tells it about the tanks, so that it stays.
    let mut w = ridge(Ridge { scouted: false, ..TANKS }, 1);
    let bird = id(&w, "bird");
    run(&mut w, 20.0, |_| {});
    assert!(w.get(bird).unwrap().grounded());

    // It is told once, and flies the same way whether the tanks are still there or not.
    let way = |moves: bool| {
        let mut w = ridge(Ridge { scouted: false, ..TANKS }, 1);
        let (bird, tanks) = (id(&w, "bird"), [id(&w, "foe_0"), id(&w, "foe_1")]);
        run(&mut w, 1.0, |_| {});
        show_all(&mut w, "blue");
        if moves {
            for tank in tanks {
                let place = w.get(tank).unwrap().position + DVec3::new(2500.0, 0.0, -1500.0);
                put(&mut w, tank, place, DVec3::ZERO);
            }
        }
        let mut places = vec![];
        run(&mut w, 45.0, |w| places.push(w.get(bird).unwrap().position));
        places
    };
    let (still, moved) = (way(false), way(true));
    assert!(still.last().unwrap().distance(still[0]) > 800.0, "it flies to {}", still.last().unwrap());
    assert_eq!(still, moved);
}

#[test]
fn missiles_need_the_target_in_view_and_empty_the_tubes_one_by_one() {
    shoot("{ at = [0, 0], altitude = '50m' }", "{ at = [0, 1500] }");
}

#[test]
fn missiles_hit_targets_on_a_slope_that_rises_behind_them() {
    shoot("{ at = [0, 2200], altitude = '110m' }", "{ at = [0, 3440] }");
}

#[test]
fn missiles_lead_targets_that_drive_across() {
    for east in [-500, -400, -300, -200] {
        shoot("{ at = [0, 0], altitude = '70m' }", &format!("{{ at = [{east}, 2000], heading = '90deg', speed = '50km/h' }}\norders = {{ route = 'across' }}\n[routes.across]\npoints = [[3000, 2000]]\nspeed = '50km/h'"));
    }
}

#[test]
fn a_missile_needs_the_eyes_of_the_helicopter_and_not_of_others() {
    for ducks in [false, true] {
        let mut w = ridge(Ridge { foes: &[("std:red_tank", [-100.0, 5200.0])], ..TANKS }, 1);
        let (bird, tank) = (id(&w, "bird"), id(&w, "foe_0"));
        let lance = part(&w, bird, "lance");
        let hover = |w: &mut World, altitude: f64| {
            let unit = w.get_mut(bird).unwrap();
            let state = State::airborne(&unit.kind.helicopter.clone().unwrap(), DVec3::new(0.0, altitude, -2100.0), DVec3::ZERO, DQuat::IDENTITY);
            (unit.position, unit.velocity, unit.attitude) = (state.position, state.velocity, state.attitude);
            unit.motion = MotionState::Helicopter(Box::new(state));
        };
        // The drone sees the tank, but the ridge stands before the helicopter.
        hover(&mut w, 40.0);
        hold(&mut w, bird, 6.0, Wish::HOVER);
        let contact = w.known(bird).iter().find(|c| c.class == Class::Vehicle).map(|c| c.id);
        assert!(contact.is_some(), "the drone tells about the tank");
        w.step(&[Command { unit: bird, order: Order::Target(contact) }]);
        assert_eq!(w.can_launch(bird, lance), Err(Refusal::Blocked));
        hover(&mut w, 130.0);
        hold(&mut w, bird, 3.0, Wish::HOVER);
        assert_eq!(w.can_launch(bird, lance), Ok(()));
        w.step(&[Command { unit: bird, order: Order::Launch("lance".into()) }]);
        // The tank starts while the missile is on its way.
        let start = w.time();
        let events = run(&mut w, 25.0, |w| {
            let passed = w.time() - start;
            if ducks && (3.0..3.0 + STEP).contains(&passed) {
                hover(w, 40.0);
            }
            if passed > 4.0
                && let Some(place) = w.get(tank).filter(|u| u.alive()).map(|u| u.position)
            {
                put(w, tank, place + DVec3::X * 14.0 * STEP, DVec3::X * 14.0);
            }
        });
        let hit = events.iter().any(|(_, e)| matches!(e, Event::Damaged { unit, damage, .. } if *unit == tank && *damage > 20.0));
        assert_eq!(hit, !ducks, "{events:?}");
    }
}

/// Launches a missile at a tank with a start, and demands that it hits.
fn shoot(start: &str, tank: &str) {
    let mut w = field(&[unit("bird", start, ""), format!("[units.tank]\nunit = 'std:red_tank'\nside = 'red'\nstart = {tank}\n")].concat());
    let (bird, tank) = (id(&w, "bird"), id(&w, "tank"));
    hold(&mut w, bird, 8.0, Wish::HOVER);
    let contact = w.known(bird).iter().find(|c| c.class == Class::Vehicle).map(|c| c.id);
    assert!(contact.is_some(), "the sight finds the tank");
    let lance = part(&w, bird, "lance");
    w.step(&[Command { unit: bird, order: Order::Target(contact) }, Command { unit: bird, order: Order::Launch("lance".into()) }]);
    assert_eq!(w.get(bird).unwrap().equipment[lance].count, 11);
    let events = run(&mut w, 20.0, |_| {});
    let hit = events.iter().any(|(_, e)| matches!(e, Event::Damaged { unit, damage, .. } if *unit == tank && *damage > 20.0));
    assert!(hit, "{:?} {events:?}", w.get(tank).map(|u| u.health));
}
