//! What lies and stands on the ground of the small map with one of everything, and of variants of it.

use glam::{DVec2, DVec3};
use kazakiri_data::pack::Entry;
use kazakiri_data::{Library, Map};
use kazakiri_terrain::layout::{NameKind, Road, Thing};
use kazakiri_terrain::noise::Dice;
use kazakiri_terrain::{Layout, Terrain};
use kazakiri_testing::{entry, library};
use std::sync::Arc;

fn grounds() -> Terrain {
    let library = library();
    Terrain::new(&library.maps[&"test:grounds".into()], &library).unwrap()
}

/// The same map after a change.
fn changed(change: impl Fn(&mut Map)) -> anyhow::Result<Terrain> {
    let library = library();
    let original = &library.maps[&"test:grounds".into()];
    let mut map = (*original.value).clone();
    change(&mut map);
    Terrain::new(&Entry { value: Arc::new(map), folder: original.folder.clone() }, &library)
}

/// World place of a position on the map.
fn at(east: f64, north: f64) -> DVec2 {
    DVec2::new(east, -north)
}

fn flat(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

fn ground(t: &Terrain, p: DVec2) -> f64 {
    t.ground(p.x, p.y)
}

fn road<'a>(l: &'a Layout, name: &str) -> &'a Road {
    l.roads.iter().find(|r| r.name == name).unwrap()
}

fn things<'a>(l: &'a Layout, prop: &'a str) -> impl Iterator<Item = &'a Thing> {
    l.things.iter().filter(move |t| l.props[t.prop].id.0 == prop)
}

/// Places along a road every few metres, each with the height of the road, the direction to the right and the way.
fn along(road: &Road) -> Vec<(DVec2, f64, DVec2, f64)> {
    let pieces = road.points.windows(2);
    let parts = pieces.flat_map(|w| {
        let count = (w[1].way - w[0].way).ceil() as usize;
        (0..count).map(move |i| {
            let p = w[0].at.lerp(w[1].at, i as f64 / count as f64);
            (flat(p), p.y, (flat(w[1].at) - flat(w[0].at)).normalize().perp(), w[0].way + (w[1].way - w[0].way) * i as f64 / count as f64)
        })
    });
    parts.collect()
}

#[test]
fn roads_lead_through_their_points_and_meet_at_crossings() {
    let t = grounds();
    let l = t.layout();
    let names: Vec<&str> = l.roads.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["across", "branch", "main"], "the widest comes last");
    let main = road(l, "main");
    for p in [at(-1500.0, -300.0), at(-700.0, 100.0), at(0.0, 0.0), at(900.0, 300.0), at(2400.0, 1300.0)] {
        assert!(along(main).iter().any(|(q, ..)| q.distance(p) < 1.0), "{p}");
    }
    // Bends are smooth: neighbouring pieces turn a little only.
    let turn = main.points.windows(3).map(|w| (flat(w[1].at) - flat(w[0].at)).angle_to(flat(w[2].at) - flat(w[1].at)).abs()).fold(0.0, f64::max);
    assert!(turn < 0.2, "{turn}");
    let mut arms: Vec<usize> = l.crossings.iter().map(|c| c.arms.len()).collect();
    arms.sort();
    assert_eq!(arms, [3, 4]);
    for c in &l.crossings {
        for arm in &c.arms {
            let r = &l.roads[arm.road];
            assert!(r.points.iter().any(|p| p.way == arm.way && flat(p.at) == flat(c.at) && p.at.y == c.at.y), "{} at {}", r.name, arm.way);
            let ahead = flat(c.at) + arm.away * (c.radius + 3.0);
            assert!(l.road_at(ahead, 1.0).is_some(), "an arm leads along its road");
        }
        for i in 0..40 {
            let p = flat(c.at) + DVec2::from_angle(i as f64) * c.radius * (i % 5) as f64 / 5.0;
            if l.road_at(p, 0.0).is_some() {
                assert!((ground(&t, p) - c.at.y).abs() < 0.01, "the ground is level at a crossing");
            }
        }
    }
    // The branch was written 11 m beside the main road.
    let start = flat(road(l, "branch").points[0].at);
    assert!(along(main).iter().map(|(q, ..)| q.distance(start)).fold(f64::INFINITY, f64::min) < 0.5);
}

