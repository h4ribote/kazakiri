//! Terrain of the archipelago for tests and of small maps that are written here.

use glam::{DVec2, DVec3};
use kazakiri_data::pack::Entry;
use kazakiri_data::{Library, Map};
use kazakiri_terrain::Terrain;
use kazakiri_terrain::noise::noise;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn archipelago() -> Terrain {
    let library = kazakiri_testing::library();
    Terrain::new(&library.maps[&"test:archipelago".into()], &library).unwrap()
}

/// Folder for the images of a test, which is empty at first.
fn folder(test: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn build(text: &str, folder: &Path) -> anyhow::Result<Terrain> {
    let map: Map = toml::from_str(&format!("name = \"Test\"\n{text}"))?;
    Terrain::new(&Entry { value: Arc::new(map), folder: folder.to_path_buf() }, &Library::default())
}

fn terrain(text: &str) -> Terrain {
    build(text, Path::new("")).unwrap()
}

fn mistake(text: &str) -> String {
    format!("{:#}", build(text, Path::new("/nowhere")).err().expect("the map is accepted"))
}

/// Writes a grayscale image, whose values from 0 to 1 depend on the place from northwest `[0, 0]` to southeast `[1, 1]`.
fn image(path: &Path, size: u32, depth: png::BitDepth, value: impl Fn(DVec2) -> f64) {
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), size, size);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(depth);
    let mut writer = encoder.write_header().unwrap();
    let values = (0..size * size).map(|i| value((DVec2::new((i % size) as f64, (i / size) as f64) + 0.5) / size as f64));
    let bytes: Vec<u8> = match depth {
        png::BitDepth::Sixteen => values.flat_map(|v| ((v * 65535.0).round() as u16).to_be_bytes()).collect(),
        _ => values.map(|v| (v * 255.0).round() as u8).collect(),
    };
    writer.write_image_data(&bytes).unwrap();
}

/// Repeatable places spread over a square around the center.
fn places(count: i32, reach: f64) -> impl Iterator<Item = (f64, f64)> {
    let part = |i: i32, k: f64| noise(DVec2::new(i as f64, k)) * 2.0 - 1.0;
    (0..count).map(move |i| (part(i, 1.0) * reach, part(i, 2.0) * reach))
}

const FIELD: &str = "size = \"40km\"\n[layers.island]\ntype = \"island\"\nat = [2000, 1000]\nradius = \"9km\"\npeak = \"1200m\"\n[airfields.a]\nname = \"A\"\nat = [-1500, 700]\nelevation = \"30m\"\n";

#[test]
fn runway_is_flat() {
    let t = archipelago();
    let strip = t.strip("home").unwrap();
    for z in -13..=13 {
        for x in -2..=2 {
            let (x, z) = (x as f64 * 12.0, z as f64 * 100.0);
            assert_eq!(t.ground(x, z), strip.center.y);
            assert_eq!(t.normal(x, z), DVec3::Y);
        }
    }
}

#[test]
fn approaches_are_clear() {
    for (map, headings) in [(None, vec![0.0]), (Some(FIELD), vec![0.0, 37.0, 90.0, 164.0, 251.0, -20.0])] {
        for heading in headings {
            let t = map.map_or_else(archipelago, |m| terrain(&format!("{m}heading = \"{heading}deg\"")));
            let strip = &t.strips[0];
            for back in (0..120).map(|i| strip.half_length + i as f64 * 100.0) {
                for right in (-6..=6).map(|i| i as f64 * 60.0) {
                    let free = strip.center.y + 4.0 + (back - strip.half_length) * 0.025;
                    for p in [strip.place(right, back), strip.place(right, -back)] {
                        assert!(t.surface(p.x, p.z) < free, "heading {heading}: {:.0} m at {right} {back}", t.surface(p.x, p.z));
                    }
                }
            }
        }
    }
}

