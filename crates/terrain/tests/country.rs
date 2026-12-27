//! Towns, farmland and searched roads of the map `test:country`.

use glam::{DVec2, DVec3};
use kazakiri_data::Map;
use kazakiri_data::pack::Entry;
use kazakiri_terrain::layout::{Region, Solid, Thing};
use kazakiri_terrain::{Layout, Terrain};
use kazakiri_testing::library;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

static COUNTRY: LazyLock<Terrain> = LazyLock::new(|| changed(|_| {}).unwrap());

fn changed(change: impl Fn(&mut Map)) -> anyhow::Result<Terrain> {
    let library = library();
    let original = &library.maps[&"test:country".into()];
    let mut map = (*original.value).clone();
    change(&mut map);
    Terrain::new(&Entry { value: Arc::new(map), folder: original.folder.clone() }, &library)
}

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

fn things<'a>(l: &'a Layout, prop: &'a str) -> impl Iterator<Item = &'a Thing> {
    l.things.iter().filter(move |t| l.props[t.prop].id.0 == prop)
}

fn is_house(l: &Layout, t: &Thing) -> bool {
    ["test:cottage", "test:row_house", "test:school"].contains(&l.props[t.prop].id.0.as_str())
}

/// Corners of a solid part and points between them.
fn rim(s: &Solid, margin: f64) -> Vec<DVec2> {
    let right = s.ahead.perp();
    let half = s.half - margin;
    (-4..=4).flat_map(|i| (-4..=4).map(move |k| [i as f64 / 4.0, k as f64 / 4.0])).map(|[x, y]| s.center + right * half.x * x + s.ahead * half.y * y).collect()
}

const MARKET: DVec2 = DVec2::new(-1500.0, 500.0);
const HILL: DVec2 = DVec2::new(1900.0, -900.0);

#[test]
fn towns_have_the_wanted_houses() {
    let l = COUNTRY.layout();
    assert_eq!(l.remarks, []);
    for (center, radius, count) in [(MARKET, 450.0, 160), (HILL, 250.0, 30)] {
        let near = |kind: &str| things(l, kind).filter(|t| flat(t.at).distance(center) < radius + 30.0).count();
        let houses = [near("test:cottage"), near("test:row_house"), near("test:school")];
        // One school stands on the square, and another one belongs to the houses.
        assert_eq!((houses.iter().sum::<usize>(), houses[2]), (count + 1, 2), "{houses:?}");
        assert!(houses[0] > count / 4 && houses[1] > 0, "{houses:?}");
    }
    // Rows stand in the middle, and cottages farther out.
    let mean = |kind: &str| {
        let all: Vec<f64> = things(l, kind).map(|t| flat(t.at).distance(MARKET)).filter(|d| *d < 480.0).collect();
        all.iter().sum::<f64>() / all.len() as f64
    };
    assert!(mean("test:cottage") > 1.5 * mean("test:row_house"));
}

#[test]
fn squares_of_towns_are_level() {
    let library = library();
    // A town on the side of a wide hill, whose square has level ground or none.
    let text = "name = 'Hill'\nsize = '10km'\nlayers.hill = { type = 'plateau', at = [0, 0], radius = '100m', height = '60m', blend = '2500m' }\nroads.r = { surface = 'test:street', through = [[1200, -600], [1200, 600]] }\ntowns.t = { name = 'T', at = [1200, 0], radius = '300m', houses = 20, style = 'test:market_town' }";
    let ground = |library: &kazakiri_data::Library| {
        let t = Terrain::new(&kazakiri_testing::entry::<Map>(text), library).unwrap();
        let square = t.layout().patches.iter().find(|p| t.layout().surfaces[p.surface].id.0 == "std:main_road").unwrap_or_else(|| panic!("the town has no square: {:?}", t.layout().remarks)).clone();
        let heights: Vec<f64> = (0..400).map(|i| square.low + (square.high - square.low) * DVec2::new((i % 20) as f64, (i / 20) as f64) / 19.0).filter(|p| square.contains(*p)).map(|p| t.ground(p.x, p.y)).collect();
        heights.iter().copied().fold(f64::MIN, f64::max) - heights.iter().copied().fold(f64::MAX, f64::min)
    };
    let mut rough = library.clone();
    let market = rough.compositions.get_mut(&"test:market".into()).unwrap();
    Arc::make_mut(&mut market.value).pad = None;
    let (level, slope) = (ground(&library), ground(&rough));
    assert!(level < 0.5 * slope && slope > 0.2, "the ground differs by {level:.2} m on the square and by {slope:.2} m without its level ground");
}

