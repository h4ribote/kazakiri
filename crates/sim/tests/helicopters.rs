//! Helicopters as units of a mission: starts, automatic flights, things in their way, damage and weapons.

mod support;

use kazakiri_data::unit::Class;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::rotor::{Steer, Wish};
use kazakiri_sim::{Command, Controls, Event, Order, UnitId, World};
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
