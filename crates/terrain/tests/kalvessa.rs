//! What missions rely on at the island `std:kalvessa`: its harbor, beaches, level positions and hidden places.

use glam::{DVec2, DVec3};
use kazakiri_terrain::Terrain;
use kazakiri_testing::library;
use std::sync::LazyLock;

static ISLAND: LazyLock<Terrain> = LazyLock::new(|| {
    let library = library();
    Terrain::new(&library.maps[&"std:kalvessa".into()], &library).unwrap()
});

/// Point of the world for a place on the map.
fn on_map(east: f64, north: f64) -> DVec2 {
    DVec2::new(east, -north)
}

fn ground(p: DVec2) -> f64 {
    ISLAND.ground(p.x, p.y)
}

/// Whether no thing of the map stands within a distance.
fn is_free(p: DVec2, reach: f64) -> bool {
    let l = ISLAND.layout();
    l.things_near(p, reach).all(|t| l.solids(t).all(|s| s.distance(p) > reach))
}

/// Points along a line with a distance of 10 m.
fn line(from: DVec2, to: DVec2) -> impl Iterator<Item = DVec2> {
    let count = (from.distance(to) / 10.0).ceil() as usize;
    (0..=count).map(move |i| from.lerp(to, i as f64 / count as f64))
}

#[test]
fn large_ships_reach_the_quay_and_submarines_deep_water() {
    let (quay, entrance, sea) = (on_map(6470.0, 690.0), on_map(7420.0, 1000.0), on_map(9000.0, 1000.0));
    for side in [-60.0, 0.0, 60.0] {
        let aside = DVec2::new(0.0, side);
        for p in line(sea + aside, entrance + aside).chain(line(entrance + aside, quay + aside)) {
            assert!(ground(p) < -11.0 && is_free(p, 20.0), "the way into the harbor is {:.1} m deep at {p}", -ground(p));
        }
    }
    let deep = line(entrance, on_map(12_000.0, 1000.0)).find(|p| ground(*p) < -150.0).unwrap();
    println!("150 m of water begin {:.0} m from the quay", deep.distance(quay));
    assert!(deep.distance(quay) < 5000.0);
}

#[test]
fn landing_craft_find_beaches_with_a_road_behind() {
    let l = ISLAND.layout();
    // Middle of each beach, heading from the water to the land, and range of the slope.
    for (name, middle, heading, slopes) in [
        ("north", on_map(-950.0, 6420.0), 180f64, 0.04..0.08),
        ("west", on_map(-7718.0, -3753.0), 52.0, 0.12..0.2),
        ("south", on_map(250.0, -6725.0), 0.0, 0.05..0.12),
    ] {
        let (sin, cos) = heading.to_radians().sin_cos();
        let inland = DVec2::new(sin, -cos);
        for side in (-150..=150).step_by(25) {
            let place = |way: f64| middle + inland.perp() * side as f64 + inland * way;
            let way_to = |height: f64| (-120..200).map(f64::from).find(|w| ground(place(*w)) > height).unwrap();
            let (wet, dry) = (way_to(-2.0), way_to(2.0));
            let slope = 4.0 / (dry - wet);
            assert!(slopes.contains(&slope), "{name}, {side} m aside: the beach rises by {:.0} %", slope * 100.0);
            for way in (10..=110).step_by(10) {
                let p = place(dry + way as f64);
                let normal = ISLAND.normal(p.x, p.y);
                assert!(normal.y > 0.985, "{name}, {side} m aside: steep {way} m behind the sand");
            }
        }
        let clear = (0..=100).step_by(5).flat_map(|w| (-150..=150).step_by(5).map(move |s| (s, w)));
        let blocked = clear.filter(|(s, w)| !is_free(middle + inland.perp() * *s as f64 + inland * *w as f64, 2.0)).count();
        assert!(blocked < 40, "{name}: {blocked} of 1281 places behind the water are blocked");
        let road = l.roads.iter().flat_map(|r| &r.points).map(|p| DVec2::new(p.at.x, p.at.z).distance(middle)).fold(f64::MAX, f64::min);
        println!("{name}: {blocked} places are blocked, and the next road is {road:.0} m away");
        assert!(road < 350.0);
    }
}