#[test]
fn vehicles_can_follow_the_ground_of_roads() {
    let (t, bare) = (grounds(), changed(|m| m.roads.clear()).unwrap());
    let l = t.layout();
    let mut moved = 0.0f64;
    for r in &l.roads {
        let steepest = l.surfaces[r.surface].value.road.as_ref().unwrap().steepest.tan();
        for w in along(r).windows(2) {
            let ((p, height, right, way), (q, next, ..)) = (w[0], w[1]);
            assert!((ground(&t, p) - height).abs() < 0.02, "{} at {way:.0}: {:.2} instead of {height:.2}", r.name, ground(&t, p));
            assert!((next - height).abs() <= 1.4 * steepest * p.distance(q) + 1e-9, "{} climbs too steeply at {way:.0}", r.name);
            // The road is level from edge to edge, unless another one passes.
            let alone = l.crossings.iter().all(|c| flat(c.at).distance(p) > c.radius + 50.0);
            for side in [-1.0, 1.0].iter().filter(|_| alone) {
                let edge = p + right * *side * (r.half + r.shoulder) * 0.98;
                assert!((ground(&t, edge) - height).abs() < 0.12, "{} at {way:.0} is slanted by {:.2} m", r.name, ground(&t, edge) - height);
                // In a bend, the ways of the edges are a little longer or shorter than that of the middle.
                let on = l.road_at(edge, 0.0).unwrap_or_else(|| panic!("{} at {way:.0} has no edge", r.name));
                assert!((on.offset - side * (r.half + r.shoulder) * 0.98).abs() < 0.15 && (on.way - way).abs() < 1.5 && (on.height - height).abs() < 0.12, "{} at {way:.0}: {on:?}", r.name);
            }
            // Banks lead back to the natural ground without a step.
            let bank: Vec<f64> = (0..400).map(|i| ground(&t, p + right * i as f64 * 0.1)).collect();
            assert!(bank.windows(2).all(|w| (w[1] - w[0]).abs() < 0.15), "step beside {} at {way:.0}", r.name);
            moved = moved.max((ground(&bare, p) - height).abs());
        }
    }
    assert!(moved > 1.0, "the hills are only cut by {moved:.1} m");
}

#[test]
fn strips_of_roads_have_neither_gaps_nor_overlaps() {
    let t = grounds();
    for r in &t.layout().roads {
        for piece in 0..r.points.len() - 1 {
            let [a, b, c, d] = r.strip(piece, -r.half, r.half).map(flat);
            let area: f64 = [a, b, c, d].iter().zip([b, c, d, a]).map(|(p, q)| p.perp_dot(q)).sum::<f64>() / 2.0;
            assert!(area > 0.0 && ((b - a).length() * 0.5..(b - a).length() * 1.5).contains(&(area / (2.0 * r.half))));
            if piece + 2 < r.points.len() {
                let next = r.strip(piece + 1, -r.half, r.half).map(flat);
                assert!(next[0] == b && next[3] == c);
            }
        }
    }
}

#[test]
fn lines_put_pieces_end_to_end_and_leave_gaps_for_roads() {
    let t = grounds();
    let l = t.layout();
    let wall: Vec<&Thing> = things(l, "test:wall").filter(|w| w.at.x < 0.0).collect();
    let ends = |w: &Thing| [w.place(DVec3::Z * 4.5), w.place(DVec3::NEG_Z * 4.5)];
    let mut gaps = 0;
    for w in wall.windows(2) {
        let (end, start) = (ends(w[0])[1], ends(w[1])[0]);
        if end.distance(start) > 0.01 {
            gaps += 1;
            assert!(l.road_at(flat(end.lerp(start, 0.5)), 5.0).is_some() && end.distance(start) < 40.0);
        }
    }
    assert_eq!(gaps, 1, "the wall crosses one road");
    // The first part runs to the north, so that its right side faces the east.
    assert!((wall[0].attitude() * DVec3::X).distance(DVec3::X) < 1e-6);
    // Every end stands on the ground, also on slopes.
    for w in wall.iter().copied().chain(things(l, "test:hedge")).filter(|w| l.props[w.prop].id.0 == "test:wall") {
        assert!(ends(w).iter().all(|e| (e.y - ground(&t, flat(*e))).abs() < 0.01));
    }
    let hedge: Vec<&Thing> = things(l, "test:hedge").collect();
    let whole: f64 = hedge.iter().map(|h| 4.0 * h.scale.z * flat(h.attitude() * DVec3::NEG_Z).length()).sum();
    assert!((whole - at(1200.0, 200.0).distance(at(1500.0, 500.0))).abs() < 0.01 && hedge.iter().any(|h| h.lean.x.abs() > 0.02));
}