#[test]
fn airfields_turn_with_their_heading() {
    for heading in [0.0, 37.0, 90.0, 164.0, 251.0, -20.0] {
        let t = terrain(&format!("{FIELD}heading = \"{heading}deg\""));
        let strip = &t.strips[0];
        let ahead = strip.attitude() * DVec3::NEG_Z;
        let angle = f64::to_radians(heading);
        // North is -Z and east is +X.
        assert!(ahead.distance(DVec3::new(angle.sin(), 0.0, -angle.cos())) < 1e-9);
        assert!((strip.place(0.0, -100.0) - strip.center).distance(ahead * 100.0) < 1e-9);
        assert!((strip.place(100.0, 0.0) - strip.center).distance(strip.attitude() * DVec3::X * 100.0) < 1e-9);
        for (right, back) in places(50, 5000.0) {
            let p = strip.place(right, back);
            assert!(strip.local(p.x, p.z).distance(DVec2::new(right, back)) < 1e-6);
            assert_eq!(strip.on_runway(p.x, p.z), right.abs() < 24.0 && back.abs() < 1300.0);
        }
        let start = strip.start();
        assert!((strip.center - start).normalize().distance(ahead) < 1e-9 && strip.on_runway(start.x, start.z));
        for (right, back) in places(200, 1.0) {
            let p = strip.place(right * strip.level().x, back * strip.level().y);
            assert!((t.ground(p.x, p.z) - 30.0).abs() < 1e-9);
        }
    }
}

#[test]
fn world_has_sea_plains_and_mountains() {
    let t = archipelago();
    let heights: Vec<f64> = (-60..60).flat_map(|i| (-60..60).map(move |j| (i, j))).map(|(i, j)| t.ground(i as f64 * 500.0, j as f64 * 500.0)).collect();
    let share = |f: &dyn Fn(f64) -> bool| heights.iter().filter(|h| f(**h)).count() as f64 / heights.len() as f64;
    assert!(share(&|h| h < 0.0) > 0.6);
    assert!(share(&|h| h > 0.0) > 0.08);
    assert!(heights.iter().any(|h| *h > 500.0));
}

#[test]
fn ground_has_no_steps() {
    let t = archipelago();
    for (x, z) in places(20_000, 36_000.0) {
        assert!((t.ground(x + 1.0, z) - t.ground(x, z)).abs() < 6.0, "{x} {z}");
    }
}

#[test]
fn seeds_change_the_shape() {
    let island = |seed: u32| terrain(&format!("size = \"40km\"\n[layers.a]\ntype = \"island\"\nat = [0, 0]\nradius = \"8km\"\npeak = \"800m\"\nseed = {seed}"));
    let all = [0, 1, 2, u32::MAX].map(island);
    let coast = |t: &Terrain| -> Vec<f64> { (0..36).map(|i| DVec2::from_angle(f64::to_radians(i as f64 * 10.0))).map(|d| (0..200).map(|k| k as f64 * 70.0).filter(|r| t.ground(d.x * r, d.y * r) > 0.0).fold(0.0, f64::max)).collect() };
    let coasts: Vec<Vec<f64>> = all.iter().map(coast).collect();
    for (i, a) in coasts.iter().enumerate() {
        let mean = a.iter().sum::<f64>() / a.len() as f64;
        assert!((4000.0..11_000.0).contains(&mean), "the coast lies {mean:.0} m from the center");
        for b in &coasts[..i] {
            let change = a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f64>() / a.len() as f64;
            assert!(change > 300.0, "the coasts differ by {change:.0} m");
        }
    }
    assert!(all[0].ground(0.0, 0.0) != all[1].ground(0.0, 0.0));
}

#[test]
fn plateaus_blend_into_their_surroundings() {
    let t = terrain("size = \"20km\"\ndepth = \"50m\"\n[layers.a]\ntype = \"plateau\"\nat = [1000, 2000]\nradius = \"800m\"\nheight = \"120m\"\nblend = \"400m\"");
    for (x, z) in places(100, 560.0) {
        assert_eq!(t.ground(1000.0 + x, -2000.0 + z), 120.0);
    }
    assert!((t.ground(1000.0, -3000.0) - 35.0).abs() < 1e-9);
    assert_eq!(t.ground(1000.0, -3201.0), -50.0);
    let descent: Vec<f64> = (0..100).map(|i| t.ground(1800.0 + i as f64 * 4.0, -2000.0)).collect();
    assert!(descent.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 4.0));
}

