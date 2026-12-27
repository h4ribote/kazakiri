//! What optics see, and what hides from them.

mod land;
mod support;

use kazakiri_data::Library;
use kazakiri_sim::glam::DVec3;
use kazakiri_sim::{Contact, Order, STEP, SideId, UnitId, World};
use land::*;
use support::*;

const BLUE: Option<SideId> = Some(SideId(0));
const RED: Option<SideId> = Some(SideId(1));

/// Vehicle that looks in all directions. Its eye sits on the top of its hull, 2.4 m above the ground.
const SCOUT: &str = r#"
    name = "Scout"
    class = "vehicle"
    signature = { front = "6m2", side = "12m2", rear = "6m2" }
    components.eyes = { type = "optic", range = "2km" }
    [motion]
    type = "vehicle"
    length = "6m"
    width = "2.6m"
    height = "2.4m"
    center = [0.0, 1.0, 3.0]
    contacts = [[-1.1, 0.0, 0.9], [1.1, 0.0, 0.9], [-1.1, 0.0, 5.1], [1.1, 0.0, 5.1]]
    max_speed = "25m/s"
    reverse_speed = "5m/s"
    response = "14s"
    steering = { radius = "8m" }
    climb = "28deg"
"#;

fn scouts() -> Library {
    let mut library = land_library();
    add_unit(&mut library, "test:scout", SCOUT);
    add_unit(&mut library, "test:watcher", &SCOUT.replace("range = \"2km\"", "range = \"2km\", azimuth = \"30deg\", elevation = [\"-10deg\", \"10deg\"]"));
    add_unit(&mut library, "test:chaff_scout", &SCOUT.replace("range = \"2km\"", "range = \"2km\", detects = [\"decoy\"]"));
    add_unit(&mut library, "test:radar_scout", &SCOUT.replace("type = \"optic\", range = \"2km\"", "type = \"radar\", band = \"X\", range = \"2km\""));
    let link = "components.link = { type = 'datalink', net = 'n', range = '9km', delay = '1s' }\n    [motion]";
    add_unit(&mut library, "test:linked_scout", &SCOUT.replace("[motion]", link));
    add_unit(&mut library, "test:listener", &SCOUT.replace("components.eyes = { type = \"optic\", range = \"2km\" }", "").replace("[motion]", link));
    let warned = "components.warning = { type = 'warning', bands = ['X'] }\n    [motion]";
    add_unit(&mut library, "test:warned_tank", &SCOUT.replace("components.eyes = { type = \"optic\", range = \"2km\" }", "").replace("[motion]", warned));
    library
}

fn world_with(library: Library, map: &str, environment: &str) -> World {
    let text = format!("[environment]\n{environment}");
    try_world(library, map, &text, 1).unwrap()
}

/// Adds a unit that stands on the ground at a place given by east and north, with its front to a direction.
fn stand(w: &mut World, kind: &str, side: Option<SideId>, [east, north]: [f64; 2], front: DVec3) -> UnitId {
    let place = DVec3::new(east, w.terrain.surface(east, -north), -north);
    let id = w.insert(&kind.into(), side, place, front * 1e-9).unwrap();
    w.get_mut(id).unwrap().velocity = DVec3::ZERO;
    id
}

/// Whether a scout in the middle of a new world knows a unit after a second.
fn sees(library: &Library, map: &str, environment: &str, scout: &str, target: &str, at: [f64; 2], front: DVec3) -> bool {
    let mut w = world_with(library.clone(), map, environment);
    let eyes = stand(&mut w, scout, BLUE, [0.0, 0.0], DVec3::NEG_Z);
    stand(&mut w, target, RED, at, front);
    run(&mut w, 1.0, |_| {});
    !w.known(eyes).is_empty()
}

/// Largest distance to the north at which something holds.
fn reach(limit: f64, holds: impl Fn(f64) -> bool) -> f64 {
    let (mut near, mut far) = (10.0, limit);
    while far - near > 2.0 {
        let middle = (near + far) / 2.0;
        if holds(middle) { near = middle } else { far = middle }
    }
    near
}