#[test]
fn nothing_overlaps_or_stands_on_roads() {
    let l = COUNTRY.layout();
    let mut houses = 0;
    for t in &l.things {
        let (own, kind) = (is_house(l, t), l.props[t.prop].id.0.as_str());
        houses += own as usize;
        for s in l.solids(t) {
            for p in rim(&s, 0.35) {
                // Lamps and cars may stand on the shoulders.
                let on = l.road_at(p, 0.0);
                assert!(on.is_none_or(|on| !own && on.offset.abs() > l.roads[on.road].half - 0.2), "{kind} at {:.0} stands on {}", t.at, on.map_or("", |on| &l.roads[on.road].name));
                if own {
                    let inside = |o: &Thing| o.id != t.id && l.solids(o).any(|s| s.distance(p) == 0.0);
                    let other = l.things_near(p, 0.0).find(|o| inside(o));
                    assert!(other.is_none(), "{kind} at {:.0} and {} at {:.0} overlap", t.at, other.map_or("", |o| &l.props[o.prop].id.0), other.map_or(DVec3::ZERO, |o| o.at));
                }
            }
        }
    }
    assert_eq!(houses, 192);
}

#[test]
fn houses_stand_firmly_and_look_at_a_street() {
    let l = COUNTRY.layout();
    let mut headings = vec![];
    for t in l.things.iter().filter(|t| is_house(l, t)) {
        for s in l.solids(t) {
            for p in rim(&s, 0.0) {
                let ground = COUNTRY.ground(p.x, p.y);
                assert!((t.at.y - 1.0..t.at.y + 1.9).contains(&ground), "a house at {:.0} floats or is buried: {ground:.1}", t.at);
            }
        }
        // On the way ahead of the door, a road comes before anything else.
        let ahead = flat(t.attitude() * DVec3::NEG_Z);
        let found = (0..30).map(|i| flat(t.at) + ahead * i as f64).find_map(|p| l.road_at(p, 0.0));
        let on_square = l.patches.iter().any(|patch| l.surfaces[patch.surface].id.0 == "std:main_road" && patch.contains(flat(t.at)));
        assert!(found.is_some() || on_square, "{} at {:.0} looks away from the streets", l.props[t.prop].id, t.at);
        headings.push((t.heading.to_degrees().rem_euclid(360.0) / 10.0) as i32);
    }
    // Houses look into many directions.
    headings.sort();
    headings.dedup();
    assert!(headings.len() > 15, "{headings:?}");
}

#[test]
fn streets_are_joined_to_the_roads() {
    let l = COUNTRY.layout();
    let streets: Vec<usize> = (0..l.roads.len()).filter(|i| l.roads[*i].name.starts_with("market.")).collect();
    assert!(streets.len() > 8);
    // From every street, crossings lead to the main road.
    let main = l.roads.iter().position(|r| r.name == "main").unwrap();
    let mut reached = vec![main];
    let mut open = vec![main];
    while let Some(road) = open.pop() {
        for arm in l.crossings.iter().filter(|c| c.arms.iter().any(|a| a.road == road)).flat_map(|c| &c.arms) {
            if !reached.contains(&arm.road) {
                reached.push(arm.road);
                open.push(arm.road);
            }
        }
    }
    let lost: Vec<&str> = streets.iter().filter(|s| !reached.contains(s)).map(|s| l.roads[*s].name.as_str()).collect();
    assert!(lost.is_empty(), "{lost:?}");
}