#[test]
fn poles_stand_apart_with_wires_between_them() {
    let t = grounds();
    let l = t.layout();
    let poles: Vec<&Thing> = things(l, "test:pole").collect();
    assert!(poles.len() > 25 && poles.iter().all(|p| p.at.y == ground(&t, flat(p.at)) && l.road_at(flat(p.at), 0.0).is_none()));
    assert_eq!(l.wires.len(), 2 * (poles.len() - 1));
    let step = |w: &[&Thing]| flat(w[0].at).distance(flat(w[1].at));
    // One step is twice as long where a pole would stand on a road.
    assert!(poles.windows(2).all(|w| (45.0..52.0).contains(&step(w)) || (90.0..104.0).contains(&step(w))));
    for (i, w) in poles.windows(2).enumerate() {
        for (k, x) in [-1.5, 1.5].into_iter().enumerate() {
            let wire = &l.wires[2 * i + k];
            let point = DVec3::new(x, 8.5, 0.0);
            assert!(wire.from.distance(w[0].place(point)) < 1e-9 && wire.to.distance(w[1].place(point)) < 1e-9 && wire.sag > 0.5);
        }
    }
}

#[test]
fn groups_stand_on_level_ground_and_turn_with_their_heading() {
    let t = grounds();
    let l = t.layout();
    let center = at(1900.0, 600.0);
    let level = ground(&t, center);
    assert!((0..200).map(|i| center + DVec2::from_angle(i as f64) * 35.0 * (i % 10) as f64 / 10.0).all(|p| (ground(&t, p) - level).abs() < 1e-9));
    let (sin, cos) = 30f64.to_radians().sin_cos();
    // Twelve metres to the left of a group that looks toward 30 degrees.
    let left = things(l, "std:house_1").find(|h| flat(h.at).distance(center) < 40.0).unwrap();
    assert!(left.at.distance(DVec3::new(center.x - 12.0 * cos, level, center.y - 12.0 * sin)) < 1e-9);
    // It looks to the right, toward the other house.
    let right = things(l, "std:house_3").next().unwrap();
    assert!((left.attitude() * DVec3::NEG_Z).distance((right.at - left.at).normalize()) < 1e-9);
    assert_eq!(l.patches.len(), 1);
    assert!(l.patches[0].contains(center) && !l.patches[0].contains(center + DVec2::new(0.0, 40.0)));
}

#[test]
fn objects_follow_their_airfield_and_their_size() {
    let t = grounds();
    let l = t.layout();
    let strip = t.strip("field").unwrap();
    let shed = things(l, "std:house_1").find(|h| h.scale.x == 1.5).unwrap();
    assert!(shed.at.distance(strip.place(150.0, -40.0)) < 1e-9 && (shed.heading - 150f64.to_radians()).abs() < 1e-9);
    let solids: Vec<_> = l.solids(shed).collect();
    assert!((solids[0].half - DVec2::new(8.6, 6.4) * 0.75).length() < 1e-9 && (solids[0].height[1] - shed.at.y - 7.5).abs() < 1e-9);
    // The porch stands before the house in the direction in which it looks.
    let ahead = flat(shed.attitude() * DVec3::NEG_Z);
    assert!((solids[1].center - solids[0].center).dot(ahead) > 5.9 && solids[0].ahead.distance(ahead) < 1e-9);
    assert!(solids.iter().all(|s| s.center.distance(flat(shed.at)) + s.half.length() <= shed.reach + 1e-9) && shed.top == solids[0].height[1] - shed.at.y);
    // Units belong to the simulation.
    assert!(l.things.iter().all(|t| flat(t.at).distance(at(-100.0, 300.0)) > 1.0));
}

