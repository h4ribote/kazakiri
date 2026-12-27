//! Plants of the archipelago for tests and of small maps that are written here.

use glam::{DVec2, DVec3};
use kazakiri_terrain::{Felled, GROVE, Terrain, Tree, TreeId};
use kazakiri_testing::{entry, library};
use std::collections::BTreeSet;

fn archipelago() -> Terrain {
    let library = library();
    Terrain::new(&library.maps[&"test:archipelago".into()], &library).unwrap()
}

/// Level land at the given height with further entries.
fn level(height: f64, more: &str) -> Terrain {
    let text = format!("name = \"Test\"\nsize = \"20km\"\n[layers.a]\ntype = \"plateau\"\nat = [0, 0]\nradius = \"4km\"\nheight = \"{height}m\"\nblend = \"1km\"\n{more}");
    Terrain::new(&entry(&text), &library()).unwrap()
}

/// The same with some wild trees and a wood around the center, which has a number of trees relative to that of its surface.
fn plain(height: f64, density: f64) -> Terrain {
    level(height, &format!("[wild.open]\ntrees = {{ plant = \"test:tree\", density = 40 }}\n[areas.a]\ncover = \"test:wood\"\nat = [0, 0]\nradius = \"1km\"\ndensity = {density}"))
}

/// Trees of all groves within a number of groves around the center.
fn around(t: &Terrain, reach: i32, share: f64) -> Vec<Tree> {
    (-reach..reach).flat_map(|x| (-reach..reach).map(move |z| [x, z])).flat_map(|g| t.grove(g, share).collect::<Vec<_>>()).collect()
}

#[test]
fn trees_near_a_place_are_those_of_the_groves() {
    let t = archipelago();
    let all = around(&t, 96, 1.0);
    assert!(all.len() > 3000);
    let distance = |tree: &Tree, x: f64, z: f64| (tree.foot.x - x).hypot(tree.foot.z - z);
    // Corners of groves, where four of them meet, places at the foot of trees, and places in between.
    let corners = (-80..80).map(|i| (i as f64 * GROVE, (i * 7 % 80) as f64 * GROVE));
    let feet = all.iter().step_by(97).map(|t| (t.foot.x, t.foot.z));
    let between = all.iter().step_by(101).map(|t| (t.foot.x + 11.0, t.foot.z - 8.0));
    let mut found = 0;
    // Only places whose surroundings lie completely in the compared groves.
    for (x, z) in corners.chain(feet).chain(between).filter(|(x, z)| x.abs().max(z.abs()) < 94.0 * GROVE) {
        for reach in [0.5, 6.0, 90.0] {
            let near: BTreeSet<TreeId> = t.trees_near(x, z, reach).map(|t| t.id).collect();
            let wanted: BTreeSet<TreeId> = all.iter().filter(|t| distance(t, x, z) <= reach).map(|t| t.id).collect();
            assert_eq!(near, wanted, "within {reach} m of {x} {z}");
            found += near.len();
        }
    }
    assert!(found > 500);
}

#[test]
fn trees_have_their_own_names_and_stand_on_fertile_ground() {
    let t = archipelago();
    let all = around(&t, 96, 1.0);
    assert_eq!(all.iter().map(|t| t.id).collect::<BTreeSet<_>>().len(), all.len());
    for tree in &all {
        let (x, z) = (tree.foot.x, tree.foot.z);
        assert_eq!(tree.foot.y, t.ground(x, z));
        assert_eq!(tree.id.grove, [(x / GROVE).floor() as i32, (z / GROVE).floor() as i32]);
        assert!(tree.foot.y > 5.5 && t.strips.iter().all(|s| s.outside(x, z) > 20.0) && (5.0..12.0).contains(&tree.height));
    }
    assert_eq!(all, around(&archipelago(), 96, 1.0), "the same map has the same trees");
}

#[test]
fn distant_views_show_a_share_of_the_trees() {
    let t = archipelago();
    let all = around(&t, 96, 1.0);
    for share in [0.4, 0.12] {
        let few = around(&t, 96, share);
        assert!(few.iter().all(|t| t.rank < share));
        assert_eq!(few, all.iter().filter(|t| t.rank < share).copied().collect::<Vec<_>>());
        let part = few.len() as f64 / all.len() as f64;
        assert!((part - share).abs() < 0.05, "{part:.2} instead of {share}");
    }
}

