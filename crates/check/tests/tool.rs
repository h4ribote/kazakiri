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

/// The aircraft without an engine for reheat, at a speed near the sea.
fn without_reheat(speed: &str) -> String {
    let gone = [" reheat = \"216kN\",", " reheat_flow = \"11.5kg/s\",", "sea_speed = \"1.15mach\"\n", "high_speed = \"2.25mach\"\n", "altitude = \"11km\"\n"];
    gone.iter().fold(AIRCRAFT.replace("0.93mach", speed), |text, part| {
        assert!(text.contains(part), "{part}");
        text.replace(part, "")
    })
}

#[test]
fn values_for_reheat_belong_together() {
    let subsonic = without_reheat("0.8mach");
    let found = |text: &str| problems(&[("units/own.toml", text)]);
    assert_eq!(found(&subsonic), Vec::<String>::new());
    let half = found(&subsonic.replace("dry_speed", "altitude = \"9km\"\ndry_speed"));
    assert_eq!(half, ["units/own.toml:14: motion.performance.altitude: this belongs to an engine with reheat, which also needs \"engine.reheat\", \"engine.reheat_flow\", \"performance.sea_speed\", \"performance.high_speed\"; an aircraft without reheat has none of these entries"]);
    let missing = found(&AIRCRAFT.replace(" reheat_flow = \"11.5kg/s\",", ""));
    assert!(missing.len() == 1 && missing[0].contains("motion.engine.reheat: this belongs to an engine with reheat, which also needs \"engine.reheat_flow\";"), "{missing:#?}");
    assert_eq!(found(&without_reheat("1.1mach")), ["units/own.toml:14: motion.performance.dry_speed: an aircraft without reheat stays below 1mach near the sea"]);
    let [fast] = &found(&without_reheat("0.99mach"))[..] else { panic!() };
    let most: f64 = fast.split("possible value is about ").nth(1).unwrap().split("mach").next().unwrap().parse().unwrap();
    assert!(found(&without_reheat(&format!("{most}mach"))).is_empty() && !found(&without_reheat(&format!("{}mach", most + 0.02))).is_empty(), "{fast}");
}

#[test]
fn aircraft_start_where_they_can_fly() {
    let map = "name = \"Map\"\nsize = \"40km\"\nairfields.home = { name = \"Home\", at = [0, 0], heading = \"0deg\", elevation = \"5m\" }";
    let bare = AIRCRAFT.lines().map(|l| if l.starts_with("legs") { "legs = []" } else { l }).collect::<Vec<_>>().join("\n");
    let start = |unit: &str, start: &str| problems(&[("maps/map.toml", map), ("units/bare.toml", &bare), ("missions/own.toml", &format!("extends = \"a:good\"\nunits.x = {{ unit = \"a:{unit}\", side = \"blue\", start = {start} }}"))]);
    let air = |altitude: &str, speed: f64| start("bare", &format!("{{ at = [\"5km\", 0], altitude = \"{altitude}\", speed = \"{speed}m/s\" }}"));
    let needed = |altitude: &str| {
        let [mistake] = &air(altitude, 20.0)[..] else { panic!("{:#?}", air(altitude, 20.0)) };
        let start = "missions/own.toml:2: units.x.start.speed: the aircraft starts in the air and needs a speed of at least ";
        mistake.strip_prefix(start).unwrap_or_else(|| panic!("{mistake}")).split("m/s at this altitude; on the ground it starts with { runway").next().unwrap().parse::<f64>().unwrap()
    };
    let (low, high) = (needed("100m"), needed("10km"));
    assert!(low > 70.0 && high > 1.5 * low, "{low} m/s below and {high} m/s above");
    assert!(air("100m", low).is_empty() && !air("100m", low - 1.0).is_empty());
    assert_eq!(start("good", "{ runway = \"home\" }"), Vec::<String>::new());
    assert_eq!(start("bare", "{ runway = \"home\" }"), ["missions/own.toml:2: units.x.start.runway: the aircraft has no \"legs\" on which it could stand; start it in the air"]);
    let two = problems(&[("units/own.toml", "extends = \"a:good\"\nmotion.legs = [{ at = [0, 0, 6] }, { at = [0, 0, 12] }]")]);
    assert_eq!(two, ["units/own.toml:2: motion.legs: at least three legs are needed, or none for an aircraft without a landing gear"]);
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
    // One that stands set up needs flatter ground and no water at all.
    let van = "extends = \"a:car\"\ncomponents.eye = { type = \"optic\", range = \"1km\" }\nsetup = { stages = { mast = \"9s\" }, needs = [\"eye\"], steepest = \"1deg\" }";
    let stands = |north: f64, set_up: bool| {
        let mission = format!("extends = \"a:good\"\nunits.x = {{ unit = \"a:van\", side = \"blue\", start = {{ at = [0, {north}] }}, set_up = {set_up} }}");
        problems(&[("units/car.toml", CAR), ("units/van.toml", van), ("maps/map.toml", map), ("missions/own.toml", &mission)])
    };
    assert_eq!((stands(2000.0, true), stands(3300.0, false)), (vec![], vec![]));
    assert_eq!(stands(3300.0, true), ["missions/own.toml:2: units.x.start.at: the vehicle stands set up on a slope of 6deg, but it only sets up on up to 1deg"]);
    let wet = (0..40).map(|i| stands(3300.0 + 3.0 * i as f64, true)).find(|l| l[0].contains("water")).unwrap();
    assert_eq!(wet, ["missions/own.toml:2: units.x.start.at: the vehicle stands set up in water, where it cannot unfold; move it ashore or remove \"set_up\""]);
}

