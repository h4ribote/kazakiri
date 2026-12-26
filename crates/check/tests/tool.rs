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
    write(file("a/units/tricycle.toml"), "extends = \"a:good\"\nmotion.legs = [{ at = [0, 0, 6] }, { at = [-1, 0, 7] }, { at = [1, 0, 7] }]");
    write(file("a/units/rock.toml"), "name = \"Rock\"\nclass = \"structure\"\nsignature = { front = \"1m2\", side = \"1m2\", rear = \"1m2\" }\nmotion.type = \"fixed\"");
    write(file("a/missions/rock.toml"), "extends = \"a:good\"\nunits.rock = { unit = \"a:rock\", side = \"blue\", start = { runway = \"home\" } }\nmap = \"a:field\"");
    write(file("a/maps/field.toml"), "extends = \"a:map\"\nairfields.home = { name = \"Home\", at = [0, 0], heading = \"0deg\", elevation = \"5m\" }");
    write(file("a/maps/flat.toml"), "extends = \"a:map\"\nlayers.flat = { type = \"plateau\", at = [0, 0], radius = \"9km\", height = \"5m\", blend = \"100m\" }");
    write(file("a/missions/untried.toml"), "extends = \"a:good\"\nunits.hero.unit = \"a:slow\"");
    write(file("a/missions/nowhere.toml"), "extends = \"a:good\"\nmap = \"a:flat\"");
    let (code, lines) = run(&[packs.path()]);
    assert_eq!((code, lines.len()), (1, 7), "{lines:#?}");
    let expected = [
        ("a/maps/flat.toml", "beyond the size of the map"),
        ("a/missions/rock.toml:2", "only aircraft can start on a runway"),
        ("a/units/bad_key.toml:2", "unknown name \"helth\"; did you mean \"health\"?"),
        ("a/units/bad_mount.toml:2", "no mount \"nose\""),
        ("a/units/slow.toml:2", "motion.engine.reheat: the thrust with reheat is lower than \"dry\""),
        ("a/units/tricycle.toml:2", "motion.legs: the center of mass must lie between the legs"),
        ("1 pack, 5 units, 0 models, 3 maps, 4 missions: 6 problems; 3 missions not started because of them", ""),
    ];
    for (line, (start, reason)) in lines.iter().zip(expected) {
        assert!(line.replace('\\', "/").contains(start) && line.contains(reason), "{start}: {lines:#?}");
    }
}

const MISSILE: &str = r#"
name = "Missile"
class = "missile"
signature = { front = "1m2", side = "1m2", rear = "1m2" }
motion = { type = "missile", drag = 0.0001, max_load = 20, lifetime = "30s" }
components.eye = { type = "radar", band = "x", range = "9km" }
[logic]
course = { block = "guide", input = "eye.track", law = { pro_nav = 3 } }
steer = { block = "clear", input = "course", height = "3m" }
"#;

/// A pack with an aircraft, a missile, a map with an island and a mission, to which files are added. Gives the reported problems.
fn problems(files: &[(&str, &str)]) -> Vec<String> {
    let packs = tempfile::tempdir().unwrap();
    let island = "name = \"Map\"\nsize = \"40km\"\nlayers.isle = { type = \"island\", at = [0, \"9km\"], radius = \"3km\", peak = \"200m\" }";
    let base = [("pack.toml", "name = \"a\"\nversion = \"1\""), ("maps/map.toml", island), ("units/good.toml", AIRCRAFT), ("units/missile.toml", MISSILE), ("missions/good.toml", MISSION)];
    for (path, text) in base.iter().chain(files) {
        write(packs.path().join("a").join(path), text);
    }
    let (_, mut lines) = run(&[packs.path()]);
    lines.pop();
    let root = format!("{}/a/", packs.path().display());
    lines.iter().map(|l| l.replace('\\', "/").replace(&root, "")).collect()
}

#[test]
fn users_of_a_definition_with_mistakes_are_not_blamed() {
    let broken = MISSILE.replace("drag = 0.0001", "drag = \"low\"");
    let rack = "extends = \"a:good\"\ncomponents.rack = { type = \"launcher\", unit = \"a:missile\", count = 1 }\nlogic.one = { block = \"present\", input = \"rack.track\" }";
    let found = problems(&[("units/missile.toml", &broken), ("units/user.toml", rack)]);
    assert_eq!(found.len(), 3, "{found:#?}");
    assert!(found[0].starts_with("units/missile.toml:4: motion.drag: "), "{found:#?}");
    // The other mistakes of the user are its own.
    assert!(found[1..].iter().all(|l| l.starts_with("units/user.toml:3: logic.one: ")), "{found:#?}");
}