#[test]
fn everything_is_found_by_its_place() {
    let t = grounds();
    let l = t.layout();
    assert!(l.things.iter().enumerate().all(|(i, t)| t.id.0 as usize == i && std::ptr::eq(l.thing(t.id), t)));
    let ids = |found: &mut dyn Iterator<Item = &Thing>| found.map(|t| t.id).collect::<Vec<_>>();
    let mut dice = Dice::new(8);
    let mut place = || at(dice.between(-2500.0, 2500.0) as f64, dice.between(-2500.0, 2500.0) as f64);
    let mut found = 0;
    for i in 0..600 {
        // Half of the searches begin beside a thing.
        let p = if i % 2 == 0 { place() } else { flat(l.things[i * 7 % l.things.len()].at) + DVec2::splat(6.0) };
        let near = ids(&mut l.things_near(p, 30.0));
        assert_eq!(near, ids(&mut l.things.iter().filter(|t| flat(t.at).distance(p) <= 30.0 + t.reach)));
        let q = p + DVec2::from_angle(i as f64) * (i % 9) as f64 * 100.0;
        let distance = |c: DVec2| {
            let share = ((c - p).dot(q - p) / (q - p).length_squared().max(1e-9)).clamp(0.0, 1.0);
            c.distance(p.lerp(q, share))
        };
        assert_eq!(ids(&mut l.things_along(p, q)), ids(&mut l.things.iter().filter(|t| distance(flat(t.at)) <= t.reach)));
        found += near.len();
    }
    assert!(found > 500);
    let squares = (-8..8).flat_map(|x| (-8..8).map(move |z| DVec2::new(x as f64, z as f64) * 512.0));
    let mut all: Vec<_> = squares.flat_map(|corner| ids(&mut l.things_in(corner, 512.0))).collect();
    all.sort();
    assert_eq!(all, l.things.iter().map(|t| t.id).collect::<Vec<_>>());
}

#[test]
fn the_topmost_surface_counts() {
    let t = grounds();
    let l = t.layout();
    let surface = |p: DVec2| l.surface_at(p).map(|i| l.surfaces[i].id.0.as_str());
    let shoulder = |r: &Road, i: usize| flat(r.strip(i, r.half, r.half + r.shoulder)[0].lerp(r.strip(i, r.half, r.half + r.shoulder)[2], 0.5));
    let main = road(l, "main");
    assert_eq!(surface(flat(main.points[9].at)), Some("std:main_road"));
    assert_eq!(surface(shoulder(main, 9)), Some("std:main_road"));
    assert_eq!(surface(flat(road(l, "across").points[2].at)), Some("test:track"));
    assert_eq!(surface(at(-1100.0, -800.0)), Some("test:orchard"));
    assert_eq!(surface(at(700.0, 1500.0)), Some("test:scrub"), "it lies on the wood");
    assert_eq!(surface(at(150.0, 1500.0)), Some("std:conifer_wood"));
    assert_eq!(surface(at(1905.0, 595.0)), Some("std:main_road"), "the yard is paved");
    assert_eq!(surface(at(-600.0, 700.0)), None);
    // Orchards are concave here, and their edge is sharp.
    assert_eq!((surface(at(-1100.0, -605.0)), surface(at(-1250.0, -650.0))), (Some("test:orchard"), None));
}