#[test]
fn vehicles_that_swim_start_and_drive_in_deep_water() {
    let mission = "extends = \"a:good\"\nroutes.r = { points = [[0, 100]], speed = \"5m/s\" }\nunits.x = { unit = \"a:own\", side = \"blue\", start = { at = [0, 0] }, orders = { route = \"r\" } }";
    let own = |change: &str| problems(&[("units/car.toml", CAR), ("units/own.toml", &format!("extends = \"a:car\"\n{change}")), ("missions/own.toml", mission)]);
    assert_eq!(own("motion.swims = { speed = \"2m/s\", draft = \"1.2m\" }"), Vec::<String>::new());
    let wades = own("motion.ford = \"1.2m\"");
    assert!(wades.len() == 2 && wades.iter().all(|m| m.contains("it can only wade through 1.2m")), "{wades:#?}");
    assert_eq!(own("motion.swims = { speed = \"2m/s\", draft = \"2m\" }"), ["units/own.toml:2: motion.swims.draft: a vehicle that swims with a draft of 2.0m lies under water with its whole height of 2.0m"]);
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

const TANK: &str = "[components.gun]\ntype = \"launcher\"\nunit = \"a:shell\"\ncount = 9\nspeed = \"900m/s\"\nrange = [\"5m\", \"3km\"]\nturret = { azimuth = [\"-90deg\", \"90deg\"], elevation = [\"-5deg\", \"20deg\"] }\n[components.coax]\ntype = \"gun\"\nrange = \"1km\"\nrate = 9\nrounds = 90\nspeed = \"900m/s\"\ndamage = 1\nspread = \"1deg\"\nturret = { base = \"gun\" }\n[components.lookout]\ntype = \"optic\"\nrange = \"2km\"\n";
const SHELL: &str = "name = \"Shell\"\nclass = \"missile\"\nsignature = { front = \"1m2\", side = \"1m2\", rear = \"1m2\" }\nmotion = { type = \"missile\", drag = 0.0001, max_load = 0, lifetime = \"9s\" }\ncomponents.head = { type = \"warhead\", damage = 9, radius = \"5m\", fuse = \"0m\" }";

/// Problems of a definition that extends a tank with a cannon, a gun on its turret and an optic.
fn problems_of_tank(change: &str) -> Vec<String> {
    problems(&[("units/shell.toml", SHELL), ("units/tank.toml", &format!("{CAR}\n{TANK}")), ("units/own.toml", &format!("extends = \"a:tank\"\n{change}"))])
}

#[test]
fn mistakes_in_turrets_name_the_inner_entry() {
    assert_eq!(problems_of_tank(""), Vec::<String>::new());
    let cases = [
        ("components.gun.turret.azimuth = [\"10deg\", \"40deg\"]", "components.gun.turret.azimuth: azimuth must include 0deg, the direction of the mount"),
        ("components.coax.turret.azimuth = [\"-40deg\", \"-1deg\"]", "components.coax.turret.azimuth: azimuth must include 0deg, the direction of the base"),
        ("components.coax.turret.base = \"gnu\"", "components.coax.turret.base: the unit has no component \"gnu\"; possible are gun"),
        ("components.coax.turret.base = \"lookout\"", "components.coax.turret.base: the component \"lookout\" has no turret; possible are gun"),
        ("components.coax.turret.base = \"coax\"", "components.coax.turret.base: a component cannot carry itself; possible are gun"),
        ("components.third = { type = \"gun\", range = \"1km\", rate = 9, rounds = 9, speed = \"900m/s\", damage = 1, spread = \"1deg\", turret = { base = \"coax\" } }", "components.third.turret.base: the component \"coax\" is carried by \"gun\" and cannot carry another one; possible are gun"),
        ("components.control = { type = \"fire_control\", weapons = [\"gun\"], engages = [\"ship\"], reaction = \"1s\", director_turret = { azimuth = [\"1deg\", \"2deg\"] } }", "components.control.director_turret.azimuth: azimuth must include 0deg, the direction of the mount"),
        ("motion.steering = { pivot = \"20deg/s\", radius = \"8m\" }", "motion.steering.radius: only one entry is allowed, found \"radius\" and \"pivot\""),
    ];
    for (change, expected) in cases {
        assert_eq!(problems_of_tank(change), [format!("units/own.toml:2: {expected}")], "{change}");
    }
    // Mistakes of several components are reported together, also beside a wrong name.
    let both = problems_of_tank("components.gun.turret.azimuth = [\"10deg\", \"40deg\"]\ncomponents.coax.turret.base = \"gnu\"\ncomponents.lookout.mount = \"eye\"");
    assert_eq!(both.len(), 3, "{both:#?}");
}

#[test]
fn cannons_reach_as_far_as_they_say() {
    // The shell reaches at most as far as it flies within its lifetime.
    let [mistake] = &problems_of_tank("components.gun.range = [\"5m\", \"20km\"]")[..] else { panic!("not one mistake") };
    assert!(mistake.starts_with("units/own.toml:2: components.gun.range: the \"range\" ends at 20km, but the shell \"a:shell\" only reaches "), "{mistake}");
    let most: f64 = mistake.split("only reaches ").nth(1).unwrap().split("km").next().unwrap().parse().unwrap();
    let range = |end: f64| problems_of_tank(&format!("components.gun.range = [\"5m\", \"{end:.1}km\"]"));
    assert!((3.0..8.1).contains(&most) && range(most).is_empty() && range(most + 0.2).len() == 1, "{mistake}");
    // The changed entry is blamed.
    assert!(problems_of_tank("components.gun.speed = \"90m/s\"")[0].starts_with("units/own.toml:2: components.gun.speed: "));
    assert!(problems_of_tank("components.gun.turret.elevation = [\"-5deg\", \"0deg\"]")[0].starts_with("units/own.toml:2: components.gun.turret.elevation: "));
    assert!(problems_of_tank("components.gun.range = { remove = true }").is_empty(), "no range promises nothing");
}

#[test]
fn rounds_of_guns_reach_as_far_as_they_say() {
    let [mistake] = &problems_of_tank("components.coax.range = \"9km\"")[..] else { panic!("not one mistake") };
    assert!(mistake.starts_with("units/own.toml:2: components.coax.range: the \"range\" ends at 9km, but a round only reaches "), "{mistake}");
    assert!(problems_of_tank("components.coax.lifetime = \"1s\"")[0].starts_with("units/own.toml:2: components.coax.lifetime: "), "the changed entry is blamed");
    assert!(problems_of_tank("components.coax = { range = \"9km\", turret = { remove = true } }").is_empty(), "a fixed gun is aimed by a human");
}

#[test]
fn units_start_beside_each_other() {
    let map = "name = \"Map\"\nsize = \"40km\"\nlayers.land = { type = \"plateau\", at = [0, 0], radius = \"5km\", height = \"20m\", blend = \"900m\" }\nobjects.shed = { unit = \"a:shed\", at = [500, 0] }";
    let shed = "name = \"Shed\"\nclass = \"structure\"\nsignature = { front = \"9m2\", side = \"9m2\", rear = \"9m2\" }\nmotion = { type = \"fixed\", body = [\"10m\", \"4m\", \"20m\"] }";
    let start = |units: &[(&str, &str, &str)], rest: &str| {
        let units: String = units.iter().map(|(name, unit, start)| format!("units.{name} = {{ unit = \"a:{unit}\", side = \"blue\", start = {start} }}\n")).collect();
        problems(&[("units/car.toml", CAR), ("units/shed.toml", shed), ("maps/map.toml", map), ("missions/own.toml", &format!("extends = \"a:good\"\n{units}{rest}"))])
    };
    let none = Vec::<String>::new();
    let beside = |east: f64| start(&[("x", "car", "{ at = [0, 0] }"), ("y", "car", &format!("{{ at = [{east}, 0] }}"))], "");
    assert_eq!(beside(2.5), none);
    assert_eq!(beside(1.0), ["missions/own.toml:3: units.y.start.at: the unit starts inside of the unit \"x\"; move it by at least 2m toward 90deg"]);
    assert_eq!(start(&[("x", "car", "{ at = [493, 0] }")], ""), none);
    assert_eq!(start(&[("x", "car", "{ at = [496, 0] }")], ""), ["missions/own.toml:2: units.x.start.at: the unit starts inside of the object \"shed\" of the map; move it by at least 3m toward 270deg"]);
    assert_eq!(start(&[("x", "shed", "{ at = [505, 0] }")], ""), none, "buildings may consist of several units");
    // An aircraft passes above.
    assert_eq!(start(&[("x", "good", "{ at = [500, 0], altitude = \"60m\", speed = \"200m/s\" }")], ""), none);
    let waiting = [("x", "car", "{ at = [0, 0] }, waits = true"), ("y", "car", "{ at = [0, 0] }, waits = true")];
    assert_eq!(start(&waiting, "triggers.a = { when = \"start\", do = [{ spawn = [\"x\"] }] }\ntriggers.b = { when = { time = \"60s\" }, do = [{ spawn = [\"y\"] }] }"), none, "the first one may have left");
    assert_eq!(start(&waiting, "triggers.a = { when = \"start\", do = [{ spawn = [\"x\", \"y\"] }] }").len(), 1);
}

#[test]
fn routes_lead_where_units_can_go() {
    let map = "name = \"Map\"\nsize = \"40km\"\nlayers.land = { type = \"plateau\", at = [0, 0], radius = \"3km\", height = \"20m\", blend = \"900m\" }\nplaces.bay = [0, \"9km\"]\nplaces.town = [0, 0]";
    let boat = "name = \"Boat\"\nclass = \"ship\"\nsignature = { front = \"9m2\", side = \"9m2\", rear = \"9m2\" }\nmotion = { type = \"ship\", length = \"100m\", beam = \"9m\", draft = \"4m\", center = [0, 1, 50], max_speed = \"30kt\", response = \"60s\", turning_radius = \"300m\" }";
    let from = |berth: &str, rest: &str| problems(&[("units/car.toml", CAR), ("units/boat.toml", boat), ("maps/map.toml", map), ("missions/own.toml", &format!("extends = \"a:good\"\nunits.car.unit = \"a:car\"\nunits.boat.unit = \"a:boat\"\nroutes.r = {{ points = [\"bay\", \"town\"], speed = \"9m/s\" }}\nunits.boat.start.at = \"{berth}\"\n{rest}\nunits.car.side = \"blue\"\nunits.car.start.at = \"town\"\nunits.boat.side = \"blue\""))]);
    let mission = |rest: &str| from("bay", rest);
    // Nobody follows the route, or only an aircraft does.
    assert_eq!(mission(""), Vec::<String>::new());
    assert_eq!(mission("units.hero.orders.route = \"r\""), Vec::<String>::new());
    assert_eq!(mission("units.car.orders.route = \"r\""), ["missions/own.toml:4: routes.r.points[0]: the vehicle \"car\" cannot reach this point in water that is 45.0m deep; it can only wade through 1.0m"]);
    let boat = ["missions/own.toml:4: routes.r.points[1]: the ship \"boat\" cannot reach this point on land; it needs water with a depth of at least 7m"];
    assert_eq!(mission("units.boat.orders.route = \"r\""), boat);
    assert_eq!(mission("triggers.t = { when = \"start\", do = [{ order = { unit = \"boat\", orders = { route = \"r\" } } }] }"), boat);
    // Of an unknown place, only the name is a mistake.
    assert_eq!(from("bya", ""), ["missions/own.toml:5: units.boat.start.at: the map has no place \"bya\"; did you mean \"bay\"?"]);
}

#[test]
fn maps_are_drawn_and_measured() {
    let folder = tempfile::tempdir().unwrap();
    let (packs, file) = (root().join("packs"), folder.path().join("map.png"));
    let on_map = |args: &[&str]| run(&[&packs, Path::new("--map")].into_iter().chain(args.iter().map(Path::new)).collect::<Vec<_>>());
    assert_eq!(on_map(&["example:strait", file.to_str().unwrap()]), (0, vec![file.display().to_string()]));
    let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&file).unwrap())).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert!(info.width == 1600 && info.height > 1600);
    // The picture reaches from the farthest place in the north to the same distance in the south.
    let at = |east: f64, north: f64| {
        let pixel = |v: f64| ((v + 29_400.0) / 58_800.0 * 1600.0) as usize;
        let i = 3 * (pixel(-north) * 1600 + pixel(east));
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };
    let [red, green, blue] = at(-2_300.0, -17_700.0);
    assert!(blue > green && green > red, "the sea is blue");
    let [red, _, blue] = at(-7_400.0, -7_400.0);
    assert!(red > blue, "land is not");

    assert_eq!(on_map(&["example:strait", "0", "-400"]), (0, vec!["[0, -400]: sea, 60.0m deep".to_string()]));
    assert_eq!(on_map(&["example:strait", "-9km", "-6km"]), (0, vec!["[-9000, -6000]: land, 12.0m high, with a slope of 0deg".to_string()]));
    for (args, code) in [(["example:strat", "0", "0"], 1), (["example:strait", "0", "x"], 1)] {
        assert_eq!(on_map(&args), (code, vec![]), "{args:?}");
    }
    assert_eq!(on_map(&["example:strait", "map.gif"]).0, 2);

    // A map with mistakes is drawn without the entries that have them, and every one of these is named.
    let write = |path: &str, text: &str| {
        let path = folder.path().join("packs").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("a/pack.toml", "name = \"A\"\nversion = \"1\"");
    write("a/surfaces/street.toml", "name = \"Street\"\ncolors = [\"#444444\"]\nroad = { width = \"5m\", shoulder = \"1m\", steepest = \"6deg\" }");
    write("a/maps/map.toml", "name = \"Map\"\nsize = \"10km\"\nlayers.flat = { type = \"plateau\", at = [0, 0], radius = \"2km\", height = \"20m\", blend = \"300m\" }\nroads.wet = { surface = \"a:street\", through = [[0, 0], [0, 4000]] }\nroads.lost = { surface = \"a:street\", course = \"search\", through = [[0, 0], [4000, 0]] }\nroads.good = { surface = \"a:street\", through = [[-900, 0], [0, 0]] }\nobjects.none = { prop = \"a:none\", at = [0, 0] }");
    let broken = |args: &[&str]| run(&[&folder.path().join("packs"), Path::new("--map"), Path::new("a:map")].into_iter().chain(args.iter().map(Path::new)).collect::<Vec<_>>());
    let faulty = folder.path().join("faulty.png");
    let (code, lines) = broken(&[faulty.to_str().unwrap()]);
    assert!(code == 0 && lines.len() == 4 && faulty.is_file(), "{lines:#?}");
    for (line, part) in lines.iter().zip(["map.toml:4: roads.wet: the road leads through the sea", "map.toml:5: roads.lost: there is no way from", "map.toml:7: objects.none.prop: there is no prop \"a:none\"", "faulty.png"]) {
        assert!(line.contains(part), "{line} instead of {part}");
    }
    assert_eq!(broken(&["0", "0"]).0, 0);

    // A part of the map around the place on land, without any sea.
    let place = file.to_str().unwrap();
    assert_eq!(on_map(&["example:strait", place, "-9km", "-6km", "300m"]).0, 0);
    let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&file).unwrap())).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    let blue = pixels[..3 * 1600 * 1600].chunks(3).filter(|p| p[2] > p[0].saturating_add(40)).count();
    assert!(blue < 1600 * 16, "{blue} pixels look like the sea");
    for wrong in ["0m", "-3km", "wide"] {
        assert_ne!(on_map(&["example:strait", place, "-9km", "-6km", wrong]).0, 0, "{wrong}");
    }
}