#[test]
fn targets_are_recognized_by_their_apparent_size() {
    let library = scouts();
    // The hull of the tank is 7 m long, 3.6 m wide and 2.4 m high.
    for (front, area) in [(DVec3::Z, 3.6 * 2.4), (DVec3::X, 7.0 * 2.4)] {
        let found = reach(3900.0, |d| sees(&library, "test:meadow", "", "test:scout", "test:tank", [0.0, d], front));
        let wanted = 2000.0 * f64::sqrt(area) / 3.0;
        println!("{area:.1} m2: {found:.0} m, expected {wanted:.0} m");
        assert!((found / wanted - 1.0).abs() < 0.01);
    }
}

#[test]
fn haze_ends_the_view() {
    let library = scouts();
    let found = reach(3900.0, |d| sees(&library, "test:meadow", "visibility = '700m'", "test:scout", "test:tank", [0.0, d], DVec3::X));
    assert!((found - 700.0).abs() < 5.0, "{found:.0} m");
}

#[test]
fn a_sector_limits_the_watch() {
    let library = scouts();
    let sees = |angle: f64| {
        let a = angle.to_radians();
        sees(&library, "test:meadow", "", "test:watcher", "test:tank", [500.0 * a.sin(), 500.0 * a.cos()], DVec3::Z)
    };
    assert!(sees(0.0) && sees(28.0) && sees(-28.0) && !sees(32.0) && !sees(-32.0) && !sees(180.0));
}

#[test]
fn ridges_hide_vehicles_up_to_the_crest() {
    let library = scouts();
    // The scout looks from the south at a tank that comes over the hill from the north.
    let mut w = world_with(library, "test:hill", "");
    let eyes = stand(&mut w, "test:scout", BLUE, [0.0, -1600.0], DVec3::NEG_Z);
    let tank = stand(&mut w, "test:tank", RED, [0.0, 1000.0], DVec3::Z);
    let eye = w.get(eyes).unwrap().position + DVec3::Y * 1.4;
    let mut results = vec![];
    for north in (-1300..=900).rev().step_by(20) {
        w.put(tank, DVec3::new(0.0, w.terrain.surface(0.0, -north as f64) + 1.0, -north as f64), DVec3::ZERO);
        run(&mut w, 0.6, |_| {});
        let u = w.get(tank).unwrap();
        // Every half metre of the line to a point near the top of the turret.
        let top = u.place(DVec3::Y * (0.9 * 2.4 - 1.0));
        let steps = (eye.distance(top) * 2.0) as usize;
        let open = (1..steps).all(|i| {
            let p = eye.lerp(top, i as f64 / steps as f64);
            p.y > w.terrain.ground(p.x, p.z)
        });
        let seen = w.known(eyes).iter().any(|c| w.time() - c.seen < 0.55);
        assert!(!seen || open, "sees through the ground at {north} m");
        // At first only the turret is over the crest, which is too small to be recognized from afar.
        let near = u.position.distance(eye) < 1300.0;
        assert!(seen || !open || !near, "misses the tank at {north} m");
        results.push((open, seen));
    }
    assert!(results.iter().filter(|r| !r.0).count() > 20 && results.iter().filter(|r| r.1).count() > 20);
}

#[test]
fn nobody_notices_an_optic() {
    let library = scouts();
    let watched = |scout: &str| {
        let mut w = world_with(library.clone(), "test:meadow", "");
        let eyes = stand(&mut w, scout, BLUE, [0.0, 0.0], DVec3::NEG_Z);
        let target = stand(&mut w, "test:warned_tank", RED, [0.0, 800.0], DVec3::Z);
        run(&mut w, 2.0, |_| {});
        (w.known(eyes).len(), w.threats(target).len())
    };
    assert_eq!((watched("test:scout"), watched("test:radar_scout")), ((1, 0), (1, 1)));
}

#[test]
fn decoys_are_seen_only_by_name() {
    let library = scouts();
    let seen = |scout: &str| {
        let mut w = world_with(library.clone(), "test:meadow", "");
        let eyes = stand(&mut w, scout, BLUE, [0.0, 0.0], DVec3::NEG_Z);
        w.insert(&"test:puff".into(), RED, DVec3::new(0.0, 80.0, -100.0), DVec3::ZERO).unwrap();
        run(&mut w, 1.0, |_| {});
        w.known(eyes).len()
    };
    assert_eq!((seen("test:scout"), seen("test:chaff_scout")), (0, 1));
}

