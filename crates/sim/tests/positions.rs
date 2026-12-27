//! Firing positions, which automatic crews take one after the other.

mod land;
mod support;

use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Event, UnitId, World};
use land::land_library;
use support::*;

/// Level land with a steep hill in the west.
const LAND: &str = "name = 'Land'\nsize = '60km'\nground = { tree_line = '-1km' }
layers.land = { type = 'plateau', at = [0, 0], radius = '25km', height = '100m', blend = '2km' }
layers.hill = { type = 'plateau', at = [-3000, 1000], radius = '20m', height = '250m', blend = '260m' }";
const ZONES: &str = "[zones.goal]\nat = [0, 12000]\nradius = '500m'\n[zones.near]\nat = [0, 1000]\nradius = '200m'\n[zones.far]\nat = [900, 1000]\nradius = '200m'\n[zones.wide]\nat = [0, 1000]\nradius = '500m'\n[zones.steep]\nat = [-3000, 1000]\nradius = '200m'\n";

fn battery(name: &str, at: [f64; 2], orders: &str) -> String {
    format!("[units.{name}]\nunit = 'std:howitzer'\nside = 'blue'\nstart = {{ at = [{}, {}] }}\n[units.{name}.orders]\n{orders}\n", at[0], at[1])
}

fn field(units: &str) -> World {
    let mut library = land_library();
    add_map(&mut library, "test:level", LAND);
    try_world(library, "test:level", &format!("{ZONES}{units}"), 1).unwrap()
}

/// Way on the map from a place, given by its way to the east and to the north.
fn away(w: &World, unit: UnitId, [east, north]: [f64; 2]) -> f64 {
    (w.get(unit).unwrap().position - DVec3::new(east, 0.0, -north)).with_y(0.0).length()
}

/// Places from which a unit fires, with the number of shots from each.
fn salvos(w: &mut World, unit: UnitId, seconds: f64) -> Vec<(DVec3, usize)> {
    let mut found: Vec<(DVec3, usize)> = vec![];
    run(w, seconds, |w| {
        let fires = w.events().iter().any(|e| matches!(e, Event::Launched { by, .. } if *by == unit));
        let at = w.get(unit).unwrap().position;
        match found.last_mut() {
            _ if !fires => {}
            Some((place, shots)) if place.distance(at) < 10.0 => *shots += 1,
            _ => found.push((at, 1)),
        }
    });
    found
}

#[test]
fn a_howitzer_goes_from_position_to_position() {
    let mut w = field(&battery("gun", [0.0, 0.0], "positions = ['near', 'steep', 'far']\nbombard = 'goal'"));
    let gun = id(&w, "gun");
    let salvos = salvos(&mut w, gun, 700.0);
    // It does not fire on the way.
    assert!(salvos.len() >= 3, "{salvos:?}");
    // The steep hill offers no place, so that both others take turns.
    for (i, (at, shots)) in salvos.iter().enumerate() {
        let middle = DVec3::new([0.0, 900.0][i % 2], at.y, -1000.0);
        assert!(at.distance(middle) < 60.0, "{salvos:?}");
        assert!(*shots == 6 || i + 1 == salvos.len(), "{salvos:?}");
    }
}

#[test]
fn an_empty_rocket_launcher_is_filled_and_fires_from_the_next_position() {
    let truck = "[units.truck]\nunit = 'std:supply_truck'\nside = 'blue'\nstart = { at = [450, 700] }\n";
    let mut w = field(&(battery("rockets", [0.0, 900.0], "positions = ['near', 'far']\nbombard = 'goal'").replace("std:howitzer", "std:rocket_launcher") + truck));
    let rockets = id(&w, "rockets");
    let salvos = salvos(&mut w, rockets, 480.0);
    assert!(salvos.len() == 2 && salvos[0].1 == 32 && salvos[1].1 > 20, "{salvos:?}");
    assert!(salvos[0].0.x.abs() < 60.0 && (salvos[1].0.x - 900.0).abs() < 210.0, "{salvos:?}");
    assert!(w.find("truck").unwrap().equipment[part(&w, id(&w, "truck"), "supply")].stock < 5.1, "the truck has given a full load");
}

#[test]
fn a_single_zone_offers_places_far_from_each_other() {
    let mut w = field(&battery("gun", [0.0, 0.0], "positions = ['wide']\nbombard = 'goal'"));
    let gun = id(&w, "gun");
    let salvos = salvos(&mut w, gun, 600.0);
    assert!(salvos.len() >= 3 && salvos.windows(2).all(|p| p[0].0.distance(p[1].0) > 280.0), "{salvos:?}");
    assert!(salvos.iter().all(|(at, _)| at.distance(DVec3::new(0.0, at.y, -1000.0)) < 530.0));
}

#[test]
fn shells_and_damage_drive_a_crew_from_its_position() {
    let foe = "[units.foe]\nunit = 'std:red_howitzer'\nside = 'red'\nstart = { at = [0, -20000] }\n[units.foe.orders]\nhold_fire = true\n";
    let mut w = field(&format!("{}{foe}", battery("gun", [0.0, 900.0], "positions = ['near', 'far']")));
    let (gun, foe) = (id(&w, "gun"), id(&w, "foe"));
    run(&mut w, 60.0, |_| {});
    assert!(away(&w, gun, [0.0, 900.0]) < 2.0, "it stands in the zone already and waits there");
    let fall = |w: &mut World, by: UnitId, way: f64| {
        let at = w.get(gun).unwrap().position + DVec3::new(way, 60.0, 0.0);
        let shell = w.release(&"std:shell_152".into(), by, at, DVec3::NEG_Y * 100.0, None).unwrap();
        w.get_mut(shell).unwrap().born -= 2.0;
        run(w, 90.0, |_| {});
    };
    fall(&mut w, foe, 400.0);
    assert!(away(&w, gun, [0.0, 900.0]) < 2.0, "that is too far away");
    fall(&mut w, gun, 200.0);
    assert!(away(&w, gun, [0.0, 900.0]) < 2.0, "that comes from the own side");
    fall(&mut w, foe, 200.0);
    assert!(away(&w, gun, [900.0, 1000.0]) < 60.0, "it goes on to the next one");
    run(&mut w, 30.0, |_| {});
    w.get_mut(gun).unwrap().health -= 1.0;
    run(&mut w, 120.0, |_| {});
    assert!(away(&w, gun, [0.0, 1000.0]) < 60.0, "and back when it is hurt");
}

#[test]
fn a_battery_shares_a_zone_and_keeps_clear_of_buildings() {
    let house = "[units.house]\nunit = 'std:bunker'\nside = 'blue'\nstart = { at = [0, 1000] }\n";
    let all: String = (0..3).map(|i| battery(&format!("gun_{i}"), [40.0 * i as f64, 0.0], "positions = ['near']")).collect();
    let mut w = field(&format!("{all}{house}"));
    run(&mut w, 150.0, |_| {});
    let guns: Vec<UnitId> = (0..3).map(|i| id(&w, &format!("gun_{i}"))).collect();
    let house = id(&w, "house");
    for (i, a) in guns.iter().enumerate() {
        assert!(away(&w, *a, [0.0, 1000.0]) < 215.0, "gun {i} stands in the zone");
        for b in guns[i + 1..].iter().chain([&house]) {
            let gap = w.get(*a).unwrap().position.distance(w.get(*b).unwrap().position);
            assert!(gap > if *b == house { 12.0 } else { 40.0 }, "{gap:.0} m between them");
        }
    }
}