const IMAGE: &str = "size = \"30km\"\ndepth = \"50m\"\n[layers.a]\ntype = \"heightmap\"\nfile = \"a.png\"\nat = [1000, 2000]\nsize = [\"16km\", \"8km\"]\nheight = [\"0m\", \"1000m\"]\n";

#[test]
fn height_maps_show_the_image() {
    let folder = folder("height_maps_show_the_image");
    // Rises from west to east and has a hill in the north.
    let value = |p: DVec2| 0.2 + 0.4 * p.x + 0.3 * (-(p - DVec2::new(0.5, 0.25)).length_squared() / 0.02).exp();
    for (depth, tolerance) in [(png::BitDepth::Sixteen, 1.0), (png::BitDepth::Eight, 3.0)] {
        image(&folder.join("a.png"), 256, depth, value);
        let t = build(IMAGE, &folder).unwrap();
        for (x, z) in places(2000, 0.39) {
            let height = t.ground(1000.0 + x * 16_000.0, -2000.0 + z * 8000.0);
            let wanted = value(DVec2::new(x, z) + 0.5) * 1000.0;
            assert!((height - wanted).abs() < tolerance, "{height:.1} m instead of {wanted:.1} m at {x:.3} {z:.3}");
        }
        assert!(t.ground(1000.0, -4000.0) > t.ground(1000.0, 0.0) + 200.0, "the hill is in the north");
    }
}

#[test]
fn height_maps_have_neither_steps_nor_an_edge() {
    let folder = folder("height_maps_have_neither_steps_nor_an_edge");
    // The levels of the 8 bit image are 3.9 m apart, and one of them is about 13 pixels wide.
    image(&folder.join("a.png"), 1024, png::BitDepth::Eight, |p| 0.5 + 0.3 * p.x);
    let t = build(IMAGE, &folder).unwrap();
    let inside: Vec<f64> = (0..1400).map(|i| t.ground(-4000.0 + i as f64 * 5.0, -2000.0)).collect();
    let mean = (inside[1399] - inside[0]) / 1399.0;
    let steepest = inside.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    assert!((mean * 200.0 - 18.75).abs() < 0.5 && steepest < mean * 2.5, "rises by {mean:.3} m on average and by {steepest:.3} m at most");
    // From the open sea across every edge.
    for (from, to) in [([-9000.0, -2000.0], [1000.0, -2000.0]), ([11_000.0, -2500.0], [1000.0, -2500.0]), ([1000.0, 4000.0], [1000.0, -2000.0]), ([1500.0, -8000.0], [1500.0, -2000.0]), ([-8000.0, 3000.0], [1000.0, -2000.0])] {
        let line: Vec<f64> = (0..=5000).map(|i| DVec2::from(from).lerp(to.into(), i as f64 / 5000.0)).map(|p| t.ground(p.x, p.y)).collect();
        assert!(line[0] == -50.0 && line[5000] > 500.0);
        let step = line.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
        assert!(step < 4.0, "step of {step:.1} m on the way from {from:?}");
    }
}

/// Walks along the line in steps that miss nothing.
fn blocks_slowly(t: &Terrain, a: DVec3, b: DVec3) -> (bool, f64) {
    let count = (a.distance(b) / 1.0) as usize;
    let lowest = (1..count).map(|i| a.lerp(b, i as f64 / count as f64)).map(|p| p.y - t.ground(p.x, p.z)).fold(f64::INFINITY, f64::min);
    (lowest < 0.0, lowest)
}