#[test]
fn woods_and_the_tree_line_come_from_the_map() {
    let count = |t: &Terrain, wanted: &dyn Fn(f64) -> bool| around(t, 64, 1.0).iter().filter(|t| wanted(t.foot.x.hypot(t.foot.z))).count() as f64;
    let (bare, wooded) = (plain(100.0, 0.0), plain(100.0, 3.0));
    // Trees per square kilometre in the middle of the wood, which displaces the wild ones.
    let density = |t: &Terrain| count(t, &|r| r < 600.0) / (0.36 * std::f64::consts::PI);
    assert!((1950.0..2250.0).contains(&density(&wooded)) && density(&bare) == 0.0, "{:.0} trees per square kilometre", density(&wooded));
    assert_eq!(count(&wooded, &|r| r > 1500.0), count(&bare, &|r| r > 1500.0));
    assert!(count(&bare, &|_| true) > 100.0);
    assert_eq!(count(&plain(900.0, 3.0), &|r| r < 4000.0), 0.0, "nothing grows above the tree line");
    assert_eq!(count(&plain(3.0, 3.0), &|_| true), 0.0, "nothing grows on the beach");
}

#[test]
fn orchards_stand_in_rows_and_later_areas_displace_earlier_ones() {
    let orchard = "[areas.b]\ncover = \"test:orchard\"\noutline = [[-200, -200], [200, -200], [200, 200], [-200, 200]]";
    let t = level(100.0, &format!("[areas.a]\ncover = \"test:scrub\"\nat = [0, 0]\nradius = \"900m\"\n{orchard}"));
    let kind = |tree: &Tree| t.layout().plants[tree.plant].id.0.as_str();
    let all = around(&t, 16, 1.0);
    // The outermost rows stand on the edge.
    let inside = |tree: &&Tree| tree.foot.x.abs().max(tree.foot.z.abs()) < 200.0 + 1e-6;
    let trees: Vec<&Tree> = all.iter().filter(inside).collect();
    assert!((1900..2100).contains(&trees.len()) && trees.iter().all(|t| kind(t) == "std:conifer"), "{} trees", trees.len());
    assert_eq!(all.iter().filter(|t| kind(t) == "std:conifer").count(), trees.len(), "no tree stands outside");
    assert!(all.iter().any(|t| kind(t) == "test:bush"));
    // Every tree but those at the edge has neighbours at the distances within and between the rows.
    for tree in trees.iter().filter(|t| t.foot.x.abs().max(t.foot.z.abs()) < 180.0) {
        let mut near: Vec<f64> = trees.iter().map(|o| o.foot.with_y(0.0).distance(tree.foot.with_y(0.0))).filter(|d| (0.1..11.0).contains(d)).collect();
        near.sort_by(f64::total_cmp);
        assert!(near.len() == 4 && near.iter().zip([8.0, 8.0, 10.0, 10.0]).all(|(d, wanted)| (d - wanted).abs() < 1e-6), "{near:?}");
    }
    // Bushes have no trunk that could stop a vehicle.
    assert_eq!(t.trees_near(0.0, 0.0, 100.0).count(), trees.iter().filter(|t| t.foot.x.hypot(t.foot.z) <= 100.0).count());
    assert_eq!(t.trees_near(500.0, 0.0, 100.0).count(), 0);
}

#[test]
fn rows_follow_the_longest_edge_of_their_area() {
    // The longest edge leads three to the east and one to the north.
    let t = level(100.0, "[areas.a]\ncover = \"test:orchard\"\noutline = [[-300, -100], [300, 100], [250, 250], [-250, 80]]");
    let ahead = DVec2::new(3.0, -1.0).normalize();
    assert!(t.layout().covers[0].along.dot(ahead).abs() > 1.0 - 1e-9);
    let trees = around(&t, 8, 1.0);
    assert!(trees.len() > 500 && trees.iter().all(|tree| DVec2::new(tree.heading.sin(), -tree.heading.cos()).dot(ahead).abs() > 1.0 - 1e-9));
    // Differences between places in rows are whole numbers of steps along and across.
    for tree in &trees {
        let line = tree.foot - trees[0].foot;
        let steps = [DVec2::new(line.x, line.z).dot(ahead) / 8.0, DVec2::new(line.x, line.z).dot(ahead.perp()) / 10.0];
        assert!(steps.iter().all(|s| (s - s.round()).abs() < 1e-6), "{steps:?}");
    }
}