#[test]
fn plants_keep_away_from_roads_yards_and_houses() {
    let t = grounds();
    let l = t.layout();
    let plants: Vec<DVec2> = (-60..60).flat_map(|x| (-60..60).map(move |z| [x, z])).flat_map(|g| t.grove(g, 1.0)).map(|p| flat(p.foot)).collect();
    assert!(plants.len() > 3000, "{} plants", plants.len());
    for p in &plants {
        assert!(l.road_at(*p, 1.5).is_none() && !l.patches[0].contains(*p) && l.things_near(*p, 0.5).all(|t| l.solids(t).all(|s| s.distance(*p) > 0.5)), "{p}");
    }
}

#[test]
fn a_change_moves_nothing_else() {
    let (a, b) = (grounds(), changed(|m| {
        m.objects.shift_remove("house");
        m.lines.shift_remove("wall");
        m.areas.shift_remove("wood");
    }).unwrap());
    let key = |t: &Thing| (t.at.to_array().map(f64::to_bits), t.heading.to_bits(), t.tint);
    let (before, after): (Vec<_>, Vec<_>) = (a.layout().things.iter().map(key).collect(), b.layout().things.iter().map(key).collect());
    assert!(after.len() + 20 < before.len() && after.iter().all(|t| before.contains(t)));
    assert_eq!(a.layout().covers[2].color, b.layout().covers[1].color);
    // The orchard and the bushes of the scrub, whose places in the lists have changed.
    let plants = |t: &Terrain, kind: &str| -> Vec<DVec3> {
        let groves = if kind == "test:bush" { [10..12, -25..-22] } else { [-21..-14, 9..15] };
        let [x, z] = groves;
        let all = x.flat_map(|x| z.clone().map(move |z| [x, z])).flat_map(|g| t.grove(g, 1.0));
        all.filter(|p| t.layout().plants[p.plant].id.0 == kind).map(|p| p.foot).collect()
    };
    for kind in ["std:conifer", "test:bush"] {
        let (before, after) = (plants(&a, kind), plants(&b, kind));
        assert!(before.len() > 100 && before == after, "{} and {} of {kind}", before.len(), after.len());
    }
    // The same map gives the same layout.
    assert_eq!(before, grounds().layout().things.iter().map(key).collect::<Vec<_>>());
}

#[test]
fn names_are_those_of_towns_airfields_and_places() {
    let t = grounds();
    let names: Vec<(&str, NameKind)> = t.layout().names.iter().map(|n| (n.text.get("en"), n.kind)).collect();
    assert_eq!(names, [("Village", NameKind::Town(200.0)), ("Field", NameKind::Airfield), ("Hill", NameKind::Place)]);
}

/// Two plateaus with a strait of the given depth between them, and a road from one to the other.
fn strait(depth: f64) -> anyhow::Result<Terrain> {
    let text = format!(
        "name = \"Strait\"\nsize = \"10km\"\ndepth = \"{depth}m\"\n[layers.a]\ntype = \"plateau\"\nat = [-1000, 0]\nradius = \"600m\"\nheight = \"12m\"\nblend = \"200m\"\n[layers.b]\ntype = \"plateau\"\nat = [1000, 0]\nradius = \"600m\"\nheight = \"12m\"\nblend = \"200m\"\n[roads.dam]\nsurface = \"std:main_road\"\nthrough = [[-1000, 0], [1000, 0]]"
    );
    let library: Library = library();
    Terrain::new(&entry::<Map>(&text), &library)
}

#[test]
fn dams_carry_roads_through_shallow_water() {
    let t = strait(8.0).unwrap();
    assert!((-60..=60).all(|i| t.ground(i as f64 * 10.0, 0.0) >= 1.99) && t.ground(0.0, 60.0) == -8.0);
    // Lines of sight meet the dam, and its ceiling lies above it.
    let line = |up: f64| t.blocks(DVec3::new(0.0, up, 3000.0), DVec3::new(0.0, up, -3000.0));
    assert!(line(1.0) && !line(3.0));
    for (x, z) in (-80..80).flat_map(|x| (-10..10).map(move |z| (x as f64 * 9.0, z as f64 * 3.0))) {
        assert!(t.ground(x, z) <= t.ceiling(x, z), "{x} {z}");
    }
    let message = format!("{:#}", strait(30.0).err().expect("the water is too deep"));
    assert!(message.contains("roads.dam") && message.contains("30m deep"), "{message}");
}