#[test]
fn mountains_block_and_the_sea_does_not() {
    let t = archipelago();
    let at = |east: f64, altitude: f64, north: f64| DVec3::new(east, altitude, -north);
    // Across the mountains of the main island, and across the open sea just above the water.
    assert!(t.blocks(at(-3000.0, 300.0, 1500.0), at(18_000.0, 300.0, 1500.0)));
    assert!(!t.blocks(at(-3000.0, 1400.0, 1500.0), at(18_000.0, 1400.0, 1500.0)));
    assert!(!t.blocks(at(-20_000.0, 0.1, 0.0), at(-4000.0, 0.1, 0.0)));
    assert!(!Terrain::sea().blocks(at(0.0, 1.0, 0.0), at(200_000.0, 1.0, 0.0)));
    // Along the runway at the height of an antenna, straight up, and without any distance.
    assert!(!t.blocks(at(0.0, 16.0, -1200.0), at(0.0, 16.0, 1200.0)));
    assert!(!t.blocks(at(0.0, 14.0, 0.0), at(0.0, 9000.0, 0.0)));
    assert!(!t.blocks(at(0.0, 14.0, 0.0), at(0.0, 14.0, 0.0)));
}

#[test]
fn lines_of_sight_are_exact_at_ridges() {
    let t = archipelago();
    let mut ridges = 0;
    for (n, (x, z)) in places(300, 12_000.0).enumerate() {
        let center = DVec3::new(7000.0 + x * 0.5, 0.0, -600.0 + z * 0.5);
        let across = DVec3::new((n as f64).cos(), 0.0, (n as f64).sin()) * 9000.0;
        let (a, b) = (center - across, center + across);
        let height = |at: f64| {
            let p = a.lerp(b, at / 18_000.0);
            t.ground(p.x, p.z)
        };
        let coarse: Vec<f64> = (0..=18_000).map(|i| height(i as f64)).collect();
        let about = coarse.iter().copied().fold(0.0, f64::max);
        // Ridges are sharper than the coarse steps, so that every candidate is measured again in fine ones.
        let candidates = (0..=18_000).filter(|i| coarse[*i] > about - 6.0);
        let top = candidates.flat_map(|i| (-50..=50).map(move |k| i as f64 + k as f64 * 0.01)).map(height).fold(0.0, f64::max);
        let raised = |height: f64| t.blocks(a + DVec3::Y * height, b + DVec3::Y * height);
        assert!(!raised(top + 0.5), "a line above the ridge of {top:.0} m is blocked");
        assert!(raised(top - 1.0),"a line below the ridge of {top:.0} m is free");
        ridges += (top > 300.0) as usize;
    }
    assert!(ridges > 100);
}

#[test]
fn slanted_lines_of_sight_miss_nothing() {
    let t = archipelago();
    let (mut blocked, mut free) = (0, 0);
    let ends: Vec<(f64, f64)> = places(1600, 14_000.0).collect();
    for (i, w) in ends.as_chunks::<2>().0.iter().enumerate() {
        let end = |p: (f64, f64), up: f64| DVec3::new(p.0 + 7000.0, t.surface(p.0 + 7000.0, p.1) + up, p.1);
        let (a, b) = (end(w[0], 3.0 + (i % 7) as f64 * 120.0), end(w[1], 3.0 + (i % 5) as f64 * 40.0));
        let (truth, lowest) = blocks_slowly(&t, a, b);
        // Lines that graze the ground by less than this may be judged either way.
        if lowest.abs() > 3.0 || !truth {
            assert_eq!(t.blocks(a, b), truth, "from {a:?} to {b:?}, at least {lowest:.1} m above the ground");
        }
        *if truth { &mut blocked } else { &mut free } += 1;
    }
    assert!(blocked > 100 && free > 100, "{blocked} blocked, {free} free");
}