#[test]
fn batteries_find_level_places_near_each_other() {
    let positions = [
        [780.0, -5700.0],
        [-680.0, -2860.0],
        [3540.0, -2180.0],
        [-840.0, -1460.0],
        [-2990.0, -1000.0],
        [-50.0, 6060.0],
        [2260.0, 7290.0],
        [3560.0, 5700.0],
        [-2580.0, -4940.0],
        [2220.0, -4720.0],
        [1420.0, 7045.0],
        [-3720.0, 6300.0],
        [-4540.0, 6360.0],
        [-5080.0, 5480.0],
    ]
    .map(|[east, north]| on_map(east, north));
    for middle in positions {
        let heights: Vec<f64> = (-30..=30).step_by(6).flat_map(|x| (-30..=30).step_by(6).map(move |z| DVec2::new(x as f64, z as f64))).filter(|p| p.length() <= 30.0).map(|p| ground(middle + p)).collect();
        let (low, high) = heights.iter().fold((f64::MAX, f64::MIN), |(low, high), h| (low.min(*h), high.max(*h)));
        assert!(high - low < 1.0, "the position at {middle} is uneven by {:.1} m", high - low);
        assert!(positions.iter().filter(|p| p.distance(middle) < 5000.0).count() > 2, "the position at {middle} is alone");
    }
}

#[test]
fn helicopters_hide_behind_ridges_beside_roads() {
    let l = ISLAND.layout();
    for (road, east, north) in [("southeast", 4500.0, -2800.0), ("valley", 4300.0, 1700.0), ("western_plain", -6700.0, 1900.0), ("middle", 1100.0, 100.0)] {
        let road = l.roads.iter().find(|r| r.name == road).unwrap();
        // Metres of the road that a machine sees within the reach of its missiles.
        let seen = |place: DVec2, height: f64| -> f64 {
            let eye = DVec3::new(place.x, ground(place) + height, place.y);
            let pieces = road.points.windows(2).filter(|w| (800.0..4000.0).contains(&w[0].at.distance(eye)) && !ISLAND.blocks(eye, w[0].at + DVec3::Y * 2.0));
            pieces.map(|w| w[1].way - w[0].way).sum()
        };
        let places = (-6..=6).flat_map(|x| (-6..=6).map(move |z| on_map(east, north) + DVec2::new(x as f64, z as f64) * 100.0));
        let gentle = |p: &DVec2| ISLAND.normal(p.x, p.y).y > 0.96 && is_free(*p, 8.0);
        let hidden: Vec<(DVec2, f64)> = places.filter(gentle).filter(|p| seen(*p, 3.0) == 0.0).map(|p| (p, seen(p, 20.0))).collect();
        let (best, length) = hidden.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        println!("{}: {} hidden places, and {length:.0} m of the road are seen from 20 m above {best}", road.name, hidden.len());
        assert!(length > 500.0);
    }
}

#[test]
fn towns_and_roads_fill_the_island() {
    let l = ISLAND.layout();
    assert_eq!(l.remarks, []);
    let land = (-240..240).flat_map(|x| (-240..240).map(move |z| DVec2::new(x as f64, z as f64) * 50.0)).filter(|p| ground(*p) > 0.0).count() as f64 / 400.0;
    // Lanes are dirt tracks, and streets have the name of their town before their own.
    let length = |wanted: &dyn Fn(&str, &str) -> bool| l.roads.iter().filter(|r| wanted(&r.name, &l.surfaces[r.surface].id.0)).map(|r| r.length()).sum::<f64>() / 1000.0;
    let roads = length(&|name, surface| !name.contains('.') && surface != "std:dirt_track");
    let lanes = length(&|name, surface| !name.contains('.') && surface == "std:dirt_track");
    let is_house = |id: &str| ["townhouse_", "cottage_", "villa", "shop"].iter().any(|kind| id.starts_with(&format!("std:{kind}")));
    let houses = l.things.iter().filter(|t| is_house(&l.props[t.prop].id.0)).count();
    println!("{land:.0} km2 of land, {roads:.0} km of roads, {lanes:.0} km of lanes, {houses} houses, {} things", l.things.len());
    assert!((180.0..220.0).contains(&land) && roads > 100.0 && houses > 2600);
}