#[test]
fn sensors_report_shells_only_by_name() {
    let mut library = scouts();
    for class in ["shell", "missile"] {
        add_unit(&mut library, &format!("test:round_{class}"), &format!("name = 'Round'\nclass = '{class}'\nsize = '1m'\nsignature = {{ front = '1m2', side = '1m2', rear = '1m2' }}\nmotion = {{ type = 'missile', drag = 0, max_load = 0, lifetime = '30s' }}"));
    }
    for eyes in ["type = \"optic\", range = \"2km\"", "type = \"radar\", band = \"X\", range = \"2km\""] {
        let seen = |detects: &str, class: &str| {
            let mut library = library.clone();
            add_unit(&mut library, "test:watch", &SCOUT.replace("type = \"optic\", range = \"2km\"", &format!("{eyes}{detects}")));
            let mut w = world_with(library, "test:meadow", "");
            let watch = stand(&mut w, "test:watch", BLUE, [0.0, 0.0], DVec3::NEG_Z);
            w.insert(&format!("test:round_{class}").as_str().into(), RED, DVec3::new(0.0, 90.0, -150.0), DVec3::Y * 5.0).unwrap();
            run(&mut w, 1.0, |_| {});
            w.known(watch).len()
        };
        assert_eq!((seen("", "missile"), seen("", "shell")), (1, 0), "{eyes}");
        assert_eq!((seen(", detects = [\"missile\"]", "shell"), seen(", detects = [\"shell\"]", "shell")), (0, 1), "{eyes}");
    }
}

#[test]
fn an_optic_can_be_switched_off_and_leaves_out_friends() {
    let mut w = world_with(scouts(), "test:meadow", "");
    let eyes = stand(&mut w, "test:scout", BLUE, [0.0, 0.0], DVec3::NEG_Z);
    stand(&mut w, "test:tank", BLUE, [100.0, 500.0], DVec3::Z);
    stand(&mut w, "test:tank", None, [-100.0, 500.0], DVec3::Z);
    let hostile = |w: &World| w.known(eyes).iter().map(|c| c.hostile).collect::<Vec<_>>();
    w.step(&[kazakiri_sim::Command { unit: eyes, order: Order::Switch("eyes".into(), false) }]);
    run(&mut w, 2.0, |_| {});
    assert!(hostile(&w).is_empty());
    w.step(&[kazakiri_sim::Command { unit: eyes, order: Order::Switch("eyes".into(), true) }]);
    run(&mut w, 1.0, |_| {});
    assert_eq!(hostile(&w), [false], "the neutral tank and nobody else");
}

#[test]
fn directions_are_precise_and_distances_fair() {
    let mut w = world_with(scouts(), "test:meadow", "");
    let eyes = stand(&mut w, "test:scout", BLUE, [0.0, 0.0], DVec3::NEG_Z);
    let tank = stand(&mut w, "test:tank", RED, [0.0, 1500.0], DVec3::X);
    let (mut across, mut along, mut speed) = (0.0f64, 0.0f64, 0.0f64);
    run(&mut w, 5.0, |_| {});
    for _ in 0..100 {
        run(&mut w, 0.5, |_| {});
        let c: Contact = w.known(eyes)[0].clone();
        let miss = c.position - w.get(tank).unwrap().position;
        across = across.max(miss.x.abs().max(miss.y.abs()));
        along = along.max(miss.z.abs());
        speed = speed.max(c.velocity.length());
    }
    println!("{across:.2} m across, {along:.1} m along, {speed:.1} m/s");
    assert!(across < 1.5 && along > 1.0 && along < 15.0 && speed < 6.0);
}

#[test]
fn an_optic_of_a_building_without_a_mount_is_on_its_top() {
    let mut library = scouts();
    let post = "name = 'Post'\nclass = 'structure'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }\nmotion = { type = 'fixed', height = '4m', body = ['9m', '12m', '9m'] }\ncomponents.eyes = { type = 'optic', range = '2km' }\ncomponents.radar = { type = 'radar', band = 'X', range = '2km' }";
    add_unit(&mut library, "test:watchtower", post);
    let mut w = world_with(library, "test:meadow", "");
    let tower = stand(&mut w, "test:watchtower", BLUE, [0.0, 0.0], DVec3::NEG_Z);
    let height = |name: &str| w.get(tower).unwrap().muzzle(part(&w, tower, name)).0.y - w.terrain.ground(0.0, 0.0);
    assert!((height("eyes") - 12.0).abs() < 1e-6 && (height("radar") - 4.0).abs() < 1e-6);
}