#[test]
fn mistakes_in_the_logic_have_their_line() {
    let heir = |logic: &str| problems(&[("units/own.toml", &format!("extends = \"a:missile\"\n[logic]\n{logic}"))]);
    let wrong = heir("one = { block = \"present\", input = \"cuorse\" }\n\"eye.on\" = { block = \"not\", input = \"one\" }");
    assert!(wrong.len() == 1 && wrong[0].starts_with("units/own.toml:3: logic.one: there is no signal \"cuorse\"; did you mean \"course\"?"), "{wrong:#?}");
    // Of an inherited block, the changed part is blamed.
    let part = heir("steer.input = \"cuorse\"");
    assert!(part.iter().any(|l| l.starts_with("units/own.toml:3: logic.steer: there is no signal \"cuorse\"")), "{part:#?}");
    assert_eq!(heir("steer = { remove = true }"), ["units/own.toml:3: logic: a missile needs a block named \"steer\"; without it, nothing reads course"]);
    assert_eq!(heir("steer.remove = true\nstear = { block = \"clear\", input = \"course\", height = \"3m\" }").len(), 1);
    let typo = heir("steer = { remove = true }\nstear = { block = \"clear\", input = \"course\", height = \"3m\" }");
    assert!(typo[0].starts_with("units/own.toml:4: logic.stear: no block reads this signal, and it does not act on the unit; did you mean \"steer\"?"), "{typo:#?}");
    // A bomb needs no steering, as long as its blocks do something else.
    let bomb = "[logic]\ncourse = { remove = true }\nsteer = { remove = true }\n\"eye.on\" = { block = \"compare\", input = \"self.time\", above = \"1s\" }";
    assert_eq!(problems(&[("units/own.toml", &format!("extends = \"a:missile\"\n{bomb}"))]), Vec::<String>::new());
}

#[test]
fn speeds_out_of_reach_come_with_the_highest_possible_one() {
    let heir = |name: &str, speed: f64| problems(&[("units/own.toml", &format!("extends = \"a:good\"\nmotion.performance.{name} = \"{speed}mach\""))]);
    for (name, wanted) in [("dry_speed", 1.1), ("high_speed", 9.0)] {
        let [mistake] = &heir(name, wanted)[..] else { panic!("{:#?}", heir(name, wanted)) };
        let start = format!("units/own.toml:2: motion.performance.{name}: this speed cannot be reached with the thrust of the engine; the highest possible value is about ");
        let most: f64 = mistake.strip_prefix(&start).unwrap_or_else(|| panic!("{mistake}")).split("mach").next().unwrap().parse().unwrap();
        assert!(most < wanted && heir(name, most).is_empty() && !heir(name, most + 0.02).is_empty(), "{mistake}");
    }
    assert!(heir("sea_speed", 0.8)[0].starts_with("units/own.toml:2: motion.performance.sea_speed: the speed near the sea with reheat must be above 0.85mach"));
    assert!(heir("high_speed", 1.1)[0].starts_with("units/own.toml:2: motion.performance.high_speed: "));
}

#[test]
fn aircraft_have_a_wing_that_fits() {
    let wing = |area: &str, span: &str| problems(&[("units/own.toml", &format!("extends = \"a:good\"\nmotion.wing = {{ area = \"{area}\", span = \"{span}\" }}"))]);
    assert_eq!(wing("70m2", "12m"), Vec::<String>::new());
    let slender = problems(&[("units/own.toml", "extends = \"a:good\"\nmotion.length = \"90m\"\nmotion.wing.span = \"5m\"")]);
    assert_eq!(slender, ["units/own.toml:3: motion.wing.span: the span must be at least a tenth of the length, which is 9.0m"]);
    assert_eq!(wing("120m2", "4m"), ["units/own.toml:2: motion.wing: the wing is too large for the length and mass of the aircraft, or too narrow for its area"]);
}