#[test]
fn plots_have_what_their_style_asks_for() {
    let l = COUNTRY.layout();
    let count = |kind: &str| things(l, kind).filter(|t| flat(t.at).distance(MARKET) < 480.0).count();
    let cottages = count("test:cottage");
    assert!(count("test:lamp") > 15, "{} lamps", count("test:lamp"));
    let yards: Vec<_> = l.patches.iter().filter(|p| l.surfaces[p.surface].id.0 == "test:soil").collect();
    // Six of ten plots have a fence, and only these have a yard.
    let share = yards.len() as f64 / cottages as f64;
    assert!((0.4..0.75).contains(&share), "{} yards for {cottages} cottages", yards.len());
    // There is not always room for a fence beside the house.
    let fenced = yards.iter().filter(|y| things(l, "test:hedge").filter(|t| y.contains(flat(t.at))).count() > 3).count() as f64 / yards.len() as f64;
    assert!(fenced > 0.6, "{:.0}% of the yards are fenced", 100.0 * fenced);
    let on_plots = things(l, "test:car").filter(|t| yards.iter().any(|y| y.contains(flat(t.at)))).count();
    let parked = things(l, "test:car").filter(|t| l.road_at(flat(t.at), 2.0).is_some()).count();
    // Many front yards are too small for a car.
    assert!(on_plots > cottages / 8 && parked > cottages / 5, "{on_plots} cars on plots and {parked} beside streets for {cottages} cottages");
    // Wires hang between the poles in the outer part.
    assert!(l.wires.len() > 20 && l.wires.iter().all(|w| w.from.distance(w.to) < 160.0));
    let tree = l.plants.iter().position(|p| p.id.0 == "test:tree").unwrap();
    let garden = |t: &&kazakiri_terrain::Tree| t.plant == tree && l.patches.iter().any(|p| l.surfaces[p.surface].id.0 == "test:soil" && p.contains(flat(t.foot)));
    let groves = (-31..-16).flat_map(|x| (0..15).map(move |z| [x, z]));
    let trees: Vec<_> = groves.flat_map(|g| COUNTRY.grove(g, 1.0)).collect();
    assert!(trees.iter().filter(garden).count() > yards.len() / 2, "{} trees in {} yards", trees.iter().filter(garden).count(), yards.len());
}

#[test]
fn fields_fill_the_farmland_between_roads_and_houses() {
    let l = COUNTRY.layout();
    let fields: Vec<_> = l.patches.iter().filter(|p| ["test:wheat", "test:orchard"].contains(&l.surfaces[p.surface].id.0.as_str())).collect();
    let area = |p: &kazakiri_terrain::layout::Patch| (0..p.outline.len()).map(|i| p.outline[i].perp_dot(p.outline[(i + 1) % p.outline.len()])).sum::<f64>() / 2.0;
    let whole: f64 = fields.iter().map(|p| area(p)).sum();
    let circle = 1300f64.powi(2) * std::f64::consts::PI;
    assert!(whole > 0.5 * circle, "{} fields cover {:.0}% of the farmland", fields.len(), 100.0 * whole / circle);
    assert!((0.3..1.6).contains(&(whole / fields.len() as f64 / (60.0 * 120.0))), "a field has {:.0} m2", whole / fields.len() as f64);
    for f in &fields {
        let middle = f.outline.iter().sum::<DVec2>() / f.outline.len() as f64;
        for p in f.outline.iter().map(|c| c.lerp(middle, 0.02)) {
            assert!(l.road_at(p, 0.5).is_none(), "a field lies on a road at {p:.0}");
            assert!(!l.things_near(p, 0.0).any(|t| is_house(l, t) && l.solids(t).any(|s| s.distance(p) == 0.0)));
            // Fields do not overlap each other.
            assert_eq!(l.patches_in(p, p).filter(|(_, o)| o.contains(p)).count(), 1, "{p:.0}");
        }
    }
    // Rows on slopes follow the lines of equal height, and terraces do so as well.
    for f in fields.iter().filter(|f| l.surfaces[f.surface].id.0 == "test:orchard") {
        let middle = f.outline.iter().sum::<DVec2>() / f.outline.len() as f64;
        let slope = COUNTRY.slope(middle);
        assert!(slope.length() < 0.12 || slope.normalize().dot(f.along).abs() < 0.5, "rows run uphill at {middle:.0}");
    }
    let borders = things(l, "test:wall").filter(|t| flat(t.at).distance(MARKET) < 1300.0).count();
    assert!(borders > 300, "{borders} pieces of walls");
    assert!(things(l, "test:car").filter(|t| fields.iter().any(|f| f.contains(flat(t.at)))).count() > 50, "bales lie on the fields");
}