#[test]
fn plants_hide_what_is_behind_them() {
    let t = plain(100.0, 6.0);
    let at = |x: f64, up: f64| DVec3::new(x, 100.0 + up, 0.0);
    let seen = |from: f64, to: f64, up: f64| t.sight_through_plants(at(from, up), at(to, up), |p| (t.ground(p.x, p.y), t.foliage(p)));
    // Something is seen over fifty metres, little over a hundred, and nothing through the whole wood.
    assert!((0.3..0.6).contains(&seen(-25.0, 25.0, 2.0)) && (0.1..0.3).contains(&seen(-50.0, 50.0, 2.0)) && seen(-1000.0, 1000.0, 2.0) == 0.0);
    // Over the trees, and on open land.
    assert_eq!((seen(-1000.0, 1000.0, 40.0), seen(2000.0, 3000.0, 2.0) > 0.7), (1.0, true));
    // The share that is lost agrees with the crowns that a line meets.
    let crowns = |z: f64| around(&t, 4, 1.0).iter().filter(|t| t.foot.x.abs() < 200.0 && (t.foot.z - z).abs() < t.height * 0.36).count() as f64;
    let mean = (-40..40).map(|i| crowns(i as f64 * 4.0)).sum::<f64>() / 80.0;
    let foliage = t.foliage(DVec2::ZERO);
    assert!((foliage.loss * 400.0 / (mean * 0.7) - 1.0).abs() < 0.1 && (8.0..9.0).contains(&foliage.top), "{foliage:?}, {mean} crowns");
}

#[test]
fn plants_hide_two_places_from_each_other_alike() {
    let library = kazakiri_testing::library();
    let t = Terrain::new(&library.maps[&"test:country".into()], &library).unwrap();
    let look = |p: DVec2| (t.ground(p.x, p.y), t.foliage(p));
    let place = |i: i32, up: f64| {
        let p = DVec2::new((i * 7919 % 2003 - 1000) as f64, (i * 104_729 % 2011 - 1000) as f64);
        DVec3::new(p.x, t.surface(p.x, p.y) + up, p.y)
    };
    let mut hidden = 0;
    for i in 0..600 {
        let (a, b) = (place(i, 2.0), place(i + 1, 1.0 + (i % 5) as f64 * 4.0));
        let near = a.lerp(b, 0.2).with_y(b.y);
        for b in [b, near] {
            let there = t.sight_through_plants(a, b, look);
            assert_eq!(there, t.sight_through_plants(b, a, look), "from {a} to {b}");
            hidden += usize::from(there < 1.0);
        }
    }
    assert!(hidden > 50, "only {hidden} lines meet plants");
}

#[test]
fn a_tree_falls_once() {
    let t = plain(100.0, 500.0);
    let trees: Vec<Tree> = t.trees_near(0.0, 0.0, 100.0).collect();
    let mut felled = Felled::default();
    // Against the order of the names.
    for (i, tree) in trees.iter().rev().enumerate() {
        assert!(felled.get(tree.id).is_none());
        assert!(felled.fell(*tree, i as f64 * 0.1));
        assert_eq!(felled.falls().len(), i + 1);
    }
    assert!(!felled.fell(trees[0], 3.0) && felled.falls().len() == trees.len());
    for (i, tree) in trees.iter().rev().enumerate() {
        let fall = felled.get(tree.id).unwrap();
        assert_eq!((fall.tree, fall.heading), (*tree, i as f64 * 0.1));
        assert_eq!(felled.falls()[i], *fall, "falls are listed in the order in which they happened");
    }
}