#[test]
fn no_ground_reaches_above_its_ceiling() {
    let small = terrain("size = \"20km\"\n[layers.a]\ntype = \"island\"\nat = [0, 0]\nradius = \"600m\"\npeak = \"900m\"\n[layers.b]\ntype = \"plateau\"\nat = [3000, 0]\nradius = \"90m\"\nheight = \"300m\"\nblend = \"40m\"");
    for (t, reach) in [(archipelago(), 37_000.0), (small, 5000.0)] {
        let (mut sea, mut close) = (0, 0);
        for (x, z) in places(200_000, reach) {
            let (ground, ceiling) = (t.ground(x, z), t.ceiling(x, z));
            assert!(ground <= ceiling, "{ground:.1} m at {x:.0}, {z:.0} under a ceiling of {ceiling:.1} m");
            // The bed of the open sea is known exactly.
            sea += (ceiling < -10.0) as usize;
            close += (ceiling - ground < 150.0) as usize;
        }
        assert!(sea > 20_000 && close > 100_000, "{sea} places on the sea, {close} with a close ceiling");
    }
}

#[test]
fn steep_and_narrow_land_blocks_as_well() {
    let folder = folder("steep_and_narrow_land_blocks_as_well");
    // A wall of a single row of pixels, which are 15.6 m wide.
    image(&folder.join("a.png"), 512, png::BitDepth::Sixteen, |p| if (p.x * 512.0) as u32 == 300 { 1.0 } else { 0.0 });
    let wall = build(&IMAGE.replace("16km", "8km"), &folder).unwrap();
    let plateau = |radius: f64, height: f64, blend: f64| terrain(&format!("size = \"20km\"\n[layers.a]\ntype = \"plateau\"\nat = [0, 0]\nradius = \"{radius}m\"\nheight = \"{height}m\"\nblend = \"{blend}m\""));
    let island = terrain("size = \"20km\"\n[layers.a]\ntype = \"island\"\nat = [0, 0]\nradius = \"600m\"\npeak = \"2500m\"");
    for (name, t) in [("rock", plateau(12.0, 200.0, 4.0)), ("mesa", plateau(90.0, 1000.0, 15.0)), ("island", island), ("wall", wall)] {
        let mut blocked = 0;
        for i in 0..400 {
            // Lines in all directions past the middle of the map at different heights.
            let (angle, height) = (i as f64 * 0.7, 40.0 + (i * 37 % 400) as f64 * 2.4);
            let along = DVec3::new(angle.cos(), 0.0, angle.sin());
            let center = DVec3::new(-along.z, 0.0, along.x) * ((i % 9) as f64 - 4.0) * 8.0 + DVec3::Y * height;
            let (a, b) = (center - along * (4000.0 + i as f64), center + along * 4000.0 + DVec3::Y * (i % 5) as f64 * 30.0);
            let (truth, lowest) = blocks_slowly(&t, a, b);
            if lowest.abs() > 3.0 || !truth {
                assert_eq!(t.blocks(a, b), truth, "{name}: from {a:?} to {b:?}, at least {lowest:.1} m above the ground");
            }
            blocked += truth as usize;
        }
        assert!(blocked > 15,"{name}: only {blocked} lines are blocked");
    }
}