#[test]
fn orchards_stand_in_rows_on_their_fields() {
    let l = COUNTRY.layout();
    let conifer = l.plants.iter().position(|p| p.id.0 == "std:conifer").unwrap();
    let mut trees: BTreeMap<usize, Vec<DVec3>> = BTreeMap::new();
    let groves = (-45..-2).flat_map(|x| (-13..29).map(move |z| [x, z]));
    for t in groves.flat_map(|g| COUNTRY.grove(g, 1.0)).filter(|t| t.plant == conifer) {
        let field = l.patches.iter().position(|p| p.contains(flat(t.foot))).expect("a tree stands beside its field");
        assert_eq!(l.surfaces[l.patches[field].surface].id.0, "test:orchard");
        assert!((DVec2::new(t.heading.sin(), -t.heading.cos()) - l.patches[field].along).length() < 1e-9);
        trees.entry(field).or_default().push(t.foot);
    }
    assert!(trees.len() > 10);
    for (field, all) in trees {
        let (along, across) = (l.patches[field].along, l.patches[field].along.perp());
        // Differences between any two trees are whole numbers of steps.
        for t in &all {
            let line = flat(*t) - flat(all[0]);
            for (axis, step) in [(across, 10.0), (along, 8.0)] {
                let steps = line.dot(axis) / step;
                assert!((steps - steps.round()).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn roads_search_a_way_that_trucks_can_drive() {
    let l = COUNTRY.layout();
    let main = l.roads.iter().find(|r| r.name == "main").unwrap();
    let ground = |p: DVec2| COUNTRY.ground(p.x, p.y);
    let straight = MARKET.distance(HILL);
    assert!((1.05..2.2).contains(&(main.length() / straight)), "{:.0} m instead of {straight:.0} m", main.length());
    // 180 m higher, and nowhere much steeper than its surface allows.
    assert!(ground(HILL) - ground(MARKET) > 150.0);
    for w in main.points.windows(2) {
        let way = w[1].way - w[0].way;
        assert!((w[1].at.y - w[0].at.y).abs() <= 1.4 * 5f64.to_radians().tan() * way + 1e-9);
    }
    let points: Vec<DVec2> = main.points.iter().map(|p| flat(p.at)).collect();
    let sharpest = points.windows(3).map(|w| (w[1] - w[0]).angle_to(w[2] - w[1]).abs() / (w[0].distance(w[2]) / 2.0)).fold(0.0, f64::max);
    assert!(sharpest < 1.0 / 7.0, "a bend has a radius of {:.0} m", 1.0 / sharpest);
}

#[test]
fn roads_have_poles_and_trees_beside_them() {
    let l = COUNTRY.layout();
    let main = l.roads.iter().find(|r| r.name == "main").unwrap();
    let beside = |p: DVec2| l.road_at(p, 9.0).filter(|on| l.roads[on.road].name == "main").map(|on| on.offset.signum());
    let poles: Vec<f64> = things(l, "test:pole").filter(|t| flat(t.at).distance(MARKET) > 500.0 && flat(t.at).distance(HILL) > 300.0).filter_map(|t| beside(flat(t.at))).collect();
    assert!(poles.len() > 20 && poles.iter().all(|side| *side == 1.0), "{} poles", poles.len());
    let tree = l.plants.iter().position(|p| p.id.0 == "test:tree").unwrap();
    let groves = (-24..30).flat_map(|x| (-20..10).map(move |z| [x, z]));
    let trees: Vec<_> = groves.flat_map(|g| COUNTRY.grove(g, 1.0)).filter(|t| t.plant == tree).filter_map(|t| beside(flat(t.foot))).collect();
    assert!(trees.iter().filter(|side| **side == -1.0).count() > 80 && trees.len() as f64 > main.length() / 40.0, "{} trees", trees.len());
}

#[test]
fn guard_rails_stand_where_the_ground_falls_away() {
    let l = COUNTRY.layout();
    let north = l.roads.iter().find(|r| r.name == "north").unwrap();
    let rails: Vec<_> = things(l, "test:wall").filter_map(|t| l.road_at(flat(t.at), 0.6).filter(|on| l.roads[on.road].name == "north").map(|on| (t, on))).filter(|(_, on)| (on.offset.abs() - north.half - north.shoulder - 0.25).abs() < 0.3).collect();
    for (t, on) in &rails {
        let away = flat(t.attitude() * DVec3::NEG_X);
        let p = flat(t.at) + away * 7.0;
        assert!(l.road_at(p, 0.0).is_none() && COUNTRY.ground(p.x, p.y) < on.height - 0.8, "the rail at {:.0} has its road on the left", t.at);
    }
}

#[test]
fn avenues_leave_the_plots_free() {
    let l = COUNTRY.layout();
    let yards: Vec<_> = l.patches.iter().filter(|p| l.surfaces[p.surface].id.0 == "test:soil").collect();
    // Poles of the town stand closer to the road than those of the road itself.
    let main = l.roads.iter().position(|r| r.name == "main").unwrap();
    let edge = l.roads[main].half + l.roads[main].shoulder;
    let poles: Vec<_> = things(l, "test:pole").filter(|t| l.road_at(flat(t.at), 6.0).is_some_and(|on| on.road == main && on.offset.abs() > edge + 1.5)).collect();
    assert!(poles.len() > 10, "{} poles", poles.len());
    assert!(poles.iter().all(|t| !yards.iter().any(|y| y.contains(flat(t.at)))));
}

#[test]
fn a_change_in_one_town_leaves_the_other_alone() {
    let more = changed(|m| m.towns["market"].houses = 100).unwrap();
    let hill = |t: &Terrain| -> Vec<DVec3> { t.layout().things.iter().filter(|t| flat(t.at).distance(HILL) < 260.0).map(|t| t.at).collect() };
    let (before, after) = (hill(&COUNTRY), hill(&more));
    // Poles along the road between the towns move by the little that the crossings at its other end change its length.
    let changed = before.iter().filter(|t| after.iter().all(|o| o.distance(**t) > 2.0)).count();
    assert!(before.len() > 100 && changed == 0, "{changed} of {} things have moved", before.len());
}

#[test]
fn towns_without_room_are_remarked() {
    let crowded = changed(|m| m.towns["hill"].houses = 900).unwrap();
    let remarks: Vec<String> = crowded.layout().remarks.iter().map(|r| format!("{}: {}", r.item, r.message)).collect();
    assert!(remarks.len() == 1 && remarks[0].starts_with("towns.hill.houses: only ") && remarks[0].contains("of 900 houses find a place within 250m"), "{remarks:?}");
}

#[test]
fn things_in_the_way_and_sharp_bends_are_remarked() {
    let l = changed(|m| {
        let mut house = library().maps[&"test:grounds".into()].value.objects["house"].clone();
        let road = &COUNTRY.layout().roads.iter().find(|r| r.name == "north").unwrap().points[30];
        (house.at.east, house.at.north) = (road.at.x, -road.at.z);
        m.objects.insert("shed".into(), house);
        let mut bend = m.roads["north"].clone();
        let point = |east: f64, north: f64| kazakiri_data::quantity::Point { east, north };
        bend.through = vec![point(0.0, -1500.0), point(200.0, -1500.0), point(200.0, -1505.0), point(0.0, -1505.0)];
        m.roads.insert("bend".into(), bend);
    })
    .unwrap();
    let remarks: Vec<String> = l.layout().remarks.iter().map(|r| format!("{}: {}", r.item, r.message)).collect();
    assert!(remarks.iter().any(|r| r.starts_with("objects.shed.at: \"std:house_2\" stands on a road")), "{remarks:?}");
    assert!(remarks.iter().any(|r| r.starts_with("roads.bend.through: the road turns with a radius of")), "{remarks:?}");
}

#[test]
fn town_ground_displaces_the_farmland() {
    let l = COUNTRY.layout();
    let cover = l.covers.iter().find(|c| c.name == "market").unwrap();
    assert!(matches!(&cover.region, Region::Outline(o) if o.len() > 4) && cover.share(MARKET) == 1.0);
    let edge = l.surface_at(MARKET + DVec2::new(0.0, 1250.0)).map(|s| l.surfaces[s].id.0.as_str());
    assert!(["test:farmland", "test:wheat", "test:orchard"].map(Some).contains(&edge));
}