#[test]
fn beaches_are_listed_for_a_ship_and_its_cargo() {
    let packs = root().join("packs");
    let list = |args: &[&str]| run(&[&packs, Path::new("--beaches")].into_iter().chain(args.iter().map(Path::new)).collect::<Vec<_>>());
    let (code, all) = list(&["std:kalvessa", "std:landing_ship"]);
    let (with_tank, fit) = list(&["std:kalvessa", "std:landing_ship", "std:tank"]);
    assert!(code == 0 && with_tank == 0 && !fit.is_empty() && fit.len() < all.len(), "{} of {} beaches", fit.len(), all.len());
    assert!(fit.iter().all(|line| line.starts_with("at = [") && line.contains("], heading = \"") && line.ends_with("deg\"")), "{fit:#?}");
    for wrong in [["std:kalvesa", "std:landing_ship"], ["std:kalvessa", "std:tank"], ["std:kalvessa", "std:landing_shop"]] {
        assert_eq!(list(&wrong), (1, vec![]), "{wrong:?}");
    }
}

#[test]
fn towns_and_roads_that_do_not_fit_are_reported() {
    let map = "name = \"Map\"\nsize = \"10km\"\nlayers.flat = { type = \"plateau\", at = [0, 0], radius = \"2km\", height = \"20m\", blend = \"300m\" }\nroads.main = { surface = \"a:street\", through = [[-900, 0], [0, 0], [-880, 12]] }\ntowns.big = { name = \"Big\", at = [\"1km\", 0], radius = \"60m\", houses = 400, style = \"a:town\" }\n";
    let folder = tempfile::tempdir().unwrap();
    let file = |path: &str| folder.path().join("a").join(path);
    write(file("pack.toml"), "name = \"a\"\nversion = \"1\"");
    write(file("maps/map.toml"), map);
    write(file("models/box/model.toml"), "file = \"box.glb\"");
    std::fs::copy(root().join("packs/std/models/cottage_1/cottage_1.glb"), file("models/box/box.glb")).unwrap();
    write(file("props/hut.toml"), "name = \"Hut\"\nmodel = \"a:box\"\nsolids.walls = { size = [\"8m\", \"5m\", \"8m\"] }");
    write(file("surfaces/street.toml"), "name = \"Street\"\ncolors = [\"#777777\"]\nroad = { width = \"6m\" }");
    write(file("styles/town.toml"), "name = \"Town\"\nstreet = \"a:street\"\nground = \"a:street\"\ngap = [\"3m\", \"5m\"]\nsetback = [\"2m\", \"3m\"]\nback = [\"5m\", \"8m\"]\nhouses.hut = { prop = \"a:hut\" }");
    let (code, lines) = run(&[folder.path()]);
    let found = |line: &str, start: &str| lines.iter().any(|l| l.replace('\\', "/").contains(line) && l.contains(start));
    assert!(code == 1 && lines.len() == 3, "{lines:#?}");
    assert!(found("a/maps/map.toml:4: roads.main.through: the road turns with a radius of ", "; move the points around this place farther apart"), "{lines:#?}");
    assert!(found("a/maps/map.toml:5: towns.big.houses: only ", " of 400 houses find a place within 60m; raise the radius, "), "{lines:#?}");
    assert_eq!(lines[2], "1 pack, 0 units, 1 model, 1 prop, 1 surface, 1 style, 1 map, 0 missions: 2 problems");

    // A town that is smaller than a street, and a map that is not to blame for a group with a mistake.
    write(file("maps/map.toml"), "name = \"Map\"\nsize = \"10km\"\nlayers.flat = { type = \"plateau\", at = [0, 0], radius = \"2km\", height = \"20m\", blend = \"300m\" }\ntowns.tiny = { name = \"Tiny\", at = [0, 0], radius = \"20m\", houses = 3, style = \"a:town\" }\n");
    write(file("compositions/yard.toml"), "name = \"Yard\"\nprops.hut = { prop = \"a:hut\", at = [\"9km\", 0] }");
    write(file("maps/other.toml"), "extends = \"a:map\"\ntowns.tiny = { remove = true }\ngroups.yard = { composition = \"a:yard\", at = [0, 0] }\nlines.huts = { prop = \"a:hut\", spacing = \"0.5m\", points = [[0, 0], [1, 0]] }");
    let (_, lines) = run(&[folder.path()]);
    let found = |line: &str, start: &str| lines.iter().any(|l| l.replace('\\', "/").contains(line) && l.contains(start));
    assert!(lines.len() == 3 && found("a/maps/map.toml:4: towns.tiny.houses: only 0 of 3 houses", "") && found("a/compositions/yard.toml:2: props.hut.at[0]: ", "between -5km and 5km"), "{lines:#?}");

    // Whatever cannot be built names its line.
    write(file("compositions/yard.toml"), "name = \"Yard\"\nprops.hut = { prop = \"a:hut\", at = [0, 0] }");
    write(file("maps/map.toml"), "name = \"Map\"\nsize = \"400km\"\nlines.huts = { prop = \"a:hut\", spacing = \"0.5m\", points = [[0, 0], [190000, 0], [0, 190000]] }");
    write(file("maps/other.toml"), "extends = \"a:map\"\nlines.huts = { remove = true }\nroads.r = { surface = \"a:street\", through = [[0, 0], [0, 900]] }");
    let (_, lines) = run(&[folder.path()]);
    let found = |line: &str, start: &str| lines.iter().any(|l| l.replace('\\', "/").contains(line) && l.contains(start));
    assert!(lines.len() == 3 && found("a/maps/map.toml:3: lines.huts: with this entry", "more than 500000 things") && found("a/maps/other.toml:3: roads.r: the road leads through the sea", ""), "{lines:#?}");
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

    // The boat of the mission has a cannon with a shell of this pack, and no missiles.
    let boat = unit(&mission.units["heron"].unit.0);
    let Component::Launcher(cannon) = &boat.components["gun"] else { panic!("not a launcher") };
    assert_eq!(cannon.unit, "example:shell_57".into());
    assert!(cannon.turret.is_some() && !boat.components.contains_key("gannet") && mission.units["heron"].playable);
}