#[test]
fn nonsense_is_refused() {
    let island = |change: &str| format!("size = \"40km\"\n[layers.a]\ntype = \"island\"\nat = [0, 0]\nradius = \"5km\"\npeak = \"300m\"\n{change}");
    let field = |name: &str, at: &str, more: &str| format!("[airfields.{name}]\nname = \"A\"\nat = {at}\nheading = \"30deg\"\nelevation = \"20m\"\n{more}\n");
    let two = |a: String, b: String| format!("size = \"40km\"\n{a}{b}");
    for (text, parts) in [
        ("size = \"0m\"".to_string(), vec!["size must be above 0m"]),
        ("size = \"9km\"\ndepth = \"-5m\"".to_string(), vec!["depth"]),
        (island("roughness = 1.5"), vec!["layers.a", "roughness", "1.5"]),
        (island("").replace("5km", "0m"), vec!["layers.a", "radius"]),
        (island("").replace("[0, 0]", "[17000, 0]"), vec!["land at [2", "size of the map of 40000m"]),
        (island("[areas.b]\ncover = \"std:wood\"\nat = [0, 0]\nradius = \"0m\""), vec!["areas.b", "radius"]),
        (island("[areas.b]\ncover = \"std:wood\"\nat = [0, 0]\nradius = \"1km\""), vec!["areas.b", "no surface \"std:wood\""]),
        (island("[roads.b]\nsurface = \"std:road\"\nthrough = [[0, 0], [9, 9]]"), vec!["roads.b", "no surface \"std:road\""]),
        (island("[objects.b]\nprop = \"std:shed\"\nat = [0, 0]"), vec!["objects.b", "no prop \"std:shed\""]),
        (island("[objects.b]\nunit = \"std:tower\"\nat = [0, 0]\nairfield = \"hom\"\n") +&field("home", "[0, 0]", ""), vec!["objects.b", "\"hom\"", "home"]),
        (two(field("a", "[0, 0]", "width = \"4m\""), String::new()), vec!["airfields.a", "width"]),
        (two(field("a", "[0, 0]", "length = \"0m\""), String::new()), vec!["airfields.a", "length"]),
        (two(field("a", "[19500, 0]", ""), String::new()), vec!["airfields.a", "beyond the size"]),
        (two(field("a", "[0, 0]", ""), field("b", "[900, 200]", "")), vec!["overlaps", "\"b\""]),
        // Runways that cross without a corner inside the other one.
        (two(field("a", "[0, 0]", ""), field("b", "[0, 0]", "").replace("30deg", "120deg")), vec!["overlaps"]),
        (two(field("a", "[0, 0]", ""), field("b", "[2600, 4500]", "").replace("20m", "300m")), vec!["airfields.a", "\"b\" blocks the approach"]),
        (IMAGE.to_string(), vec!["layers.a", "/nowhere/a.png"]),
        (IMAGE.replace("1000m", "0m"), vec!["layers.a", "height"]),
        (IMAGE.replace("8km", "0km"), vec!["layers.a", "size"]),
        (format!("{IMAGE}blend = \"5km\""), vec!["layers.a", "blend"]),
    ] {
        let message = mistake(&text);
        assert!(parts.iter().all(|p| message.contains(p)), "{parts:?} is missing in: {message}\n{text}");
    }
}

#[test]
fn wrong_images_are_refused() {
    let folder = folder("wrong_images_are_refused");
    let message = || format!("{:#}", build(IMAGE, &folder).err().expect("the image is accepted"));
    std::fs::write(folder.join("a.png"), "not an image").unwrap();
    assert!(message().contains("a.png"), "{}", message());
    let mut encoder = png::Encoder::new(std::fs::File::create(folder.join("a.png")).unwrap(), 8, 8);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().unwrap().write_image_data(&[0; 192]).unwrap();
    assert!(message().contains("grayscale") && message().contains("Rgb"), "{}", message());
    image(&folder.join("a.png"), 2, png::BitDepth::Eight, |_| 0.5);
    assert!(message().contains("at least 4 x 4 pixels"), "{}", message());
}

#[test]
fn airfields_may_share_a_map() {
    let field = |name: &str, at: &str, heading: u32, elevation: u32| format!("[airfields.{name}]\nname = \"A\"\nat = {at}\nheading = \"{heading}deg\"\nelevation = \"{elevation}m\"\n");
    let island = "size = \"60km\"\n[layers.a]\ntype = \"island\"\nat = [0, 0]\nradius = \"14km\"\npeak = \"1500m\"\n";
    let t = terrain(&format!("{island}{}{}{}", field("a", "[0, 0]", 0, 40), field("b", "[2500, 300]", 20, 90), field("c", "[-7000, 0]", 90, 15)));
    for strip in &t.strips {
        for back in -13..=13 {
            let p = strip.place(10.0, back as f64 * 100.0);
            assert_eq!(t.ground(p.x, p.z), strip.center.y, "{}", strip.name);
        }
    }
}