/// Mistake of a level map with further entries, as the entry and the message.
fn refusal(library: &Library, size: &str, entries: &str) -> (String, String) {
    let text = format!("name = 'Level'\nsize = '{size}'\nlayers.land = {{ type = 'plateau', at = [0, 0], radius = '4km', height = '20m', blend = '100m' }}\n{entries}");
    let (_, flaws) = Terrain::draft(&entry::<Map>(&text), library);
    let flaw = flaws.0.iter().find(|f| !f.elsewhere).unwrap_or_else(|| panic!("{entries} is accepted"));
    (flaw.item.to_string(), flaw.message.clone())
}

#[test]
fn all_mistakes_are_found_and_the_rest_is_built() {
    let library = library();
    let text = "name = 'Two'\nsize = '10km'\nlayers.land = { type = 'plateau', at = [0, 0], radius = '1500m', height = '20m', blend = '100m' }
layers.far = { type = 'plateau', at = [4900, 4900], radius = '300m', height = '20m', blend = '100m' }
airfields.edge = { name = 'E', at = [-4900, 0], heading = '0deg', elevation = '5m', length = '400m' }
roads.wet = { surface = 'test:track', through = [[-1000, 0], [0, 4000]] }
roads.good = { surface = 'test:track', through = [[-1000, 0], [1000, 0]] }
roads.lost = { surface = 'test:track', course = 'search', through = [[0, 0], [0, 4000]] }
objects.house = { prop = 'std:house_1', at = [300, 300] }
objects.none = { prop = 'std:nothing', at = [300, 600] }
towns.atlantis = { name = 'A', at = [3000, -3000], radius = '300m', houses = 9, style = 'test:market_town' }";
    let (t, flaws) = Terrain::draft(&entry::<Map>(text), &library);
    let found: Vec<(String, bool)> = flaws.0.iter().map(|f| (f.item.to_string(), f.elsewhere)).collect();
    let wanted = [("airfields.edge", false), ("layers.far", false), ("roads.wet", false), ("roads.lost", false), ("objects.none", true)];
    for (item, elsewhere) in wanted {
        assert!(found.contains(&(item.to_string(), elsewhere)), "{item} is missing in {found:?}");
    }
    assert_eq!(t.layout().lost.len(), 2);
    assert!(t.layout().roads.iter().all(|r| r.name == "good") && !t.layout().roads.is_empty() && t.layout().things.len() == 1);
    // A town in the sea is told so instead of how to find more room.
    let remarks: Vec<String> = t.layout().remarks.iter().map(|r| format!("{}: {}", r.item, r.message)).collect();
    assert!(remarks.len() == 1 && remarks[0].starts_with("towns.atlantis.at: the town lies in the sea, which is 45m deep"), "{remarks:?}");
}