#[test]
fn units_start_where_they_can_be() {
    let boat = "name = \"Boat\"\nclass = \"ship\"\nsignature = { front = \"9m2\", side = \"9m2\", rear = \"9m2\" }\nmotion = { type = \"ship\", length = \"100m\", beam = \"9m\", draft = \"4m\", center = [0, 1, 50], max_speed = \"30kt\", response = \"60s\", turning_radius = \"300m\" }";
    let post = "name = \"Post\"\nclass = \"structure\"\nsignature = { front = \"9m2\", side = \"9m2\", rear = \"9m2\" }\nmotion.type = \"fixed\"";
    let start = |unit: &str, at: &str| {
        let mission = format!("extends = \"a:good\"\nunits.x = {{ unit = \"a:{unit}\", side = \"blue\", start = {{ at = {at} }} }}");
        problems(&[("units/boat.toml", boat), ("units/post.toml", post), ("missions/own.toml", &mission)])
    };
    let none: [&str; 0] = [];
    assert_eq!((start("boat", "[0, 0]"), start("post", "[0, \"9km\"]")), (none.map(String::from).to_vec(), none.map(String::from).to_vec()));
    assert_eq!(start("boat", "[0, \"9km\"]"), ["missions/own.toml:2: units.x.start.at: the ship starts on land; it needs water with a depth of at least 7m along its whole length"]);
    assert_eq!(start("post", "[0, 0]"), ["missions/own.toml:2: units.x.start.at: the unit stands on the ground, but starts in the sea, which is 45m deep there"]);
    // Somewhere between the open sea and the land, the water is too shallow.
    let shallow = (0..150).map(|i| start("boat", &format!("[0, {}]", 4000 + 25 * i))).find(|l| !l.is_empty()).unwrap();
    assert!(shallow[0].contains("the ship starts in water that is only ") && shallow[0].ends_with("m deep; it needs at least 7m along its whole length"), "{shallow:#?}");
}

const CAR: &str = "name = \"Car\"\nclass = \"vehicle\"\nsignature = { front = \"9m2\", side = \"9m2\", rear = \"9m2\" }\nmotion = { type = \"vehicle\", length = \"5m\", width = \"2.4m\", height = \"2m\", center = [0, 1, 2.5], contacts = [[-1, 0, 1], [1, 0, 1], [-1, 0, 4], [1, 0, 4]], max_speed = \"20m/s\", reverse_speed = \"5m/s\", response = \"12s\", steering = { radius = \"7m\" }, climb = \"25deg\" }";

#[test]
fn vehicles_start_on_ground_that_they_can_drive_on() {
    let map = "name = \"Map\"\nsize = \"40km\"\nlayers.land = { type = \"plateau\", at = [0, 0], radius = \"3km\", height = \"20m\", blend = \"900m\" }\nlayers.rock = { type = \"plateau\", at = [0, 0], radius = \"100m\", height = \"300m\", blend = \"400m\" }";
    let start = |north: f64| {
        let mission = format!("extends = \"a:good\"\nunits.x = {{ unit = \"a:car\", side = \"blue\", start = {{ at = [0, {north}] }} }}");
        problems(&[("units/car.toml", CAR), ("maps/map.toml", map), ("missions/own.toml", &mission)])
    };
    assert_eq!((start(0.0), start(2000.0)), (vec![], vec![]));
    // The middle of the slope rises by one and a half times the average.
    assert_eq!(start(300.0), ["missions/own.toml:2: units.x.start.at: the vehicle starts on a slope of 47deg; it can only climb 25deg"]);
    assert_eq!(start(9000.0), ["missions/own.toml:2: units.x.start.at: the vehicle starts in water that is 45.0m deep; it can only wade through 1.0m"]);
}

#[test]
fn vehicles_need_a_performance_that_fits_together() {
    let car = |change: &str| problems(&[("units/car.toml", CAR), ("units/own.toml", &format!("extends = \"a:car\"\n{change}"))]);
    let [mistake] = &car("motion.response = \"2s\"")[..] else { panic!("not one mistake") };
    assert!(mistake.starts_with("units/own.toml:2: motion.response: the pull that just climbs a slope of 25deg needs at least "), "{mistake}");
    let least: f64 = mistake.split("at least ").nth(1).unwrap().split('s').next().unwrap().parse().unwrap();
    assert!(car(&format!("motion.response = \"{least}s\"")).is_empty() && !car(&format!("motion.response = \"{:.1}s\"", least - 0.2)).is_empty(), "{mistake}");
    assert_eq!(car("motion.contacts = [[0, 0, 1], [0, 0, 2], [0, 0, 4]]"), ["units/own.toml:2: motion.contacts: all contacts lie on one line, on which the vehicle cannot stand"]);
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