#[test]
fn buildings_of_the_map_are_no_news() {
    let mut library = scouts();
    add_map(&mut library, "test:town", "name = 'Town'\nsize = '20km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '4km', height = '50m', blend = '1km' }\nground = { tree_line = '-1km' }\nobjects.hall = { unit = 'test:hall', at = [0, 300] }");
    let mut w = world_with(library, "test:town", "");
    let eyes = stand(&mut w, "test:scout", BLUE, [0.0, 0.0], DVec3::NEG_Z);
    let radar = stand(&mut w, "test:radar_scout", BLUE, [20.0, 0.0], DVec3::NEG_Z);
    run(&mut w, 2.0, |_| {});
    assert!(w.known(eyes).is_empty() && w.known(radar).is_empty());
    stand(&mut w, "test:hall", RED, [300.0, 0.0], DVec3::NEG_Z);
    run(&mut w, 2.0, |_| {});
    assert!(w.known(eyes).len() == 1 && w.known(radar).len() == 1, "one that belongs to an enemy is");
}

#[test]
fn others_hear_rarely_about_what_stands_still() {
    let reports = |speed: f64| {
        let mut w = world_with(scouts(), "test:meadow", "");
        stand(&mut w, "test:linked_scout", BLUE, [0.0, 0.0], DVec3::NEG_Z);
        let friend = stand(&mut w, "test:listener", BLUE, [100.0, 0.0], DVec3::NEG_Z);
        let tank = stand(&mut w, "test:tank", RED, [0.0, 900.0], DVec3::X);
        let mut times = std::collections::BTreeSet::new();
        run(&mut w, 15.0, |w| {
            let place = w.get(tank).unwrap().position;
            put(w, tank, place + DVec3::X * speed * STEP, DVec3::X * speed);
            times.extend(w.known(friend).iter().map(|c| c.seen.to_bits()));
        });
        // The contact never fades in between.
        assert_eq!(w.known(friend).len(), 1);
        times.len()
    };
    let (still, moving) = (reports(0.0), reports(5.0));
    assert!((4..=6).contains(&still) && moving > 20, "{still} reports about a standing tank, {moving} about a moving one");
}

#[test]
fn others_hear_at_once_of_a_remembered_target_that_comes_back() {
    let mut w = world_with(scouts(), "test:meadow", "");
    stand(&mut w, "test:linked_scout", BLUE, [0.0, 0.0], DVec3::NEG_Z);
    let friend = stand(&mut w, "test:listener", BLUE, [100.0, 0.0], DVec3::NEG_Z);
    let tank = stand(&mut w, "test:tank", RED, [0.0, 900.0], DVec3::X);
    run(&mut w, 2.0, |_| {});
    let place = w.get(tank).unwrap().position;
    // The tank comes back at different moments between two of the rare reports.
    for hidden in [9.3, 10.1, 10.9, 11.7] {
        run(&mut w, hidden, |w| put(w, tank, place + DVec3::X * 9000.0, DVec3::ZERO));
        let known = w.known(friend);
        assert!(known.len() == 1 && w.time() - known[0].seen > 8.0, "it is remembered");
        // The next look comes within half a second, and the report takes another one.
        run(&mut w, 1.7, |w| put(w, tank, place, DVec3::ZERO));
        assert!(w.time() - w.known(friend)[0].seen < 1.7, "{hidden} s");
    }
}

#[test]
fn sightings_are_shared_over_datalinks() {
    let mut w = world_with(scouts(), "test:ridge", "");
    let eyes = stand(&mut w, "test:linked_scout", BLUE, [0.0, 400.0], DVec3::NEG_Z);
    let friend = stand(&mut w, "test:listener", BLUE, [400.0, 300.0], DVec3::NEG_Z);
    stand(&mut w, "test:tank", RED, [0.0, 900.0], DVec3::X);
    run(&mut w, 0.9, |_| {});
    assert!(w.known(eyes).len() == 1 && w.known(friend).is_empty());
    run(&mut w, 0.4, |_| {});
    assert_eq!(w.known(friend).len(), 1);
    assert_eq!(w.picture(SideId(0)).contacts.len(), 1);
}
