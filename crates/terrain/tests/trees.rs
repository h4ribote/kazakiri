//! Trees of the standard map and of a small map that is written here.

use kazakiri_data::pack::Entry;
use kazakiri_data::{Library, Map};
use kazakiri_terrain::{Felled, GROVE, Terrain, Tree, TreeId};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

fn archipelago() -> Terrain {
    let library = Library::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")).unwrap();
    Terrain::new(&library.maps[&"std:archipelago".into()]).unwrap()
}

/// Level land at the given height with a forest around the center.
fn plain(height: f64, density: f64) -> Terrain {
    let map: Map = toml::from_str(&format!("name = \"Test\"\nsize = \"20km\"\n[layers.a]\ntype = \"plateau\"\nat = [0, 0]\nradius = \"4km\"\nheight = \"{height}m\"\nblend = \"1km\"\n[forests.a]\nat = [0, 0]\nradius = \"1km\"\ndensity = {density}")).unwrap();
    Terrain::new(&Entry { value: Arc::new(map), folder: Path::new("").to_path_buf() }).unwrap()
}

/// Trees of all groves within a number of groves around the center.
fn around(t: &Terrain, reach: i32, share: f64) -> Vec<Tree> {
    (-reach..reach).flat_map(|x| (-reach..reach).map(move |z| [x, z])).flat_map(|g| t.grove(g, share).collect::<Vec<_>>()).collect()
}

#[test]
fn trees_near_a_place_are_those_of_the_groves() {
    let t = archipelago();
    let all = around(&t, 24, 1.0);
    assert!(all.len() > 3000);
    let distance = |tree: &Tree, x: f64, z: f64| (tree.foot.x - x).hypot(tree.foot.z - z);
    // Corners of groves, where four of them meet, places at the foot of trees, and places in between.
    let corners = (-20..20).map(|i| (i as f64 * GROVE, (i * 7 % 20) as f64 * GROVE));
    let feet = all.iter().step_by(97).map(|t| (t.foot.x, t.foot.z));
    let between = all.iter().step_by(101).map(|t| (t.foot.x + 11.0, t.foot.z - 8.0));
    let mut found = 0;
    // Only places whose surroundings lie completely in the compared groves.
    for (x, z) in corners.chain(feet).chain(between).filter(|(x, z)| x.abs().max(z.abs()) < 23.0 * GROVE) {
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
    let all = around(&t, 24, 1.0);
    assert_eq!(all.iter().map(|t| t.id).collect::<BTreeSet<_>>().len(), all.len());
    for tree in &all {
        let (x, z) = (tree.foot.x, tree.foot.z);
        assert_eq!(tree.foot.y, t.ground(x, z));
        assert_eq!(tree.id.grove, [(x / GROVE).floor() as i32, (z / GROVE).floor() as i32]);
        assert!(tree.foot.y > 5.5 && t.strips.iter().all(|s| s.outside(x, z) > 20.0) && (5.0..12.0).contains(&tree.height));
    }
    assert_eq!(all, around(&archipelago(), 24, 1.0), "the same map has the same trees");
}

#[test]
fn distant_views_show_the_first_trees() {
    let t = archipelago();
    let all = around(&t, 24, 1.0);
    for share in [0.4, 0.12] {
        let few = around(&t, 24, share);
        assert!(few.iter().all(|t| t.rank < share));
        assert_eq!(few, all.iter().filter(|t| t.rank < share).copied().collect::<Vec<_>>());
        let part = few.len() as f64 / all.len() as f64;
        assert!((part - share).abs() < 0.05, "{part:.2} instead of {share}");
    }
}

#[test]
fn forests_and_the_tree_line_come_from_the_map() {
    let count = |t: &Terrain, wanted: &dyn Fn(f64) -> bool| around(t, 16, 1.0).iter().filter(|t| wanted(t.foot.x.hypot(t.foot.z))).count() as f64;
    let (bare, wooded) = (plain(100.0, 0.0), plain(100.0, 2000.0));
    // Trees per square kilometre in the middle of the forest beyond those that grow anyway.
    let extra = (count(&wooded, &|r| r < 600.0) - count(&bare, &|r| r < 600.0)) / (0.36 * std::f64::consts::PI);
    assert!((1800.0..2200.0).contains(&extra), "{extra:.0} trees per square kilometre");
    assert_eq!(count(&wooded, &|r| r > 1500.0), count(&bare, &|r| r > 1500.0));
    assert!(count(&bare, &|_| true) > 100.0);
    assert_eq!(count(&plain(900.0, 2000.0), &|r| r < 4000.0), 0.0, "nothing grows above the tree line");
    assert_eq!(count(&plain(3.0, 2000.0), &|_| true), 0.0, "nothing grows on the beach");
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
