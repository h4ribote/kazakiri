//! The checking tool as its users see it.

use kazakiri_data::Library;
use kazakiri_data::unit::{Block, Component, Motion, motion::Missile};
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Exit code and printed lines.
fn run(args: &[&Path]) -> (i32, Vec<String>) {
    let output = Command::new(env!("CARGO_BIN_EXE_kazakiri-check")).args(args).output().unwrap();
    (output.status.code().unwrap(), String::from_utf8(output.stdout).unwrap().lines().map(str::to_string).collect())
}

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text.trim_start()).unwrap();
}

const AIRCRAFT: &str = r#"
name = "Aircraft"
class = "aircraft"
signature = { front = "4m2", side = "15m2", rear = "8m2" }
[motion]
type = "aircraft"
center = [0, 2, 11]
length = "19m"
mass = { empty = "17.5t", fuel = "7t" }
wing = { area = "48.5m2", span = "12.6m", stall = "21deg" }
engine = { dry = "128kN", reheat = "216kN", dry_flow = "2.8kg/s", reheat_flow = "11.5kg/s", spool = "2.2s" }
legs = [{ at = [0, 0, 6] }, { at = [-2, 0, 12] }, { at = [2, 0, 12] }]
hull = [[0, 2, 0]]
[motion.performance]
dry_speed = "0.93mach"
sea_speed = "1.15mach"
high_speed = "2.25mach"
altitude = "11km"
landing_speed = "138kt"
roll_rate = "210deg/s"
max_load = 8
min_load = -3
"#;

const MISSION: &str = r##"
name = "Mission"
map = "a:map"
player = "hero"
sides.blue = { name = "Blue", color = "#0000ff" }
units.hero = { unit = "a:good", side = "blue", start = { at = [0, 0], altitude = "1km", speed = "200m/s" } }
"##;

#[test]
fn packs_of_the_game_have_no_problems() {
    let (code, lines) = run(&[&root().join("packs")]);
    assert_eq!((code, lines.len()), (0, 1), "{lines:#?}");
    assert!(lines[0].ends_with("missions: no problems"), "{lines:#?}");
}

#[test]
fn problems_of_all_stages_are_reported_together() {
    let packs = tempfile::tempdir().unwrap();
    let file = |path: &str| packs.path().join(path);
    write(file("a/pack.toml"), "name = \"a\"\nversion = \"1\"");
    write(file("a/maps/map.toml"), "name = \"Map\"\nsize = \"10km\"");
    write(file("a/units/good.toml"), AIRCRAFT);
    write(file("a/missions/good.toml"), MISSION);
    let (code, lines) = run(&[packs.path()]);
    assert_eq!((code, lines), (0, vec!["1 pack, 1 unit, 0 models, 1 map, 1 mission: no problems".to_string()]));

    // One mistake for the loader, two for the references, two for the units and one for the terrain.
    write(file("a/units/bad_key.toml"), "extends = \"a:good\"\nhelth = 1");
    write(file("a/units/bad_mount.toml"), "extends = \"a:good\"\ncomponents.nose = { type = \"radar\", band = \"x\", range = \"1km\", mount = \"nose\" }");
    write(file("a/units/slow.toml"), "extends = \"a:good\"\nmotion.engine.reheat = \"100kN\"");
    write(file("a/units/tricycle.toml"), "extends = \"a:good\"\nmotion.legs = [{ at = [0, 0, 6] }]");
    write(file("a/units/rock.toml"), "name = \"Rock\"\nclass = \"structure\"\nsignature = { front = \"1m2\", side = \"1m2\", rear = \"1m2\" }\nmotion.type = \"fixed\"");
    write(file("a/missions/rock.toml"), "extends = \"a:good\"\nunits.rock = { unit = \"a:rock\", side = \"blue\", start = { runway = \"home\" } }\nmap = \"a:field\"");
    write(file("a/maps/field.toml"), "extends = \"a:map\"\nairfields.home = { name = \"Home\", at = [0, 0], heading = \"0deg\", elevation = \"5m\" }");
    write(file("a/maps/flat.toml"), "extends = \"a:map\"\nlayers.flat = { type = \"plateau\", at = [0, 0], radius = \"0m\", height = \"5m\", blend = \"1m\" }");
    write(file("a/missions/untried.toml"), "extends = \"a:good\"\nunits.hero.unit = \"a:slow\"");
    write(file("a/missions/nowhere.toml"), "extends = \"a:good\"\nmap = \"a:flat\"");
    let (code, lines) = run(&[packs.path()]);
    assert_eq!((code, lines.len()), (1, 7), "{lines:#?}");
    let expected = [
        ("a/maps/flat.toml", "layers.flat: radius must be above 0m"),
        ("a/missions/rock.toml", "only aircraft can start on a runway"),
        ("a/units/bad_key.toml", "unknown name \"helth\"; did you mean \"health\"?"),
        ("a/units/bad_mount.toml", "no mount \"nose\""),
        ("a/units/slow.toml", "reheat thrust is lower than dry thrust"),
        ("a/units/tricycle.toml", "at least three legs are needed"),
        ("1 pack, 5 units, 0 models, 3 maps, 4 missions: 6 problems; 3 missions not started because of them", ""),
    ];
    for (line, (start, reason)) in lines.iter().zip(expected) {
        assert!(line.replace('\\', "/").contains(start) && line.contains(reason), "{start}: {lines:#?}");
    }
}

#[test]
fn wrong_directories_are_not_a_success() {
    let empty = tempfile::tempdir().unwrap();
    let (code, lines) = run(&[empty.path()]);
    assert!(code == 1 && lines[0].ends_with("the directory contains no packs"), "{lines:#?}");
    assert_eq!(run(&[&empty.path().join("none")]).0, 1);
    assert_eq!(run(&[Path::new("--unknown")]).0, 2);
}

#[test]
fn schemas_are_written_as_stored() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(run(&[Path::new("--schemas"), folder.path()]).0, 0);
    let names = |folder: &Path| {
        let mut all: Vec<_> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name()).collect();
        all.sort();
        all
    };
    let stored = root().join("schemas");
    assert_eq!(names(folder.path()), names(&stored));
    for name in names(&stored) {
        assert!(std::fs::read(folder.path().join(&name)).unwrap() == std::fs::read(stored.join(&name)).unwrap(), "schemas/{name:?} is out of date");
    }
}

#[test]
fn the_example_pack_changes_what_it_says() {
    let library = Library::load(&root().join("packs")).unwrap();
    let unit = |id: &str| &library.units[&id.into()].value;
    let (Motion::Missile(own), Motion::Missile(standard)) = (&unit("example:gannet_er").motion, &unit("std:gannet").motion) else { panic!("not missiles") };
    assert_eq!((own.max_load, own.drag), (9.0, standard.drag));
    let powered = |m: &Missile| m.stages.iter().map(|s| *s.time).sum::<f64>();
    assert!(*own.lifetime > *standard.lifetime + 30.0 && powered(own) > powered(standard) + 30.0);
    let near = |id: &str| if let Block::Compare { below: Some(below), .. } = &unit(id).logic["near"] { below.0 } else { panic!("not a comparison") };
    assert!(near("example:gannet_er") < near("std:gannet"));
    assert!(unit("std:gannet").description.get("en").contains("example mod"));
    let mission = &library.missions[&"example:strait".into()].value;
    let Component::Launcher(launcher) = &unit(&mission.units[&mission.player].unit.0).components["gannet"] else { panic!("not a launcher") };
    assert_eq!(launcher.unit, "example:gannet_er".into());
}