#[test]
fn things_in_wrong_places_are_remarked() {
    let mut library = library();
    library.props.insert("test:float".into(), entry("name = 'F'\nmodel = 'std:buoy'\nin_water = true\nsolids.a = { size = ['2m', '2m', '2m'] }"));
    library.compositions.insert("test:base".into(), entry("name = 'B'\npad = { radius = '30m', blend = '10m' }\nprops.house = { prop = 'std:house_1', at = [0, 0] }"));
    let remarks = |entries: &str| {
        let text = format!("name = 'L'\nsize = '20km'\nlayers.land = {{ type = 'plateau', at = [0, 0], radius = '4km', height = '20m', blend = '100m' }}\nairfields.home = {{ name = 'H', at = [-2000, 0], heading = '90deg', elevation = '20m', length = '800m' }}\n{entries}");
        let t = Terrain::new(&entry::<Map>(&text), &library).unwrap();
        t.layout().remarks.iter().map(|r| format!("{}: {}", r.item, r.message)).collect::<Vec<_>>()
    };
    let house = |name: &str, at: &str| format!("objects.{name} = {{ prop = 'std:house_1', at = {at} }}\n");
    for (entries, start) in [
        (house("a", "[-2300, 10]"), "objects.a.at: \"std:house_1\" stands on the runway of the airfield \"home\""),
        ("objects.a = { unit = 'std:bunker', at = [-2300, 10] }".into(), "objects.a.at: \"std:bunker\" stands on the runway"),
        ("lines.w = { prop = 'test:wall', points = [[-1900, -100], [-1900, 100]] }".into(), "lines.w.points: \"test:wall\" stands on the runway"),
        ("lines.w = { prop = 'test:pole', spacing = '200m', points = [[-1900, -100], [-1900, 100]] }".into(), "lines.w.points: a wire hangs across the runway"),
        (house("a", "[6000, 0]"), "objects.a.at: \"std:house_1\" stands in the sea at [6000, 0], which is 45m deep there"),
        ("groups.g = { composition = 'test:base', at = [6000, 0] }".into(), "groups.g.at: the group lies in the sea at [6000, 0], which is 45m deep there"),
        (house("a", "[500, 500]") + &house("b", "[502, 501]"), "objects.b.at: \"std:house_1\" stands inside of the \"std:house_1\" of objects.a"),
        ("areas.a = { cover = 'test:scrub', at = [6500, 0], radius = '300m' }".into(), "areas.a.at: the whole area lies in the sea"),
    ] {
        let found = remarks(&entries);
        assert!(found.len() == 1 && found[0].starts_with(start), "{found:?} instead of {start}");
    }
    let fine = [
        house("a", "[500, 500]") + &house("b", "[540, 500]"),
        "objects.a = { prop = 'test:float', at = [6000, 0] }".into(),
        // On the deck of something that stands in the sea.
        "objects.a = { prop = 'std:house_1', at = [6000, 0], height = '3m' }".into(),
        // A wall that ends at a house, and two lines of wires from the same mast.
        house("a", "[500, 500]") + "lines.w = { prop = 'test:wall', points = [[400, 500], [500, 500]] }",
        "lines.a = { prop = 'test:pole', spacing = '50m', points = [[0, 500], [100, 500]] }\nlines.b = { prop = 'test:pole', spacing = '50m', points = [[100, 500], [100, 700]] }".into(),
        "areas.a = { cover = 'test:scrub', at = [4000, 0], radius = '900m' }".into(),
    ];
    for entries in fine {
        assert_eq!(remarks(&entries), Vec::<String>::new(), "{entries}");
    }
}

#[test]
fn searched_roads_name_what_is_in_the_way() {
    let library = library();
    let road = |to: &str| format!("roads.r = {{ surface = 'test:track', course = 'search', through = [[0, 0], {to}] }}");
    let field = "airfields.home = { name = 'H', at = [2000, 0], heading = '0deg', elevation = '20m', length = '1000m', width = '40m' }\n";
    let cases = [
        // It would have to end beside the runway.
        (format!("{field}{}", road("[1900, 0]")), vec!["no way from [0, 0] to [1900, 0]", "the airfield \"home\" is in the way", "keep 276m from the sides of a runway and 260m from its ends"]),
        (road("[0, 9000]"), vec!["water that is more than 20m deep is in the way"]),
    ];
    for (entries, parts) in cases {
        let (at, message) = refusal(&library, "20km", &entries);
        assert!(at == "roads.r" && parts.iter().all(|p| message.contains(p)), "{at}: {message}");
    }
    // The same road may end where the message says.
    let text = format!("name = 'L'\nsize = '20km'\nlayers.land = {{ type = 'plateau', at = [0, 0], radius = '4km', height = '20m', blend = '100m' }}\n{field}{}", road("[1690, 0]"));
    assert!(Terrain::draft(&entry::<Map>(&text), &library).1.0.is_empty());
}

