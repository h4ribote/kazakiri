//! Automatic vehicles in streets that are too narrow to turn around in one go, or that others stand in.

mod land;
mod support;

use kazakiri_data::Prop;
use kazakiri_sim::glam::{DVec2, DVec3};
use kazakiri_sim::{UnitId, World};
use kazakiri_testing::entry;
use land::*;
use support::*;

/// World with houses side by side on both sides of a street that goes to the north from the middle of the map. The southern end is closed if wanted.
fn street(width: f64, houses: usize, closed: bool, units: &str) -> World {
    let mut library = land_library();
    library.props.insert("test:hut".into(), entry::<Prop>("name = 'Hut'\nmodel = 'std:bunker'\nhealth = 150\nsolids.hut = { size = ['12m', '6m', '12m'] }"));
    let mut map = format!("name = 'Street'\nsize = '20km'\nground = {{ tree_line = '-1km' }}\nlayers.land = {{ type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }}\nroads.street = {{ surface = 'test:street', through = [[0, {}], [0, 600]] }}\n", if closed { 1 } else { -400 });
    let side = width / 2.0 + 6.0;
    for i in 0..houses {
        let north = 6.0 + 12.0 * i as f64;
        map += &format!("objects.west_{i} = {{ prop = 'test:hut', at = [{}, {north}] }}\nobjects.east_{i} = {{ prop = 'test:hut', at = [{side}, {north}] }}\n", -side);
    }
    if closed {
        map += "objects.end = { prop = 'test:hut', at = [0, -6] }\n";
    }
    add_map(&mut library, "test:town", &map);
    try_world(library, "test:town", units, 1).unwrap_or_else(|e| panic!("{e}"))
}

/// Vehicle on the way to a place in the north or the south of the middle of the map.
fn driver(name: &str, kind: &str, at: [f64; 2], heading: f64, to: f64) -> String {
    format!("[routes.{name}]\npoints = [[0, {to}]]\nspeed = '10m/s'\n[units.{name}]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = {at:?}, heading = '{heading}deg' }}\norders = {{ route = '{name}' }}\n")
}

fn parked(name: &str, kind: &str, at: [f64; 2], heading: f64) -> String {
    format!("[units.{name}]\nunit = '{kind}'\nside = 'blue'\nstart = {{ at = {at:?}, heading = '{heading}deg' }}\n")
}

fn left(w: &World, unit: UnitId, to: f64) -> f64 {
    let p = w.get(unit).unwrap().position;
    DVec2::new(p.x, p.z + to).length()
}

/// Time until all vehicles stand near their goals.
fn arrive(w: &mut World, goals: &[(UnitId, f64)], within: f64, limit: f64) -> f64 {
    let start = w.time();
    while !goals.iter().all(|(u, to)| left(w, *u, *to) < within && w.get(*u).unwrap().velocity.length() < 0.05) {
        let places = || goals.iter().map(|(u, _)| w.get(*u).unwrap().position.round()).collect::<Vec<_>>();
        assert!(w.time() - start < limit, "after {limit} s at {:?}", places());
        w.step(&[]);
    }
    w.time() - start
}

#[test]
fn vehicles_turn_around_in_a_dead_end() {
    // The turning circle of the cars is much wider than the street, and they look into its closed end.
    for (kind, width) in [("test:car", 9.0), ("std:truck", 10.0), ("test:tank", 9.0)] {
        for north in [12.0, 40.0] {
            let mut w = street(width, 10, true, &driver("a", kind, [1.0, north], 180.0, 250.0));
            let a = id(&w, "a");
            let time = arrive(&mut w, &[(a, 250.0)], 15.0, 150.0);
            println!("{kind} from {north}: {time:.0} s");
        }
    }
}

#[test]
fn a_truck_breaks_the_fence_of_a_yard_only_without_a_gate() {
    for (gate, end) in [(true, -8.0), (false, -16.0)] {
        let mut w = yard("test:fence", 16.0, [-16.0, end], &driver("a", "std:truck", [0.0, 0.0], 90.0, 500.0));
        let a = id(&w, "a");
        println!("{:.0} s", arrive(&mut w, &[(a, 500.0)], 15.0, 200.0));
        let broken = w.statics().losses().len();
        assert!(if gate { broken == 0 } else { (1..4).contains(&broken) }, "{broken} pieces of the fence are broken");
    }
}

/// World with a yard around the middle of the map. The gate lies in the south between two distances to the east of the middle.
fn yard(fence: &str, half: f64, [west, east]: [f64; 2], units: &str) -> World {
    let mut library = land_library();
    library.props.insert("test:fence".into(), entry::<Prop>("name = 'Fence'\nmodel = 'std:bunker'\nhealth = 3\nvehicles = 'falls'\nstops_shots = false\nblocks_sight = false\njoint = '4m'\nsolids.fence = { size = ['0.2m', '1.5m', '4m'] }"));
    let corner = if west > -half { format!("[{west}, -{half}], ") } else { String::new() };
    let map = format!("name = 'Yard'\nsize = '20km'\nground = {{ tree_line = '-1km' }}\nlayers.land = {{ type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }}\nlines.fence = {{ prop = '{fence}', points = [{corner}[-{half}, -{half}], [-{half}, {half}], [{half}, {half}], [{half}, -{half}], [{east}, -{half}]] }}");
    add_map(&mut library, "test:yard", &map);
    try_world(library, "test:yard", units, 1).unwrap()
}

#[test]
fn a_way_that_was_closed_for_a_time_is_still_taken() {
    // Two trucks close the only gate in a wall for some minutes.
    let units = driver("a", "test:car", [-120.0, -400.0], 0.0, 0.0) + &parked("one", "std:truck", [6.5, -150.0], 90.0) + &parked("two", "std:truck", [13.5, -153.0], 90.0);
    let mut w = yard("test:wall", 150.0, [4.0, 16.0], &units);
    let [a, one, two] = ["a", "one", "two"].map(|n| id(&w, n));
    run(&mut w, 240.0, |_| {});
    assert!(left(&w, a, 0.0) > 140.0, "the yard is not closed for a car at {:.0}", w.get(a).unwrap().position);
    for (truck, x) in [(one, 900.0), (two, 940.0)] {
        let y = w.get(truck).unwrap().position.y;
        put(&mut w, truck, DVec3::new(x, y, 900.0), DVec3::ZERO);
    }
    arrive(&mut w, &[(a, 0.0)], 15.0, 300.0);
}

#[test]
fn columns_that_meet_in_a_narrow_street_get_past_each_other() {
    // A parked car leaves room for one vehicle in the middle of the street.
    let mut units = parked("parked", "test:car", [2.6, 85.0], 0.0);
    for (i, kind) in ["test:car", "std:truck", "test:tank"].iter().enumerate() {
        units += &driver(&format!("n{i}"), kind, [1.2, -40.0 - 20.0 * i as f64], 0.0, 400.0);
        units += &driver(&format!("s{i}"), kind, [-1.2, 210.0 + 20.0 * i as f64], 180.0, -300.0);
    }
    let mut w = street(8.4, 14, false, &units);
    let goals: Vec<(UnitId, f64)> = (0..3).flat_map(|i| [(format!("n{i}"), 400.0), (format!("s{i}"), -300.0)]).map(|(n, to)| (id(&w, &n), to)).collect();
    println!("{:.0} s", arrive(&mut w, &goals, 80.0, 450.0));
}