#[test]
fn maps_that_ask_for_too_much_are_refused_at_once() {
    let mut library = library();
    let surface = |text: &str| entry(&format!("name = 'S'\ncolors = ['#ffffff']\n{text}"));
    library.surfaces.insert("test:rubble".into(), surface("scatter.rocks = { prop = 'std:rock_1', density = 20000 }"));
    library.surfaces.insert("test:gardens".into(), surface("plots = { size = ['10m', '10m'], fields.a = { surface = 'test:wheat' } }"));
    library.props.insert("test:mountain".into(), entry("name = 'M'\nmodel = 'std:house_1'\nsolids.a = { size = ['500m', '500m', '500m'] }"));
    let road = |name: &str, course: &str, points: &str| format!("roads.{name} = {{ surface = 'test:track', course = '{course}', through = [{points}] }}\n");
    let town = |i: i32| format!("towns.t{i} = {{ name = 'T', at = [{}, 0], radius = '500m', houses = 4100, style = 'test:market_town' }}\n", i * 1000);
    let started = std::time::Instant::now();
    for (size, entries, at, reason) in [
        ("400km", "lines.a = { prop = 'std:house_1', spacing = '0.5m', points = [[-140000, 0], [140000, 0]] }".to_string(), "lines.a", "more than 500000 things"),
        ("20km", "lines.b = { prop = 'test:mountain', spacing = '0.5m', points = [[-9000, 0], [9000, 0]] }".into(), "lines.b", "those wider than 128m count several times"),
        ("20km", "areas.a = { cover = 'test:rubble', at = [0, 0], radius = '6km', density = 10 }".into(), "areas.a", "more than 500000 things"),
        ("20km", "areas.a = { cover = 'test:gardens', at = [0, 0], radius = '4km' }\nareas.b = { cover = 'test:gardens', at = [0, 0], radius = '3km' }".into(), "areas.a", "more than 200000 fields"),
        ("500km", road("a", "curve", "[0, 0], [90, 0]") + &road("b", "curve", &"[-240000, 0], [240000, 90],".repeat(3)), "roads.b", "longer than 2000km together"),
        ("20km", road("a", "search", &"[0, 0], [900, 0],".repeat(101)), "roads.a", "more than 200 ways from point to point that have to be searched"),
        ("20km", (0..5).map(town).collect(), "towns.t4", "more than 20000 houses together"),
    ] {
        let found = refusal(&library, size, &entries);
        assert!(found.0 == at && found.1.contains(reason), "{found:?} instead of {at}: {reason}");
    }
    assert!(started.elapsed().as_secs() < 30, "the refusals take {:?}", started.elapsed());
}

#[test]
fn areas_have_nothing_beyond_the_map() {
    let library = library();
    let land = |radius: &str| {
        let text = format!("name = 'Level'\nsize = '6km'\nlayers.land = {{ type = 'plateau', at = [0, 0], radius = '2km', height = '20m', blend = '100m' }}\nareas.fields = {{ cover = 'test:farmland', at = [0, 0], radius = '{radius}' }}");
        Terrain::new(&entry::<Map>(&text), &library).unwrap()
    };
    // An area far larger than all maps takes no more time than one that covers this one.
    let t = land("900km");
    assert!(t.layout().patches.len() > 100 && t.layout().patches.iter().all(|p| p.low.abs().max(p.high.abs()).max_element() <= 3000.0));
    assert!(land("1km").layout().patches.len() < t.layout().patches.len());
}

#[test]
fn things_far_beyond_the_map_take_no_memory_for_the_way_to_them() {
    let library = library();
    let text = "name = 'Sea'\nsize = '10km'\nobjects.a = { prop = 'std:buoy', at = [-4e14, 3e11] }\nobjects.b = { prop = 'std:buoy', at = [900000, 0] }\nobjects.c = { prop = 'std:buoy', at = [0, 0] }";
    let t = Terrain::new(&entry::<Map>(text), &library).unwrap();
    for thing in &t.layout().things {
        assert_eq!(t.layout().things_near(flat(thing.at), 1.0).map(|t| t.id).collect::<Vec<_>>(), [thing.id]);
    }
    assert_eq!(t.layout().things.len(), 3);
}

#[test]
fn no_road_reaches_above_its_ceiling() {
    let t = grounds();
    for r in &t.layout().roads {
        for (p, ..) in along(r) {
            assert!(ground(&t, p) <= t.ceiling(p.x, p.y) && ground(&t, p) <= t.top);
        }
    }
}
