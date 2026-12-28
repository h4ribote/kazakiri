//! Loading of small packs: how definitions are combined, and what is said about mistakes.

use kazakiri_data::map::Layer;
use kazakiri_data::mission::{Condition, Mark, Start};
use kazakiri_data::unit::{Block, Component, Motion, logic::Law, motion::Missile};
use kazakiri_data::{Id, Library, Problem, Unit};
use std::path::PathBuf;

/// Packs in a temporary directory.
struct Packs(tempfile::TempDir);

const MISSILE: &str = r#"
name = "Missile"
class = "missile"
signature = { front = "0.1m2", side = "0.2m2", rear = "0.1m2" }
[motion]
type = "missile"
stages = [{ acceleration = "20g", time = "3s" }]
drag = 0.0005
max_load = 10
lifetime = "60s"
[components.seeker]
type = "radar"
band = "x"
range = "9km"
[components.warhead]
type = "warhead"
damage = 100
radius = "20m"
fuse = "8m"
[logic]
steer = { block = "guide", input = "seeker.track", law = { pro_nav = 4 } }
"seeker.on" = { block = "compare", input = "self.time", above = "2s" }
"#;

const HOUSE: &str = r#"
name = "House"
class = "structure"
signature = { front = "9m2", side = "9m2", rear = "9m2" }
motion = { type = "fixed" }
"#;

const POST: &str = r#"
extends = "a:house"
name = "Post"
components.seeker = { type = "radar", band = "x", range = "9km" }
"#;

const BOAT: &str = r#"
name = "Boat"
class = "ship"
signature = { front = "9m2", side = "9m2", rear = "9m2" }
motion = { type = "ship", length = "60m", beam = "9m", draft = "3m", center = [0, 1, 30], max_speed = "40kt", response = "20s", turning_radius = "200m" }
[components.cannon]
type = "launcher"
unit = "b:shell"
count = 9
speed = "800m/s"
against = ["ship"]
turret = { pivot = [0, 5, 10] }
[components.gun]
type = "gun"
range = "1km"
rate = 9
rounds = 90
speed = "900m/s"
damage = 9
spread = "1deg"
turret = {}
[components.one]
type = "fire_control"
weapons = ["cannon"]
engages = ["ship"]
reaction = "1s"
[components.two]
type = "fire_control"
weapons = ["gun"]
engages = ["missile"]
reaction = "1s"
"#;

const PLANE: &str = r#"
name = "Plane"
class = "aircraft"
signature = { front = "4m2", side = "15m2", rear = "8m2" }
[motion]
type = "aircraft"
center = [0, 2, 11]
length = "19m"
mass = { empty = "17t", fuel = "7t" }
wing = { area = "48m2", span = "12m", stall = "21deg" }
engine = { dry = "128kN", reheat = "216kN", dry_flow = "3kg/s", reheat_flow = "11kg/s", spool = "2s" }
performance = { dry_speed = "0.9mach", sea_speed = "1.1mach", high_speed = "2mach", altitude = "11km", landing_speed = "138kt", roll_rate = "210deg/s", max_load = 8, min_load = -3 }
legs = [{ at = [0, 0, 6] }, { at = [-1, 0, 12] }, { at = [1, 0, 12] }]
hull = [[0, 2, 0]]
[components.radar]
type = "radar"
band = "x"
range = "9km"
[components.rack]
type = "launcher"
unit = "a:missile"
count = 4
[components.gun]
type = "gun"
range = "1km"
rate = 9
rounds = 90
speed = "900m/s"
damage = 9
spread = "1deg"
"#;

const MAP: &str = r#"
name = "Map"
size = "10km"
[layers.first]
type = "island"
at = [0, 0]
radius = "1km"
peak = "100m"
[layers.second]
type = "island"
at = ["2km", 0]
radius = "1km"
peak = "100m"
[layers.third]
type = "plateau"
at = [0, 0]
radius = "300m"
height = "10m"
blend = "50m"
[airfields.home]
name = "Home"
at = [0, 0]
heading = "0deg"
elevation = "5m"
"#;

const FENCE: &str = r#"
name = "Fence"
model = "a:box"
joint = "3m"
solids.boards = { size = ["0.2m", "1m", "3m"] }
"#;

const STREET: &str = r##"
name = "Street"
colors = ["#555555"]
road = { width = "6m" }
"##;

const BIRCH: &str = r##"
name = "Birch"
form = "ball"
height = ["8m", "14m"]
width = 0.5
leaves = ["#456030", "#789050"]
"##;

const HAMLET: &str = r#"
name = "Hamlet"
street = "a:street"
houses.hut = { prop = "a:hut" }
gap = ["6m", "9m"]
setback = ["3m", "5m"]
back = ["6m", "9m"]
ground = "a:street"
"#;

const YARD: &str = r#"
name = "Yard"
floors.ground = { surface = "a:street", outline = [[-9, -9], [9, -9], [9, 9], [-9, 9]] }
props.hut = { prop = "a:hut", at = [0, 0] }
lines.fence = { prop = "a:fence", points = [[-9, 9], [9, 9]] }
"#;

const MISSION: &str = r##"
name = "Mission"
map = "a:map"
player = "hero"
sides = { blue = { name = "Blue", color = "#0000ff" }, red = { name = "Red", color = "#ff0000", enemies = ["blue"] } }
[units.hero]
unit = "a:plane"
side = "blue"
start = { at = [0, 0], altitude = "1km", speed = "200m/s" }
[units.late]
unit = "a:post"
side = "red"
start = { at = [0, "5km"] }
waits = true
[routes.patrol]
points = [[0, 0], [100, 100]]
speed = "10m/s"
[zones.goal]
at = [0, 0]
radius = "100m"
[objectives.win]
text = "Win"
[triggers.begin]
when = "start"
do = [{ spawn = ["late"] }, { complete = "win" }]
"##;

impl Packs {
    /// A pack "a" without content and packs with the given names that require it.
    fn new(mods: &[&str]) -> Packs {
        let packs = Packs(tempfile::tempdir().unwrap());
        packs.write("a/pack.toml", "name = \"a\"\nversion = \"1\"");
        for name in mods {
            packs.write(&format!("{name}/pack.toml"), &format!("name = \"{name}\"\nversion = \"1\"\nrequires = [\"a\"]"));
        }
        packs
    }

    /// Pack "a" with one definition of every kind.
    fn full() -> Packs {
        let packs = Packs::new(&["b"]);
        packs.write("a/units/missile.toml", MISSILE);
        packs.write("a/units/house.toml", HOUSE);
        packs.write("a/units/post.toml", POST);
        packs.write("a/units/plane.toml", PLANE);
        packs.write("a/maps/map.toml", MAP);
        packs.write("a/missions/mission.toml", MISSION);
        packs.write("a/models/box/model.toml", "file = \"box.glb\"\nmounts = { nose = { at = [0, 0, -1] } }");
        packs.write_glb("a/models/box/box.glb", &["lid", "wheel_l", "wheel_r"]);
        packs.write("a/props/fence.toml", FENCE);
        packs.write("a/props/hut.toml", "name = \"Hut\"\nmodel = \"a:box\"\nsolids.walls = { size = [\"6m\", \"3m\", \"6m\"] }");
        packs.write("a/surfaces/street.toml", STREET);
        packs.write("a/plants/birch.toml", BIRCH);
        packs.write("a/styles/hamlet.toml", HAMLET);
        packs.write("a/compositions/yard.toml", YARD);
        packs
    }

    /// A GLB file without geometry.
    fn write_glb(&self, path: &str, nodes: &[&str]) {
        self.write_glb_with(path, nodes, &[]);
    }

    /// A GLB file without geometry that refers to pictures.
    fn write_glb_with(&self, path: &str, nodes: &[&str], pictures: &[&str]) {
        let nodes: Vec<String> = nodes.iter().map(|n| format!("{{\"name\":\"{n}\"}}")).collect();
        let pictures: Vec<String> = pictures.iter().map(|p| format!("{{\"uri\":\"{p}\"}}")).collect();
        let mut json = format!("{{\"asset\":{{\"version\":\"2.0\"}},\"nodes\":[{}],\"images\":[{}]}}", nodes.join(","), pictures.join(","));
        json += &" ".repeat(json.len().next_multiple_of(4) - json.len());
        let mut data = b"glTF".to_vec();
        for number in [2, json.len() as u32 + 20, json.len() as u32] {
            data.extend(number.to_le_bytes());
        }
        data.extend(b"JSON");
        data.extend(json.as_bytes());
        let path = self.0.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text.trim_start()).unwrap();
    }

    fn load(&self) -> Library {
        Library::load(self.0.path()).unwrap_or_else(|e| panic!("{e}"))
    }

    /// All mistakes, with paths relative to the directory of the packs.
    fn mistakes(&self) -> Vec<String> {
        let (library, mut problems) = Library::read(self.0.path());
        problems.extend(library.check());
        Problem::tidy(&mut problems);
        let root = format!("{}/", self.0.path().display());
        problems.iter().map(|p| p.to_string().replace('\\', "/").replace(&root, "")).collect()
    }

    /// The only mistake.
    #[track_caller]
    fn mistake(&self) -> String {
        let all = self.mistakes();
        assert_eq!(all.len(), 1, "{all:#?}");
        all.into_iter().next().unwrap()
    }
}

fn unit<'a>(library: &'a Library, id: &str) -> &'a Unit {
    &library.units[&Id::from(id)].value
}

fn missile(unit: &Unit) -> &Missile {
    match &unit.motion {
        Motion::Missile(m) => m,
        other => panic!("not a missile: {other:?}"),
    }
}

/// Mistake of a definition of a unit that extends the missile of pack "a".
#[track_caller]
fn mistake_in_heir(text: &str) -> String {
    let packs = Packs::full();
    packs.write("b/units/own.toml", &format!("extends = \"a:missile\"\n{text}"));
    packs.mistake()
}

/// Mistake of a definition of a mission that extends that of pack "a".
#[track_caller]
fn mistake_in_mission(text: &str) -> String {
    let packs = Packs::full();
    packs.write("b/missions/own.toml", &format!("extends = \"a:mission\"\n{text}"));
    packs.mistake()
}

#[track_caller]
fn assert_parts(message: &str, parts: &[&str]) {
    for part in parts {
        assert!(message.contains(part), "{part:?} is missing in: {message}");
    }
}

#[test]
fn content_without_mistakes_has_none() {
    assert_eq!(Packs::full().mistakes(), Vec::<String>::new());
}

#[test]
fn definitions_inherit_over_several_levels_and_packs() {
    let packs = Packs::full();
    packs.write("c/pack.toml", "name = \"c\"\nversion = \"1\"\nrequires = [\"b\"]");
    packs.write("b/units/long.toml", "extends = \"a:missile\"\nname = \"Long\"\n[motion]\nlifetime = \"2min\"\n[components.seeker]\nrange = \"15km\"");
    packs.write("c/units/agile.toml", "extends = \"b:long\"\nname = \"Agile\"\n[motion]\nmax_load = 30");
    let library = packs.load();
    let agile = unit(&library, "c:agile");
    assert_eq!((agile.name.get("en"), *missile(agile).lifetime, missile(agile).max_load, missile(agile).drag), ("Agile", 120.0, 30.0, 0.0005));
    let Component::Radar(seeker) = &agile.components["seeker"] else { panic!() };
    assert_eq!((*seeker.range, seeker.band.as_str()), (15000.0, "x"));
    assert_eq!((missile(unit(&library, "a:missile")).max_load, missile(unit(&library, "b:long")).max_load), (10.0, 10.0));
}

#[test]
fn abstract_definitions_may_be_incomplete() {
    let packs = Packs::full();
    packs.write("b/units/base.toml", "abstract = true\nclass = \"missile\"\nsignature = { front = \"1m2\", side = \"1m2\", rear = \"1m2\" }\n[motion]\ndrag = 0.001\nmax_load = 20");
    packs.write("b/units/own.toml", "extends = \"b:base\"\nname = \"Own\"\n[motion]\ntype = \"missile\"\nlifetime = \"9s\"\nstages = []");
    let library = packs.load();
    assert!(!library.units.contains_key(&"b:base".into()));
    assert_eq!(missile(unit(&library, "b:own")).max_load, 20.0);
}

#[test]
fn patches_change_the_original_and_its_heirs() {
    let packs = Packs::full();
    packs.write("a/units/heir.toml", "extends = \"a:missile\"\n[motion]\nlifetime = \"90s\"");
    packs.write("b/units/changes.toml", "patch = \"a:missile\"\n[motion]\nmax_load = 25\nlifetime = \"30s\"");
    let library = packs.load();
    let values = |id: &str| (missile(unit(&library, id)).max_load, *missile(unit(&library, id)).lifetime);
    assert_eq!((values("a:missile"), values("a:heir")), ((25.0, 30.0), (25.0, 90.0)));
    assert!(!library.units.contains_key(&"b:changes".into()));
}

#[test]
fn patches_apply_to_inherited_entries() {
    let packs = Packs::full();
    packs.write("a/units/heir.toml", "extends = \"a:missile\"\n[motion]\nlifetime = \"90s\"");
    packs.write("b/units/changes.toml", "patch = \"a:heir\"\nmotion = { max_load = 25 }\ncomponents = { warhead = { remove = true } }");
    let library = packs.load();
    let heir = unit(&library, "a:heir");
    assert_eq!((missile(heir).max_load, *missile(heir).lifetime, heir.components.len()), (25.0, 90.0, 1));
    assert_eq!(unit(&library, "a:missile").components.len(), 2);
}

#[test]
fn patches_apply_in_the_order_of_requirements_and_names() {
    let load = |packs: &Packs| missile(unit(&packs.load(), "a:missile")).max_load;
    let packs = Packs::full();
    packs.write("b/units/p.toml", "patch = \"a:missile\"\nmotion = { max_load = 1 }");
    packs.write("c/pack.toml", "name = \"c\"\nversion = \"1\"\nrequires = [\"a\"]");
    packs.write("c/units/p.toml", "patch = \"a:missile\"\nmotion = { max_load = 2 }");
    assert_eq!(load(&packs), 2.0);
    packs.write("b/pack.toml", "name = \"b\"\nversion = \"1\"\nrequires = [\"a\", \"c\"]");
    assert_eq!(load(&packs), 1.0);
}

#[test]
fn two_patches_may_remove_the_same_entry() {
    let packs = Packs::full();
    packs.write("c/pack.toml", "name = \"c\"\nversion = \"1\"\nrequires = [\"a\"]");
    for name in ["b", "c"] {
        packs.write(&format!("{name}/units/p.toml"), "patch = \"a:missile\"\ncomponents = { warhead = { remove = true } }");
    }
    assert_eq!(unit(&packs.load(), "a:missile").components.len(), 1);
}

#[test]
fn layers_keep_their_order() {
    let packs = Packs::full();
    packs.write(
        "b/maps/own.toml",
        "extends = \"a:map\"\n[layers.fourth]\ntype = \"island\"\nat = [0, 0]\nradius = \"1km\"\npeak = \"9m\"\n[layers.first]\ntype = \"plateau\"\nat = [0, 0]\nradius = \"1m\"\nheight = \"1m\"\nblend = \"10m\"\n[layers.second]\nremove = true",
    );
    let library = packs.load();
    let layers = |id: &str| library.maps[&id.into()].value.layers.keys().cloned().collect::<Vec<_>>();
    assert_eq!((layers("a:map"), layers("b:own")), (vec!["first".into(), "second".into(), "third".into()], vec!["first".into(), "third".into(), "fourth".into()]));
    assert!(matches!(library.maps[&"b:own".into()].value.layers["first"], Layer::Plateau { .. }), "a changed type replaces the whole entry");
}

#[test]
fn another_form_replaces_the_whole_entry() {
    let packs = Packs::full();
    packs.write(
        "b/units/own.toml",
        "extends = \"a:missile\"\n[logic]\nsteer = { law = { pursuit = 2 } }\n\"seeker.on\" = { block = \"present\", input = \"launch.track\" }\n[components.warhead]\ntype = \"jammer\"\nband = \"x\"\nrange = \"1km\"",
    );
    packs.write("b/missions/own.toml", "extends = \"a:mission\"\nunits.hero.start = { runway = \"home\" }\nunits.late.start = { heading = \"90deg\" }\ntriggers.begin.when = { time = \"5s\" }");
    let library = packs.load();
    let own = unit(&library, "b:own");
    assert!(matches!(&own.logic["steer"], Block::Guide { input, law: Law::Pursuit(gain) } if input == "seeker.track" && *gain == 2.0), "{:?}", own.logic);
    assert!(matches!(&own.logic["seeker.on"], Block::Present { .. }));
    assert!(matches!(&own.components["warhead"], Component::Jammer(_)));
    let mission = &library.missions[&"b:own".into()].value;
    assert!(matches!(&mission.units["hero"].start, Start::Runway(field) if field == "home"));
    assert!(matches!(&mission.units["late"].start, Start::At(p) if p.at.north == 5000.0 && *p.heading > 1.5));
    assert!(matches!(&mission.triggers["begin"].when, Condition::Time(t) if **t == 5.0));
}

#[test]
fn inherited_files_stay_where_they_are() {
    let packs = Packs::full();
    packs.write("b/models/crate/model.toml", "extends = \"a:box\"\nmounts = { tail = { at = [0, 0, 1] } }");
    packs.write("b/models/flat.toml", "extends = \"a:box\"");
    packs.write("b/models/new/model.toml", "extends = \"a:box\"\nfile = \"new.glb\"");
    packs.write_glb("b/models/new/new.glb", &[]);
    assert_eq!(packs.mistakes(), Vec::<String>::new());
    let library = packs.load();
    let file = |id: &str| {
        let entry = &library.models[&id.into()];
        (entry.value.file.clone(), entry.folder.join(&entry.value.file).canonicalize().unwrap())
    };
    let original: PathBuf = packs.0.path().join("a/models/box/box.glb").canonicalize().unwrap();
    assert_eq!(file("a:box"), ("box.glb".into(), original.clone()));
    assert_eq!((file("b:crate").1, file("b:flat").1), (original.clone(), original));
    assert_eq!(file("b:new").0, "new.glb");
}

#[test]
fn unknown_keys_get_a_suggestion() {
    assert_eq!(mistake_in_heir("[motion]\nmax_lod = 3"), "b/units/own.toml:3: motion.max_lod: unknown name \"max_lod\"; did you mean \"max_load\"?");
    assert_eq!(mistake_in_heir("[motion]\nmax_load = 2\nmax_lod = 3"), "b/units/own.toml:4: motion.max_lod: unknown name \"max_lod\"; did you mean \"max_load\"?");
    assert_eq!(mistake_in_heir("[components.seeker]\nperiod = \"1s\"\n[component.nose]\ntype = \"radar\""), "b/units/own.toml:4: component: unknown name \"component\"; did you mean \"components\"?");
    assert_eq!(mistake_in_heir("[components.seeker]\nhealth = 8"), "b/units/own.toml:3: components.seeker.health: unknown name \"health\"; it belongs to the top of the file, above the first [table]");
    assert!(mistake_in_heir("health = 8\n[components.seeker]\nhealth = 8").starts_with("b/units/own.toml:4: components.seeker.health: unknown name \"health\"; known: "), "the top of the file has it already");
    assert_eq!(mistake_in_heir("[logic]\nseeker.on = { block = \"present\", input = \"launch.track\" }"), "b/units/own.toml:3: logic.seeker: \"block\" is missing; a name with a dot is written in quotes, as in \"seeker.on\"");
    let packs = Packs::full();
    packs.write("a/units/missile.toml", &MISSILE.replace("max_load", "max_lod"));
    assert_eq!(packs.mistake(), "a/units/missile.toml:8: motion.max_lod: unknown name \"max_lod\"; did you mean \"max_load\"?");
}

#[test]
fn mistakes_inside_of_components_and_blocks_have_their_place() {
    assert_eq!(mistake_in_heir("[components.seeker]\nrange = \"9\""), "b/units/own.toml:3: components.seeker.range: expected a number with one of the units m, km, mm, ft, nm, in quotes, found the text \"9\"");
    assert_eq!(mistake_in_heir("[logic]\nsteer = { law = { pro_naw = 3 } }"), "b/units/own.toml:3: logic.steer.law.pro_naw: unknown name \"pro_naw\"; did you mean \"pro_nav\"?");
    assert_parts(&mistake_in_heir("[logic]\nsteer.law = { pro_nav = 3, pursuit = 3 }"), &["logic.steer.law.pro_nav: only one entry is allowed, found \"pro_nav\" and \"pursuit\""]);
    assert_parts(&mistake_in_heir("[logic]\n\"seeker.on\" = { above = true }"), &["own.toml:3: logic.\"seeker.on\".above: expected a number or", "found true"]);
    assert_parts(&mistake_in_heir("[components.nose]\ntype = \"rader\""), &["own.toml:3: components.nose.type: unknown name \"rader\"; did you mean \"radar\"?"]);
    assert_parts(&mistake_in_heir("[components.nose]\ntpye = \"radar\""), &["own.toml:3: components.nose.tpye: unknown name \"tpye\"; did you mean \"type\"?"]);
    assert_parts(&mistake_in_heir("[components.nose]\nband = \"x\""), &["own.toml:2: components.nose: \"type\" is missing; known: radar, optic, sonar, jammer, "]);
    assert_parts(&mistake_in_heir("[logic]\nsteer = { block = \"fly\" }"), &["logic.steer.block: unknown name \"fly\"; known: select, range, compare, "]);
    assert_parts(&mistake_in_heir("components.seeker.detects = [\"ship\", \"plane\"]"), &["components.seeker.detects[1]: unknown name \"plane\"; known: aircraft, ship"]);
    assert_parts(&mistake_in_heir("components.seeker.elevation = [\"1deg\"]"), &["components.seeker.elevation: expected 2 values, found 1"]);
}

#[test]
fn mistakes_inside_of_conditions_have_their_place() {
    assert_parts(&mistake_in_mission("triggers.begin.when = { all = [{ time = \"3s\" }, { airborn = \"hero\" }] }"), &["triggers.begin.when.all[1].airborn: unknown name \"airborn\"; did you mean \"airborne\"?"]);
    assert_parts(&mistake_in_mission("triggers.begin.when = [\"start\"]"), &["triggers.begin.when: expected text or a table, found a list; combine several with { all = [...] } or { any = [...] }"]);
    assert_parts(&mistake_in_mission("triggers.begin.when = \"airborne\""), &["triggers.begin.when: \"airborne\" needs a value and is written as { airborne = ... }"]);
    assert_parts(&mistake_in_mission("triggers.begin.when = \"begin\""), &["triggers.begin.when: unknown name \"begin\"; known: start, "]);
    assert_parts(&mistake_in_mission("triggers.begin.do = [{ message = { txt = \"x\" } }]"), &["triggers.begin.do[0].message.txt: unknown name \"txt\"; did you mean \"text\"?"]);
    assert_parts(&mistake_in_mission("triggers.begin.do = [{}]"), &["triggers.begin.do[0]: one entry is missing; known: message, spawn, "]);
    assert_parts(&mistake_in_mission("units.hero.start = { at = [\"x\", 1] }"), &["units.hero.start.at[0]: expected a number or a number with one of the units m, km, mm, ft, nm, in quotes, found the text \"x\""]);
    assert_parts(&mistake_in_mission("units.hero.start = { runwya = \"home\" }"), &["units.hero.start.runwya: unknown name \"runwya\"; did you mean \"runway\"?"]);
    assert_parts(&mistake_in_mission("environment = { visibilty = \"1km\" }"), &["environment.visibilty: unknown name \"visibilty\"; did you mean \"visibility\"?"]);
}

#[test]
fn values_have_to_be_sensible() {
    assert_parts(&mistake_in_heir("health = nan"), &["own.toml:2: health: expected a finite number, found nan"]);
    assert_parts(&mistake_in_heir("components.rack = { type = \"launcher\", unit = \"a:missile\", count = -1 }"), &["components.rack.count: -1 is out of range; the value must be between 0 and 5000"]);
    assert_parts(&mistake_in_heir("components.seeker.azimuth = \"200deg\""), &["components.seeker.azimuth: \"200deg\" is out of range; the value must be above 0deg and at most 180deg"]);
    assert_parts(&mistake_in_mission("order = 3000000000"), &["order: 3000000000 is out of range; the value must be at most 2147483647"]);
    assert_parts(&mistake_in_heir("components.rack = { type = \"launcher\", unit = \"a:missile\", count = 1.5 }"), &["components.rack.count: expected a whole number, found 1.5"]);
    assert_parts(&mistake_in_heir("components.rack = { type = \"launcher\", unit = \"missile\", count = 1 }"), &["components.rack.unit: expected name of a definition as \"pack:name\""]);
    assert_parts(&mistake_in_mission("sides.blue.color = \"blue\""), &["sides.blue.color: expected a color as \"#rrggbb\", found the text \"blue\""]);
    assert_parts(&mistake_in_mission("zones.\"Goal 2\" = { at = [0, 0], radius = \"1m\" }"), &["zones.\"Goal 2\": \"Goal 2\" is not a valid name; expected lowercase letters"]);
}

/// Mistake of a unit that extends another one with a single change.
#[track_caller]
fn mistake_in(parent: &str, change: &str) -> String {
    let packs = Packs::full();
    packs.write("b/units/own.toml", &format!("extends = \"a:{parent}\"\n{change}"));
    packs.mistake()
}

#[test]
fn values_outside_of_their_range_are_mistakes() {
    let ship = "motion = { type = \"ship\", length = \"60m\", beam = \"9m\", draft = \"3m\", center = [0, 1, 30], max_speed = \"40kt\", response = \"20s\", turning_radius = \"200m\"";
    let gun = "components.g = { type = \"gun\", range = \"1km\", rate = 9, rounds = 9, speed = \"900m/s\", damage = 9, spread = \"1deg\"";
    let negative = |unit: &str| format!("expected a number of 0 or more with one of the units {unit}, in quotes, found the text");
    let cases = [
        ("missile", "health = -5", "health: -5 is out of range; the value must be above 0".to_string()),
        ("missile", "health = 0", "health: 0 is out of range; the value must be above 0".into()),
        ("missile", "size = \"0m\"", "size: \"0m\" is out of range; the value must be above 0m".into()),
        ("missile", "signature.front = \"-1m2\"", format!("signature.front: {}", negative("m2, ft2"))),
        ("missile", "motion.lifetime = \"-1s\"", format!("motion.lifetime: {}", negative("s, min"))),
        ("missile", "motion.lifetime = \"0s\"", "motion.lifetime: \"0s\" is out of range; the value must be above 0s and at most 60min".into()),
        ("missile", "motion.lifetime = \"61min\"", "motion.lifetime: \"61min\" is out of range; the value must be above 0s and at most 60min".into()),
        ("missile", "motion.stages = [{ acceleration = \"600g\", time = \"9s\" }]", "motion.stages[0].acceleration: \"600g\" is out of range; the value must be at most 500g".into()),
        ("missile", "motion.stages = [{ acceleration = \"6g\", time = \"9s\", speed = \"16mach\" }]", "motion.stages[0].speed: \"16mach\" is out of range; the value must be above 0m/s and at most 15mach".into()),
        ("missile", "motion.center = [0, 1e300, 0]", "motion.center[1]: 1e300 is out of range; the value must be between -1000 and 1000".into()),
        ("missile", "components.warhead.radius = \"11km\"", "components.warhead.radius: \"11km\" is out of range; the value must be above 0m and at most 10km".into()),
        ("plane", "components.rack.speed = \"4000m/s\"", "components.rack.speed: \"4000m/s\" is out of range; the value must be at most 3000m/s".into()),
        ("house", &format!("{} }}", gun.replace("rate = 9", "rate = 1e12")), "components.g.rate: 1000000000000.0 is out of range; the value must be above 0 and at most 500".into()),
        ("house", &format!("{} }}", gun.replace("rounds = 9", "rounds = 4000000000")), "components.g.rounds: 4000000000 is out of range; the value must be between 0 and 100000".into()),
        ("house", &format!("{} }}", gun.replace("900m/s", "3001m/s")), "components.g.speed: \"3001m/s\" is out of range; the value must be above 0m/s and at most 3000m/s".into()),
        ("house", &format!("{gun}, drag = 0.05 }}"), "components.g.drag: with a drag of 0.05 and a speed of 900m/s, what is fired stops in front of the muzzle; both multiplied must be at most 10".into()),
        ("house", &format!("{} }}", ship.replace("60m", "2km")), "motion.length: \"2km\" is out of range; the value must be above 0m and at most 1km".into()),
        ("missile", "motion.drag = 2", "motion.drag: 2 is out of range; the value must be between 0 and 0.05".into()),
        ("missile", "motion.stages = [{ acceleration = \"-2g\", time = \"9s\", speed = \"1mach\" }]", format!("motion.stages[0].acceleration: {}", negative("m/s2, g"))),
        ("missile", "components.seeker.range = \"-3km\"", "components.seeker.range: \"-3km\" is out of range; the value must be above 0m".into()),
        ("missile", "components.seeker.elevation = [\"30deg\", \"-50deg\"]", "components.seeker.elevation: the second value must be above the first, found \"30deg\" and \"-50deg\"".into()),
        ("missile", "components.seeker.elevation = [\"0deg\", \"2rad\"]", "components.seeker.elevation[1]: \"2rad\" is out of range; the value must be between -90deg and 90deg".into()),
        ("missile", "components.seeker.beam = \"0deg\"", "components.seeker.beam: \"0deg\" is out of range; the value must be above 0deg and at most 180deg".into()),
        ("missile", "components.seeker.turn_rate = \"-1deg/s\"", format!("components.seeker.turn_rate: {}", negative("deg/s, rad/s"))),
        ("missile", "components.warhead.damage = -350", "components.warhead.damage: -350 is out of range; the value must be at least 0".into()),
        ("missile", "logic.steer.law = { pro_nav = -4 }", "logic.steer.law.pro_nav: -4 is out of range; the value must be above 0".into()),
        ("plane", "components.rack.range = [\"9km\", \"1000m\"]", "components.rack.range: the second value must be above the first, found \"9km\" and \"1000m\"".into()),
        ("plane", "components.rack.count = 5001", "components.rack.count: 5001 is out of range; the value must be between 0 and 5000".into()),
        ("plane", "motion.engine.spool = \"0s\"", "motion.engine.spool: \"0s\" is out of range; the value must be above 0s".into()),
        ("plane", "motion.performance.roll_rate = \"0deg/s\"", "motion.performance.roll_rate: \"0deg/s\" is out of range; the value must be above 0deg/s".into()),
        ("plane", "motion.performance.high_speed = \"0mach\"", "motion.performance.high_speed: \"0mach\" is out of range; the value must be above 0m/s".into()),
        ("plane", "motion.performance.max_load = 0", "motion.performance.max_load: 0 is out of range; the value must be above 1".into()),
        ("plane", "motion.wing.stall = \"0deg\"", "motion.wing.stall: \"0deg\" is out of range; the value must be ".into()),
        ("plane", "motion.wing.span = \"12km\"", "motion.wing.span: \"12km\" is out of range; the value must be between ".into()),
        ("plane", "motion.length = \"1m\"", "motion.length: \"1m\" is out of range; the value must be between ".into()),
        ("plane", "motion.hull = []", "motion.hull: expected at least 1 value, found 0".into()),
        ("house", &format!("{ship}, sinks_in = \"0s\" }}"), "motion.sinks_in: \"0s\" is out of range; the value must be above 0s".into()),
        ("house", &format!("{} }}", ship.replace("20s", "0s")), "motion.response: \"0s\" is out of range; the value must be above 0s".into()),
        ("house", &format!("{} }}", ship.replace("200m", "0m")), "motion.turning_radius: \"0m\" is out of range; the value must be above 0m".into()),
        ("house", &format!("{} }}", ship.replace("40kt", "0kt")), "motion.max_speed: \"0kt\" is out of range; the value must be above 0m/s".into()),
        ("house", &format!("{gun}, burst = \"0s\" }}"), "components.g.burst: \"0s\" is out of range; the value must be above 0s".into()),
        ("house", &format!("{} }}", gun.replace("900m/s", "0m/s")), "components.g.speed: \"0m/s\" is out of range; the value must be above 0m/s".into()),
        ("house", &format!("{gun}, caliber = \"155mm\" }}"), "components.g.caliber: \"155mm\" is out of range; the value must be above 0mm and at most 100mm".into()),
        ("house", &format!("{gun}, error = \"-1deg\" }}"), "components.g.error: \"-1deg\" is out of range; the value must be at least 0deg".into()),
        ("house", &format!("{gun}, turret = {{ azimuth = [\"9deg\", \"-9deg\"] }} }}"), "components.g.turret.azimuth: the second value must not be below the first, found \"9deg\" and \"-9deg\"".into()),
    ];
    for (parent, change, expected) in cases {
        let mistake = mistake_in(parent, change);
        assert!(mistake.starts_with(&format!("b/units/own.toml:2: {expected}")), "{change}: {mistake}");
    }
    assert_parts(&mistake_in_mission("zones.goal.altitude = [\"2km\", \"900m\"]"), &["own.toml:2: zones.goal.altitude: the second value must be above the first"]);
    assert_parts(&mistake_in_mission("environment.clouds = 1.5"), &["own.toml:2: environment.clouds: 1.5 is out of range; the value must be between 0 and 1"]);
    assert_parts(&mistake_in_mission("environment.visibility = \"20m\""), &["own.toml:2: environment.visibility: \"20m\" is out of range; the value must be between 100m and 100km"]);
    let packs = Packs::full();
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nlayers.first.radius = \"0m\"");
    assert_parts(&packs.mistake(), &["b/maps/own.toml:2: layers.first.radius: \"0m\" is out of range; the value must be above 0m"]);
    let packs = Packs::full();
    packs.write("b/models/own.toml", "extends = \"a:box\"\nmounts.nose.direction = [0, 0, 0]");
    assert_eq!(packs.mistake(), "b/models/own.toml:2: mounts.nose.direction: a direction needs a length above 0");
}

#[test]
fn values_at_the_edge_of_their_range_are_accepted() {
    let packs = Packs::full();
    packs.write(
        "b/units/own.toml",
        "extends = \"a:missile\"\nmotion = { drag = 0, center = [0, -1, 0], stages = [{ acceleration = \"0g\", time = \"1s\" }] }\ncomponents.seeker = { azimuth = \"180deg\", elevation = [\"-90deg\", \"90deg\"], minimum_speed = \"0m/s\", period = \"0s\" }\ncomponents.warhead = { fuse = \"0m\", damage = 0 }",
    );
    packs.write("b/units/post.toml", "extends = \"a:house\"\ncomponents.g = { type = \"gun\", range = \"1km\", rate = 9, rounds = 9, caliber = \"100mm\", speed = \"900m/s\", drag = 0, tracer = 0, damage = 9, spread = \"1deg\", error = \"0deg\", turret = { azimuth = [\"0deg\", \"0deg\"], elevation = [\"0deg\", \"0deg\"] } }");
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nlayers.third.height = \"-3m\"\nenvironment = { clouds = 0, sun_elevation = \"-10deg\" }");
    assert_eq!(packs.mistakes(), Vec::<String>::new());
}

#[test]
fn comparisons_need_the_unit_of_their_input() {
    let block = |input: &str, limit: &str| format!("[logic]\ndistance = {{ block = \"range\", input = \"seeker.track\" }}\nlast = {{ block = \"hold\", input = \"distance\", time = \"1s\" }}\none = {{ block = \"select\", first = [\"last\", \"distance\"] }}\nnear = {{ block = \"compare\", input = \"{input}\", {limit} }}");
    let wrong = [
        ("distance", "below = \"9s\"", "below: \"9s\" is a time, but \"distance\" is a length; write the limit like \"9km\", or as a plain number in m"),
        ("last", "above = \"9deg\"", "above: \"9deg\" is an angle, but \"last\" is a length"),
        ("one", "below = \"9kt\"", "below: \"9kt\" is a speed, but \"one\" is a length"),
        ("self.time", "above = \"2km\"", "above: \"2km\" is a length, but \"self.time\" is a time; write the limit like \"20s\", or as a plain number in s"),
        ("self.altitude", "above = \"2s\"", "above: \"2s\" is a time, but \"self.altitude\" is a length"),
        ("self.height", "above = \"2t\"", "above: \"2t\" is a mass, but \"self.height\" is a length"),
        ("self.speed", "above = \"2g\"", "above: \"2g\" is an acceleration, but \"self.speed\" is a speed; write the limit like \"250m/s\", or as a plain number in m/s"),
    ];
    for (input, limit, expected) in wrong {
        let mistake = mistake_in_heir(&block(input, limit));
        assert!(mistake.starts_with(&format!("b/units/own.toml:6: logic.near.{expected}")), "{mistake}");
    }
    for (input, limit) in [("distance", "above = \"1nm\", below = \"9km\""), ("self.time", "above = \"1min\""), ("self.speed", "above = \"300kt\""), ("self.height", "above = 90"), ("one", "above = -5, below = 9000")] {
        let packs = Packs::full();
        packs.write("b/units/own.toml", &format!("extends = \"a:missile\"\n{}", block(input, limit)));
        assert_eq!(packs.mistakes(), Vec::<String>::new(), "{input} {limit}");
    }
}

#[test]
fn independent_mistakes_are_reported_together() {
    let packs = Packs::full();
    packs.write("b/units/one.toml", "extends = \"a:missile\"\nhealt = 3\n[motion]\ndrag = \"low\"\nlifetime = 60");
    packs.write("b/units/two.toml", "name = \n[motion\n");
    packs.write("b/maps/three.toml", "extends = \"a:map\"\nsize = 3");
    packs.write("b/missions/four.toml", "extends = \"a:mission\"\nplayer = \"nobody\"");
    let all = packs.mistakes();
    let places: Vec<&str> = all.iter().map(|m| m.split(": ").next().unwrap()).collect();
    assert_eq!(places, ["b/maps/three.toml:2", "b/missions/four.toml:2","b/units/one.toml:2", "b/units/one.toml:4", "b/units/one.toml:5", "b/units/two.toml:1", "b/units/two.toml:2"], "{all:#?}");
    let error = Library::load(packs.0.path()).unwrap_err().to_string();
    assert!(error.starts_with("6 mistakes in the packs\n") && error.lines().count() == 7, "{error}");
}

#[test]
fn mistakes_name_the_file_that_contains_them() {
    // The mistake is in the parent and is reported once, although the child contains it as well.
    let packs = Packs::full();
    packs.write("a/units/missile.toml", &MISSILE.replace("\"60s\"", "60"));
    packs.write("b/units/own.toml", "extends = \"a:missile\"");
    assert_parts(&packs.mistake(), &["a/units/missile.toml:9: motion.lifetime: expected a number", "found 60"]);

    // The same holds for wrong references, also if the child comes first by name.
    let packs = Packs::full();
    packs.write("a/units/missile.toml", &format!("model = \"a:bok\"\n{}", MISSILE.trim_start()));
    packs.write("a/units/a_heir.toml", "extends = \"a:missile\"");
    assert_eq!(packs.mistake(), "a/units/missile.toml:1: model: there is no model \"a:bok\"; did you mean \"a:box\"?");

    // A mistake in a patch names the patch and what it changes.
    let packs = Packs::full();
    packs.write("b/units/changes.toml", "patch = \"a:missile\"\n[motion]\nlifetime = 60");
    assert_parts(&packs.mistake(), &["b/units/changes.toml:3: motion.lifetime: expected", "(in unit \"a:missile\" of a/units/missile.toml)"]);

    // An inherited value that only the child makes wrong names both files.
    let packs = Packs::full();
    packs.write("a/units/battery.toml", &format!("{HOUSE}[components.gun]\ntype = \"gun\"\nrange = \"1km\"\nrate = 9\nrounds = 9\nspeed = \"900m/s\"\ndamage = 9\nspread = \"1deg\"\nturret = {{}}\n[components.control]\ntype = \"fire_control\"\nweapons = [\"gun\"]\nengages = []\nreaction = \"1s\""));
    packs.write("b/units/own.toml", "extends = \"a:battery\"\ncomponents.gun.remove = true");
    assert_eq!(packs.mistake(), "a/units/battery.toml:16: components.control.weapons[0]: the unit has no launcher or gun \"gun\"; there are none (in unit \"b:own\" of b/units/own.toml)");
}

#[test]
fn removing_a_necessary_entry_blames_the_removal() {
    assert_eq!(mistake_in_heir("[motion]\nlifetime = { remove = true }"), "b/units/own.toml:3: motion: \"lifetime\" is missing");
    assert_eq!(mistake_in_heir("[components]\nwarheat = { remove = true }"), "b/units/own.toml:3: components.warheat: there is no \"warheat\" to remove; did you mean \"warhead\"?");
    assert_parts(&mistake_in_heir("[components]\nwarhead = { remove = false }"), &["components.warhead: an entry is removed with exactly { remove = true }"]);
}

#[test]
fn missing_entries_are_named() {
    let packs = Packs::full();
    packs.write("b/units/own.toml", &HOUSE.replace("class = \"structure\"", ""));
    assert_eq!(packs.mistake(), "b/units/own.toml:1: \"class\" is missing");
    assert_eq!(mistake_in_heir("[components.nose]\ntype = \"radar\"\nrange = \"1km\""), "b/units/own.toml:2: components.nose: \"band\" is missing");
}

#[test]
fn parents_and_targets_must_exist() {
    let packs = Packs::full();
    packs.write("b/units/own.toml", "extends = \"a:misile\"");
    assert_eq!(packs.mistake(), "b/units/own.toml:1: extends: there is no unit \"a:misile\"; did you mean \"a:missile\"?");
    packs.write("b/units/own.toml", "patch = \"a:tower\"");
    assert_eq!(packs.mistake(), "b/units/own.toml:1: patch: there is no unit \"a:tower\"; known: a:house, a:missile, a:plane, a:post");
    packs.write("b/units/own.toml", "extends = \"missile\"");
    assert_eq!(packs.mistake(), "b/units/own.toml:1: extends: expected the name of a definition as \"pack:name\", found the text \"missile\"");
    packs.write("b/units/own.toml", "patch = \"a:missile\"\nabstract = true");
    assert_eq!(packs.mistake(), "b/units/own.toml:2: abstract: a patch cannot contain \"abstract\"");
    packs.write("b/units/own.toml", "extends = \"a:missile\"\nabstract = 1");
    assert_eq!(packs.mistake(), "b/units/own.toml:2: abstract: expected true or false, found 1");
}

#[test]
fn heirs_of_unreadable_parents_are_not_blamed() {
    let packs = Packs::full();
    packs.write("a/units/missile.toml", "name = ");
    packs.write("b/units/own.toml", "extends = \"a:missile\"");
    packs.write("b/units/changes.toml", "patch = \"a:missile\"\nhealth = 3");
    assert_parts(&packs.mistake(), &["a/units/missile.toml:1: "]);
}

#[test]
fn definitions_cannot_extend_themselves() {
    let packs = Packs::full();
    packs.write("b/units/one.toml", "extends = \"b:two\"");
    packs.write("b/units/two.toml", "extends = \"b:three\"");
    packs.write("b/units/three.toml", "extends = \"b:two\"");
    assert_eq!(packs.mistake(), "b/units/three.toml:1: extends: a definition cannot extend itself: \"b:two\" extends \"b:three\" extends \"b:two\"");
}

#[test]
fn definitions_exist_once() {
    let packs = Packs::full();
    packs.write("a/units/house/unit.toml", HOUSE);
    assert_eq!(packs.mistake(), "a/units/house.toml: \"house\" is already defined in a/units/house/unit.toml");
}

#[test]
fn requirements_must_be_met() {
    let packs = Packs::full();
    packs.write("b/pack.toml", "name = \"b\"\nversion = \"1\"\nrequires = [\"aa\"]");
    packs.write("b/units/own.toml", "extends = \"aa:missile\"");
    assert_eq!(packs.mistake(), "b/pack.toml:3: requires[0]: there is no pack \"aa\"; did you mean \"a\"?");

    let packs = Packs::full();
    packs.write("b/pack.toml", "name = \"b\"\nversion = \"1\"\nrequires = [\"c\"]");
    packs.write("c/pack.toml", "name = \"c\"\nversion = \"1\"\nrequires = [\"a\", \"b\"]");
    assert_eq!(packs.mistake(), "b/pack.toml:3: requires[0]: \"b\" requires \"c\", which requires \"b\"");
}

#[test]
fn only_required_packs_can_be_used() {
    let packs = Packs::full();
    packs.write("b/pack.toml", "name = \"b\"\nversion = \"1\"");
    let expected = "\"a:missile\" belongs to the pack \"a\", which is not in \"requires\" of the pack \"b\"";
    packs.write("b/units/own.toml", "patch = \"a:missile\"\nhealth = 2");
    assert_eq!(packs.mistake(), format!("b/units/own.toml:1: patch: {expected}"));
    packs.write("b/units/own.toml", "extends = \"a:missile\"");
    assert_eq!(packs.mistake(), format!("b/units/own.toml:1: extends: {expected}"));
    packs.write("b/units/own.toml", &format!("{HOUSE}components.rack = {{ type = \"launcher\", unit = \"a:missile\", count = 1 }}"));
    assert_eq!(packs.mistake(), format!("b/units/own.toml:5: components.rack.unit: {expected}"));

    // A patch may bring in definitions of its own pack, which the changed pack does not know.
    let packs = Packs::full();
    packs.write("b/units/own.toml", HOUSE);
    packs.write("b/units/changes.toml", "patch = \"a:missile\"\ncomponents.rack = { type = \"launcher\", unit = \"b:own\", count = 1 }");
    assert_eq!(packs.mistakes(), Vec::<String>::new());
}

#[test]
fn names_consist_of_simple_characters() {
    let packs = Packs::full();
    packs.write("b/units/My House.toml", HOUSE);
    assert_eq!(packs.mistake(), "b/units/My House.toml: \"My House\" is not a valid name; expected lowercase letters, digits, \"_\" and \"-\"");
    let packs = Packs::full();
    packs.write("My Mod/pack.toml", "name = \"x\"\nversion = \"1\"");
    assert_parts(&packs.mistake(), &["My Mod: \"My Mod\" is not a valid name"]);
}

#[test]
fn misnamed_files_are_noticed() {
    let packs = Packs::full();
    packs.write("b/missions/own/mision.toml", MISSION);
    assert_eq!(packs.mistake(), "b/missions/own/mision.toml: unknown file; did you mean \"mission.toml\"?");
    let packs = Packs::full();
    packs.write("b/units/own.toml.txt", HOUSE);
    assert_eq!(packs.mistake(), "b/units/own.toml.txt: unknown file; the names of definitions end in \".toml\"");
    let packs = Packs::full();
    packs.write("b/units/own/readme.md", "");
    assert_eq!(packs.mistake(), "b/units/own: the folder contains no \"unit.toml\"");
    let packs = Packs::full();
    packs.write("b/unit/own.toml", HOUSE);
    assert_eq!(packs.mistake(), "b/unit: unknown folder; did you mean \"units\"?");
    let packs = Packs::full();
    packs.write("c/pak.toml", "");
    assert_eq!(packs.mistake(), "c: the folder contains no \"pack.toml\"");
    let packs = Packs::full();
    packs.write("b/units/own.txt", HOUSE);
    packs.write("b/units/notes.txt", "Things to do: build a house.");
    assert_eq!(packs.mistake(), "b/units/own.txt: unknown file; the names of definitions end in \".toml\"");
}

#[test]
fn definitions_outside_of_their_folders_are_noticed() {
    let outside = "a definition directly in the folder of the pack is not loaded; ";
    for (name, text, advice) in [
        ("own.toml", HOUSE, "move it to the folder \"units\""),
        ("changes.toml", "patch = \"a:missile\"\ncomponents.warhead.damage = 9", "move it to the folder \"units\""),
        ("isle.toml", MAP, "move it to the folder \"maps\""),
        ("sortie.toml", MISSION, "move it to the folder \"missions\""),
        ("box.toml", "file = \"box.glb\"\nmounts = {}", "move it to the folder \"models\""),
        ("own.txt", HOUSE, "move it to the folder \"units\""),
        ("fence.toml", FENCE, "move it to the folder \"props\""),
        ("street.toml", STREET, "move it to the folder \"surfaces\""),
        ("empty.toml", "", "definitions belong into one of the folders units, models, props, plants, surfaces, styles, compositions, maps, missions"),
        ("broken.toml", "name = ", "definitions belong into one of the folders units, models, props, plants, surfaces, styles, compositions, maps, missions"),
    ] {
        let packs = Packs::full();
        packs.write(&format!("b/{name}"), text);
        assert_eq!(packs.mistake(), format!("b/{name}: {outside}{advice}"));
    }
    let packs = Packs::full();
    packs.write("b/README.txt", "A pack with houses.");
    packs.write("b/LICENSE", "name = \"x\"");
    assert_eq!(packs.mistakes(), Vec::<String>::new());
}

#[test]
fn other_encodings_are_noticed() {
    let packs = Packs::full();
    std::fs::write(packs.0.path().join("a/units/house.toml"), b"class = \"structure\"\nname = \"\x89\xc6\"\n").unwrap();
    assert_eq!(packs.mistake(), "a/units/house.toml:2: the text has another encoding than UTF-8; save the file as UTF-8");
}

#[test]
fn missions_have_to_work() {
    let plane = "units.wing = { unit = \"a:plane\", side = \"blue\"";
    let cases = [
        ("units.late.unit = \"a:missile\"", "units.late.unit: \"a:missile\" is a missile, which exists only after a launcher has released it"),
        ("units.hero.unit = \"a:post\"", "player: the player can only lead aircraft, ships, vehicles, and fixed units with an optic, a launcher or a gun, but \"hero\" is none of them"),
        ("units.foe = { unit = \"a:plane\", side = \"red\", start = { at = [0, 0], speed = \"90m/s\" }, playable = true }", "units.foe.playable: the player can only take over units of the side \"blue\""),
        ("units.late.playable = true", "units.late.playable: the player can only take over aircraft, ships, vehicles, and fixed units with an optic, a launcher or a gun, but \"late\" is none of them"),
        ("sides.red.enemies = [\"blue\", \"red\"]", "sides.red.enemies[1]: the side \"red\" cannot be its own enemy"),
        ("units.late.start.at = [\"-206km\", 0]", "units.late.start.at: the start is too far away; it must lie within 200km of the edge of the map, which is 5km from its center"),
        ("units.late.waits = false\ntriggers.begin.do = [{ complete = \"win\" }]\ntriggers.x = { when = { airborne = \"late\" }, do = [] }", "triggers.x.when.airborne: the unit \"late\" cannot fly, so that this never becomes true"),
        ("triggers.x = { when = { any = [{ not = { landed = { unit = \"late\", airfield = \"home\" } } }] }, do = [] }", "triggers.x.when.any[0].not.landed.unit: the unit \"late\" cannot fly"),
        ("units.hero.orders.attack = [\"late\", \"hero\"]", "units.hero.orders.attack[1]: the unit \"hero\" is on the same side \"blue\""),
        (&format!("triggers.x = {{ when = \"start\", do = [{{ order = {{ unit = \"wing\", orders = {{ attack = [\"hero\"] }} }} }}] }}\n{plane}, start = {{ runway = \"home\" }} }}"), "triggers.x.do[0].order.orders.attack[0]: the unit \"hero\" is on the same side \"blue\""),
        ("units.late.orders.land = \"home\"", "units.late.orders.land: \"late\" is no aircraft, so that the order has no effect"),
        ("zones.woods = { at = [0, 0], radius = \"1km\" }\nunits.late.orders.orbit = \"woods\"", "units.late.orders.orbit: \"late\" is no aircraft with wings, and only these circle around a zone"),
        (
            &format!("zones.woods = {{ at = [0, 0], radius = \"1km\" }}\nroutes.round = {{ points = [[0, 0], [900, 900]], speed = \"90m/s\", repeat = true }}\n{plane}, start = {{ runway = \"home\" }}, orders = {{ route = \"round\", orbit = \"woods\" }} }}"),
            "units.wing.orders.orbit: the route \"round\" repeats, so that \"wing\" never comes to circle around the zone",
        ),
        ("zones.woods = { at = [0, 0], radius = \"1km\" }\nunits.hero.orders.bombard = \"woods\"", "units.hero.orders.bombard: \"hero\" has no fire control with a launcher that releases at places, which has \"lob\" or \"at_places = true\", so that the order has no effect"),
        ("units.tower = { unit = \"a:post\", side = \"blue\", start = { at = [900, 0] }, orders = { escort = \"hero\" } }", "units.tower.orders.escort: only airplanes carry out the order \"escort\""),
        ("zones.woods = { at = [0, 0], radius = \"1km\" }\nunits.late.orders.hunt = { classes = [\"aircraft\"], zone = \"woods\" }", "units.late.orders.hunt: only airplanes, ships and submarines carry out the order \"hunt\""),
        ("units.hero.orders.escort = \"hero\"", "units.hero.orders.escort: a unit cannot escort itself"),
        ("units.hero.orders.escort = \"late\"", "units.hero.orders.escort: the unit \"late\" is on the side \"red\", and \"hero\" on the side \"blue\""),
        ("triggers.begin.do = [{ complete = \"win\" }]", "units.late.waits: no trigger spawns this unit, so that it never appears; a trigger does it with { spawn = [\"late\"] }"),
        ("triggers.begin.do = [{ spawn = [\"late\"] }, { fail = \"win\" }, { end = { success = false } }]", "objectives.win: no trigger completes this objective, so that the mission cannot succeed; a trigger does it with { complete = \"win\" }, or \"required = false\" makes it optional"),
        (&format!("units.hero.start = {{ runway = \"home\" }}\n{plane}, start = {{ runway = \"home\" }} }}"), "units.wing.start.runway: the unit \"hero\" already starts on the runway of \"home\", where only one fits; start this one in the air or on another airfield"),
    ];
    for (change, expected) in cases {
        let mistake = mistake_in_mission(change);
        assert!(mistake.contains(&format!(": {expected}")), "{change}: {mistake}");
    }
    let works = [
        "triggers.begin.do = [{ spawn = [\"late\"] }, { end = { success = true } }]".to_string(),
        "triggers.begin.do = [{ spawn = [\"late\"] }]\nobjectives.win.required = false".into(),
        "units.late.start.at = [\"-205km\", \"205km\"]".into(),
        format!("units.hero.start = {{ runway = \"home\" }}\n{plane}, start = {{ runway = \"home\" }}, waits = true }}\ntriggers.x = {{ when = {{ airborne = \"hero\" }}, do = [{{ spawn = [\"wing\"] }}] }}"),
    ];
    for change in works {
        let packs = Packs::full();
        packs.write("b/missions/own.toml", &format!("extends = \"a:mission\"\n{change}"));
        assert_eq!(packs.mistakes(), Vec::<String>::new(), "{change}");
    }
}

/// Mistakes of a mission with other triggers than that of pack "a", which spawns "late" and completes the objective "win".
fn mistakes_in_course(text: &str) -> Vec<String> {
    let packs = Packs::full();
    let bird = |name: &str, waits: bool| format!("units.{name} = {{ unit = \"a:plane\", side = \"blue\", start = {{ at = [0, 900], altitude = \"1km\", speed = \"200m/s\" }}, waits = {waits} }}\n");
    packs.write("b/missions/own.toml", &format!("extends = \"a:mission\"\nobjectives.win.required = false\n{}{}{text}", bird("early", false), bird("wing", true)));
    let found = packs.mistakes();
    found.iter().map(|m| m.split_once(": ").unwrap().1.to_string()).collect()
}

#[test]
fn triggers_that_can_never_run_are_mistakes() {
    // Every mission also spawns the wing, so that it appears as soon as its trigger runs.
    let wing = |when: &str| format!("triggers.wing = {{ when = {when}, do = [{{ spawn = [\"wing\"] }}] }}\n");
    let cases = [
        (wing("{ done = \"wing\" }"), "triggers.wing.when.done: the trigger \"wing\" never runs: it waits for \"wing\", which cannot run first"),
        // Of a circle and of what waits for it, only one trigger is to blame.
        (
            wing("\"start\"") + "triggers.last = { when = { done = \"one\" }, do = [] }\ntriggers.one = { when = { all = [\"start\", { done = \"two\" }] }, do = [] }\ntriggers.two = { when = { done = \"one\" }, do = [{ complete = \"more\" }] }\nobjectives.more = { text = \"More\" }",
            "triggers.one.when.all[1].done: the trigger \"one\" never runs and nothing completes the objective \"more\": it waits for \"two\", which cannot run first",
        ),
        (wing("{ complete = \"more\" }") + "triggers.x = { when = { inside = { unit = \"wing\", zone = \"goal\" } }, do = [{ complete = \"more\" }] }\nobjectives.more = { text = \"More\" }", "triggers.wing.when.complete: the trigger \"wing\" never runs and nothing completes the objective \"more\": the objective \"more\" cannot be completed first"),
        (wing("{ destroyed = [\"hero\", \"wing\"] }"), "triggers.wing.when: the trigger \"wing\" never runs: the unit \"wing\" cannot appear first"),
        (wing("\"start\"") + "triggers.x = { when = { complete = \"more\" }, do = [] }\nobjectives.more = { text = \"More\", required = false }", "triggers.x.when.complete: the trigger \"x\" never runs: no trigger completes the objective \"more\""),
        (wing("\"start\"") + "triggers.x = { when = { any = [{ not = \"start\" }, { side_destroyed = \"green\" }] }, do = [] }\nsides.green = { name = \"Green\", color = \"#00ff00\" }", "triggers.x.when.any[0].not: the trigger \"x\" never runs: this is true from the start"),
        (wing("\"start\"") + "triggers.x = { when = { side_destroyed = \"green\" }, do = [] }\nsides.green = { name = \"Green\", color = \"#00ff00\" }", "triggers.x.when: the trigger \"x\" never runs: no unit of the side \"green\" can appear first"),
    ];
    for (text, expected) in cases {
        assert_eq!(mistakes_in_course(&text), [expected], "{text}");
    }
    for fine in [
        "{ any = [{ done = \"wing\" }, { time = \"30s\" }] }",
        "{ not = { done = \"wing\" } }",
        "{ all = [{ done = \"begin\" }, { destroyed = [\"late\"] }, { complete = \"win\" }] }",
        "{ side_destroyed = \"red\" }",
    ] {
        assert_eq!(mistakes_in_course(&wing(fine)), Vec::<String>::new(), "{fine}");
    }
}

#[test]
fn units_are_not_spawned_before_their_carrier() {
    let truck = VAN.replace("name = \"Van\"", "name = \"Truck\"") + "[components.bay]\ntype = \"hold\"\nmounts = [\"low\"]\nlength = \"11m\"\nopening = [\"2.5m\", \"2.5m\"]\n";
    // Triggers that bring in the truck and what it carries, with both units waiting.
    let check = |triggers: &str| {
        let units = "units.truck = { unit = \"b:truck\", side = \"blue\", start = { at = [0, 0] }, waits = true }\nunits.van = { unit = \"b:van\", side = \"blue\", start = { aboard = \"truck\" }, waits = true }";
        mistakes_with_van(&[("b/units/truck.toml", truck.as_str()), ("b/missions/own.toml", &format!("extends = \"a:mission\"\n{units}\n{triggers}"))])
    };
    let brings = |name: &str, unit: &str, when: &str, more: &str| format!("triggers.{name} = {{ when = {when}, do = [{{ spawn = [\"{unit}\"] }}]{more} }}\n");
    let early = |name: &str| vec![format!("triggers.{name}.do[0].spawn[0]: \"van\" starts in or on \"truck\", which is only spawned later, so that this has no effect; spawn both together")];
    let cases = [
        ("triggers.t = { when = \"start\", do = [{ spawn = [\"van\", \"truck\"] }] }".to_string(), vec![]),
        ("triggers.t = { when = \"start\", do = [{ spawn = [\"truck\"] }, { spawn = [\"van\"] }] }".into(), vec![]),
        ("triggers.t = { when = \"start\", do = [{ spawn = [\"van\"] }, { spawn = [\"truck\"] }] }".into(), early("t")),
        (brings("van", "van", "{ time = \"20s\" }", "") + &brings("truck", "truck", "{ time = \"30s\" }", ""), early("van")),
        (brings("van", "van", "{ time = \"20s\" }", ", delay = \"20s\"") + &brings("truck", "truck", "{ time = \"30s\" }", ""), vec![]),
        // Triggers of the same moment run in the order in which they are written.
        (brings("van", "van", "{ time = \"20s\" }", "") + &brings("truck", "truck", "{ time = \"20s\" }", ""), early("van")),
        (brings("truck", "truck", "{ time = \"20s\" }", "") + &brings("van", "van", "{ time = \"20s\" }", ""), vec![]),
        (brings("van", "van", "{ destroyed = [\"hero\"] }", "") + "triggers.next = { when = { done = \"van\" }, do = [] }\n" + &brings("truck", "truck", "{ all = [\"start\", { done = \"next\" }] }", ""), early("van")),
        // Which of two events comes first is not known.
        (brings("van", "van", "{ destroyed = [\"hero\"] }", "") + &brings("truck", "truck", "{ destroyed = [\"late\"] }", ""), vec![]),
        (brings("van", "van", "{ destroyed = [\"hero\"] }", ", repeat = true") + &brings("truck", "truck", "{ done = \"van\" }", ""), vec![]),
    ];
    for (triggers, expected) in cases {
        let found: Vec<String> = check(&triggers).iter().map(|m| m.split_once(": ").unwrap().1.to_string()).collect();
        assert_eq!(found, expected, "{triggers}");
    }
}

#[test]
fn units_release_and_hear_what_a_condition_asks_for() {
    let sonar = "components.sonar = { type = \"sonar\", range = \"2km\", detects = [\"submarine\", \"ship\"] }";
    let ears = format!("extends = \"b:boat\"\n{sonar}");
    let buoy = format!("name = \"Buoy\"\nclass = \"structure\"\nsignature = {{ front = \"1m2\", side = \"1m2\", rear = \"1m2\" }}\nmotion = {{ type = \"buoy\", depth = \"0m\", lifetime = \"9min\" }}\n{sonar}");
    let dropper = "extends = \"b:boat\"\ncomponents.rack = { type = \"launcher\", unit = \"b:buoy\", count = 2, needs_target = false }";
    let check = |condition: &str| {
        let unit = |name: &str, x: i32| format!("units.{name} = {{ unit = \"b:{name}\", side = \"blue\", start = {{ at = [{x}, 0] }} }}\n");
        let mission = format!("extends = \"a:mission\"\n{}{}{}triggers.x = {{ when = {{ {condition} }}, do = [] }}", unit("boat", 0), unit("ears", 900), unit("dropper", 1800));
        let found = mistakes_with_boat(&[("b/units/ears.toml", &ears), ("b/units/buoy.toml", &buoy), ("b/units/dropper.toml", dropper), ("b/missions/own.toml", &mission)]);
        found.iter().map(|m| m.split_once(": ").unwrap().1.to_string()).collect::<Vec<_>>()
    };
    let none: [&str; 0] = [];
    assert_eq!(check("launched = { by = \"hero\", class = \"missile\" }"), none);
    assert_eq!(check("launched = { by = \"hero\", class = \"torpedo\" }"), ["triggers.x.when.launched.class: no launcher of \"hero\" releases something of the class \"torpedo\", so that this never becomes true"]);
    assert_eq!((check("heard = { unit = \"boat\", by = \"ears\" }"), check("heard = { unit = \"boat\", by = \"dropper\" }")), (vec![], vec![]));
    assert_eq!(check("heard = { unit = \"ears\", by = \"boat\" }"), ["triggers.x.when.heard.by: neither \"boat\" nor what it releases has a sonar that detects the class \"ship\", so that this never becomes true"]);
    assert_eq!(check("heard = { unit = \"late\", by = \"ears\" }"), ["triggers.x.when.heard.by: neither \"ears\" nor what it releases has a sonar that detects the class \"structure\", so that this never becomes true"]);
}

/// Mistakes of the pack "b" with a boat, its shell and further files.
fn mistakes_with_boat(files: &[(&str, &str)]) -> Vec<String> {
    let packs = Packs::full();
    packs.write("b/units/boat.toml", BOAT);
    packs.write("b/units/shell.toml", "extends = \"a:missile\"\nmotion.stages = []");
    packs.write("b/units/rocket.toml", "extends = \"b:shell\"\nmotion.stages = [{ acceleration = \"30g\", time = \"2s\" }]\nlogic = { steer = { remove = true } }");
    packs.write("b/units/brick.toml", "extends = \"b:shell\"\nmotion.drag = 0.05");
    files.iter().for_each(|(path, text)| packs.write(path, text));
    packs.mistakes()
}

#[test]
fn entries_of_units_fit_together() {
    assert_eq!(mistakes_with_boat(&[]), Vec::<String>::new());
    let cases = [
        ("class = \"vehicle\"", "class: the class \"vehicle\" contradicts the motion \"ship\", to which the class \"ship\" belongs"),
        ("motion.beam = \"61m\"", "motion.beam: the beam of 61.0m is larger than the length of 60.0m"),
        // Of two entries that contradict each other, the changed one is blamed.
        ("motion.length = \"8m\"\nmotion.center = [0, 1, 4]\ncomponents.cannon.turret.pivot = [0, 5, 4]", "motion.length: the beam of 9.0m is larger than the length of 8.0m"),
        ("components.cannon.unit = \"b:brick\"", "components.cannon.unit: with a drag of 0.05 and a speed of 800m/s, what is fired stops in front of the muzzle; both multiplied must be at most 10"),
        ("components.cannon.lob = { elevation = \"50deg\", least = 0.2 }\ncomponents.cannon.turret.elevation = [\"-5deg\", \"45deg\"]", "components.cannon.lob.elevation: the \"elevation\" of the turret ends at 45deg, so that the barrel never reaches the 50deg of its \"lob\""),
        ("components.cannon.lob = { elevation = \"50deg\", least = 0.2 }\ncomponents.cannon.unit = \"a:missile\"", "components.cannon.lob: \"lob\" belongs to launchers with a \"turret\" and a \"speed\" whose missile has no \"stages\", or only such without a \"speed\" and no \"steer\" in its logic; \"cannon\" is none"),
        ("components.ears = { type = \"radar\", band = \"X\", range = \"9km\", detects = [\"ship\"], traces = true }", "components.ears.traces: \"traces\" follows shells and missiles, but \"detects\" lists neither"),
        ("components.ears = { type = \"radar\", band = \"X\", range = \"9km\", role = \"seeker\", traces = true }", "components.ears.traces: \"traces\" has no effect with the role \"seeker\", whose detections are reported to nobody"),
        ("components.ears = { type = \"radar\", band = \"X\", range = \"9km\", quiet_beyond = \"9km\" }", "components.ears.quiet_beyond: \"quiet_beyond\" needs a component with type = \"datalink\", over which others tell the unit what they see"),
        ("components.ears = { type = \"radar\", band = \"X\", range = \"9km\", role = \"seeker\", quiet_beyond = \"9km\" }", "components.ears.quiet_beyond: \"quiet_beyond\" has no effect with the role \"seeker\"; a missile switches its radar by its logic"),
        ("components.net = { type = \"datalink\", net = \"own\", range = \"9km\", relays = true }", "components.net.relays: \"relays\" passes news on to the other datalinks of the unit, which has none; add one with the net of its partners"),
        (
            "components = { net = { type = \"datalink\", net = \"own\", range = \"9km\", mode = \"listen\", relays = true }, far = { type = \"datalink\", net = \"other\", range = \"9km\", mode = \"listen\" } }",
            "components.net.relays: \"relays\" passes nothing on, because no pair of the datalinks of the unit has one that hears and one that tells; change a \"mode\"",
        ),
        ("components.cannon.error = 0.01", "components.cannon.error: \"error\" moves the target of a missile that steers, but this launcher is a cannon; use \"spread\", or the \"error\" of its \"lob\""),
        ("components.cannon.at_radars = true", "components.cannon.at_radars: nothing hears the radars of targets for this launcher; the unit needs a component with type = \"warning\""),
        ("components.ears = { type = \"radar\", band = \"X\", range = \"9km\", role = \"seeker\", ducks_after = \"3s\" }", "components.ears.ducks_after: \"ducks_after\" has no effect with the role \"seeker\"; a missile switches its radar by its logic"),
        ("components.cannon.guided = true", "components.cannon.guided: nothing measures targets for this launcher; the unit needs a radar with role = \"fire\" or a component with type = \"datalink\""),
        ("components.cannon = { guided = true, needs_target = false }", "components.cannon.guided: \"guided\" asks for a target that a fire radar measures, but \"needs_target\" is false"),
        ("components.cannon = { guided = true, at_places = true }", "components.cannon.guided: \"guided\" asks for a target that a fire radar measures, but the launcher also releases at mere places"),
        ("motion.center = [0, 1, 300]", "motion.center: the center [0, 1, 300] lies outside of the body; expected the first value between -5.4 and 5.4, the second between -3.0 and 9.0, the third between -36.0 and 36.0"),
        ("components.cannon.turret.pivot = [0, 5, 900]", "components.cannon.turret.pivot: the pivot lies 840m outside of the body, which reaches from [-4.5, -3.0, 0.0] to [4.5, 9.0, 60.0] in the model"),
        ("components.two.weapons = [\"gun\", \"cannon\"]\ncomponents.two.engages = [\"ship\"]", "components.two.weapons[1]: the weapon \"cannon\" belongs to both \"one\" and \"two\"; only one fire control can use it"),
        ("components.gun.turret = { remove = true }", "components.gun: the gun \"gun\" has no \"turret\", so that no fire control can aim it; add one, or leave the gun to the human who steers the unit"),
        ("components.one.engages = [\"aircraft\", \"missile\"]", "components.one.engages: \"one\" never uses \"cannon\", because it engages \"aircraft\", \"missile\", but the launcher is \"against\" \"ship\""),
        ("components.cannon.against = [\"vehicle\"]", "components.cannon.against: \"one\" never uses \"cannon\", because it engages \"ship\", but the launcher is \"against\" \"vehicle\""),
    ];
    for (change, expected) in cases {
        let found = mistakes_with_boat(&[("b/units/own.toml", &format!("extends = \"b:boat\"\n{change}"))]);
        assert!(found.len() == 1 && found[0].starts_with("b/units/own.toml:2: ") && found[0].ends_with(&format!(": {expected}")), "{change}: {found:#?}");
    }
    let shell = mistakes_with_boat(&[("b/units/dud.toml", "extends = \"b:shell\"\ncomponents.warhead.remove = true"), ("b/units/own.toml", "extends = \"b:boat\"\ncomponents.cannon.unit = \"b:dud\"")]);
    assert_eq!(shell, ["b/units/own.toml:2: components.cannon.unit: the shell \"b:dud\" has no warhead and does no harm; it needs a component with type = \"warhead\""]);
    let rack = "extends = \"b:boat\"\ncomponents.rack = { type = \"launcher\", unit = \"b:dud\", count = 1, needs_target = false }";
    let bomb = mistakes_with_boat(&[("b/units/dud.toml", "extends = \"b:shell\"\ncomponents.warhead.remove = true\nlogic = { steer = { remove = true } }"), ("b/units/own.toml", rack)]);
    assert_eq!(bomb, ["b/units/own.toml:2: components.rack.unit: the bomb or rocket \"b:dud\" has no warhead and does no harm; it needs a component with type = \"warhead\""]);
    let missile = mistakes_with_boat(&[("b/units/dud.toml", "extends = \"a:missile\"\ncomponents.warhead.remove = true"), ("b/units/own.toml", rack)]);
    assert_eq!(missile, ["b/units/own.toml:2: components.rack.unit: the missile \"b:dud\" has no warhead and does no harm; it needs a component with type = \"warhead\", or the class \"decoy\""]);
    let braked = |after: &str, own: &str| mistakes_with_boat(&[("b/units/dud.toml", &format!("extends = \"b:shell\"\nmotion.brake = {{ after = \"{after}\", drag = 0.001 }}")), ("b/units/own.toml", own)]);
    assert_eq!(braked("0.5s", rack), [""; 0]);
    assert_eq!(braked("0.5s", "extends = \"b:boat\"\ncomponents.cannon.unit = \"b:dud\""), ["b/units/own.toml:2: components.cannon.unit: \"b:dud\" has a \"brake\", which no turret takes into account; only bombs of launchers without a \"turret\" can have one"]);
    let late = braked("50min", rack);
    assert!(late.len() == 1 && late[0].starts_with("b/units/dud.toml:2: motion.brake.after: the brake would open after 3000.0s, but the flight ends after "), "{late:?}");
    let fine = [
        "components.one.engages = []",
        "components.cannon.against = []",
        // Without a speed, the launcher is no cannon.
        "components.cannon = { speed = \"0m/s\", unit = \"a:post\" }",
        "components.cannon.turret.pivot = [0, 25, 10]",
        // A radar of the unit itself or a net may measure the target.
        "components = { cannon = { guided = true }, ears = { type = \"radar\", band = \"X\", range = \"9km\", role = \"fire\" } }",
        "components = { cannon = { guided = true }, net = { type = \"datalink\", net = \"own\", range = \"9km\" }, far = { type = \"datalink\", net = \"other\", range = \"9km\", relays = true } }",
        "components = { net = { type = \"datalink\", net = \"own\", range = \"9km\", mode = \"send\" }, far = { type = \"datalink\", net = \"other\", range = \"9km\", mode = \"listen\", relays = true } }",
        // The rocket needs a high arc.
        "components.cannon = { unit = \"b:rocket\", lob = { elevation = \"50deg\", least = 0.2 } }",
    ];
    for change in fine {
        assert_eq!(mistakes_with_boat(&[("b/units/own.toml", &format!("extends = \"b:boat\"\n{change}"))]), Vec::<String>::new(), "{change}");
    }
}

#[test]
fn weapons_against_armor_penetrate_some() {
    // Everything penetrates something, except for the gun of the boat, whose fire control only engages missiles. One ship has armor.
    let (missile, plane) = (MISSILE.replace("damage = 100", "damage = 100\npenetration = 40"), PLANE.replace("damage = 9", "damage = 9\npenetration = 20"));
    let files = [("a/units/missile.toml", missile.as_str()), ("a/units/plane.toml", &plane), ("b/units/ship.toml", "extends = \"b:boat\"\narmor = { side = 6 }")];
    let with = |more: &[(&str, &str)]| mistakes_with_boat(&[&files, more].concat());
    let own = |text: &str| with(&[("b/units/own.toml", text)]);
    let mistake = |at: &str| [format!("{at}: without \"penetration\" hardly any damage gets through armor, but the weapon is also meant for the class \"ship\", to which \"b:ship\" with its armor belongs; add the armor in millimetres that it goes through")];
    assert_eq!(with(&[]), Vec::<String>::new());
    assert_eq!(own("extends = \"b:boat\"\ncomponents.two.engages = [\"missile\", \"ship\"]"), mistake("b/units/own.toml:2: components.two.engages"));
    assert_eq!(own("extends = \"b:boat\"\ncomponents = { two.engages = [\"missile\", \"ship\"], gun.penetration = 5 }"), Vec::<String>::new());
    assert_eq!(own("extends = \"b:boat\"\ncomponents = { two = { remove = true }, gun.damage = 8 }"), mistake("b/units/own.toml:2: components.gun"), "a human fires at everything");
    // A warhead counts by the launchers that release it, and by the classes that its fuse looks for.
    let blunt = "extends = \"b:shell\"\ncomponents.warhead.penetration = 0";
    assert_eq!(own(blunt), mistake("b/units/own.toml:2: components.warhead"));
    assert_eq!(own(&format!("{blunt}\ncomponents.warhead.against = [\"submarine\"]")), Vec::<String>::new());
    let released = |against: &str| with(&[("b/units/own.toml", blunt), ("b/units/tug.toml", &format!("extends = \"b:boat\"\ncomponents = {{ one.engages = [], cannon = {{ unit = \"b:own\", against = [\"{against}\"] }} }}"))]);
    assert_eq!((released("submarine"), released("ship").len()), (vec![], 1));
    // A torpedo never meets an aircraft, whose armor therefore does not count.
    let armored = plane.replace("[motion]", "armor = { side = 6 }\n[motion]");
    let torpedo = "name = \"Fish\"\nclass = \"torpedo\"\nsignature = { front = \"1m2\", side = \"1m2\", rear = \"1m2\" }\nmotion = { type = \"torpedo\", speed = \"50kt\", turning_radius = \"90m\", run = \"9km\" }\ncomponents = { sonar = { type = \"sonar\", range = \"300m\" }, warhead = { type = \"warhead\", damage = 100, radius = \"20m\", fuse = \"3m\" } }";
    let under = |text: &str| mistakes_with_boat(&[files[0], ("a/units/plane.toml", &armored), ("b/units/own.toml", text)]);
    assert_eq!((under(torpedo), under(blunt).len()), (vec![], 1));
}

#[test]
fn receivers_and_jammers_work_against_bands_of_radars() {
    let own = |component: &str| {
        let packs = Packs::full();
        packs.write("b/units/own.toml", &format!("extends = \"a:house\"\ncomponents.own = {{ {component} }}"));
        packs.mistakes()
    };
    let mistake = |entry: &str| [format!("b/units/own.toml:2: components.own.{entry}: no radar has the band \"X\", so that this has no effect; did you mean \"x\"?")];
    assert_eq!((own("type = \"jammer\", band = \"x\", range = \"9km\""), own("type = \"warning\", bands = [\"x\"]")), (vec![], vec![]));
    assert_eq!(own("type = \"jammer\", band = \"X\", range = \"9km\""), mistake("band"));
    assert_eq!(own("type = \"warning\", bands = [\"x\", \"X\"]"), mistake("bands[1]"));
}

#[test]
fn vehicles_stand_on_their_contacts() {
    let car = "name = \"Car\"\nclass = \"vehicle\"\nsignature = { front = \"9m2\", side = \"9m2\", rear = \"9m2\" }\n[motion]\ntype = \"vehicle\"\nlength = \"5m\"\nwidth = \"2.4m\"\nheight = \"2m\"\ncenter = [0, 1, 2.5]\nmax_speed = \"20m/s\"\nreverse_speed = \"5m/s\"\nresponse = \"12s\"\nsteering = { radius = \"7m\" }\nclimb = \"25deg\"\n";
    let check = |contacts: &str| {
        let packs = Packs::full();
        packs.write("b/units/own.toml", &format!("{car}contacts = {contacts}"));
        packs.mistakes()
    };
    assert_eq!(check("[[-1, 0.1, 0], [1, -0.1, 0], [0, 0, 5]]"), Vec::<String>::new());
    assert_eq!(check("[[-1, 0, 0], [1, 0.4, 0], [0, 0, 5]]"), ["b/units/own.toml:15: motion.contacts[1]: the contact lies at the height 0.4m of the model, whose ground is at 0; the second value must be within 0.1m of it"]);
    assert_eq!(check("[[-1, 0, 0], [1, 0, 0], [0, 0, 6]]"), ["b/units/own.toml:15: motion.contacts[2]: the contact lies outside of the body; expected the first value between -1.4 and 1.4, the third between -0.5 and 5.5"]);
}

/// Vehicle with a radar on a mount that needs the vehicle set up.
const VAN: &str = "name = \"Van\"\nclass = \"vehicle\"\nmodel = \"b:van\"\nsignature = { front = \"9m2\", side = \"9m2\", rear = \"9m2\" }\nsetup = { stages = { legs = \"9s\" }, needs = [\"dish\"] }\ncomponents.dish = { type = \"radar\", band = \"x\", range = \"9km\", mount = \"low\" }\ncomponents.eye = { type = \"optic\", range = \"1km\", mount = \"nose\" }\n[motion]\ntype = \"vehicle\"\nlength = \"5m\"\nwidth = \"2.4m\"\nheight = \"2m\"\ncenter = [0, 1, 2.5]\nmax_speed = \"20m/s\"\nreverse_speed = \"5m/s\"\nresponse = \"12s\"\nsteering = { radius = \"7m\" }\nclimb = \"25deg\"\ncontacts = [[-1, 0, 0], [1, 0, 0], [0, 0, 5]]\n";

/// Mistakes of the pack "b" with this vehicle and further files.
fn mistakes_with_van(files: &[(&str, &str)]) -> Vec<String> {
    let model = ("b/models/van.toml", "extends = \"a:box\"\nmounts = { low = { at = [0, 1, 1] }, high = { at = [0, 9, 1] } }");
    mistakes_with_boat(&[&[model, ("b/units/van.toml", VAN)], files].concat())
}

#[test]
fn a_setup_fits_its_vehicle() {
    assert_eq!(mistakes_with_van(&[]), Vec::<String>::new());
    let cases = [
        ("setup.needs = [\"dich\"]", "setup.needs[0]: the unit has no component \"dich\"; did you mean \"dish\"?"),
        ("setup.needs = []", "setup.needs: at least one component is needed that works only while the vehicle is set up; without one, setting up has no use"),
        ("setup.stages.legs = { remove = true }", "setup.stages: at least one stage with its time is needed, as in { legs = \"20s\" }"),
        ("setup.stages.legs = \"0s\"", "setup.stages.legs: \"0s\" is out of range; the value must be above 0s and at most 10min"),
        ("setup.packing = 0", "setup.packing: 0 is out of range; the value must be above 0 and at most 10"),
        ("setup.mounts = { low = \"hihg\" }", "setup.mounts.low: the model has no mount \"hihg\"; did you mean \"high\"?"),
        ("setup.mounts = { nose = \"high\" }", "setup.mounts.nose: no component in \"needs\" sits on the mount \"nose\", so that it is never raised; known: low"),
        ("components.dish.setup = \"3s\"", "components.dish.setup: the component \"dish\" comes out with the whole vehicle and cannot have a time of its own; remove one of both"),
        ("components.setup = { type = \"optic\", range = \"1km\" }", "components.setup: the name \"setup\" belongs to the setup of the whole vehicle, whose stages are inputs of the model; name the component otherwise"),
    ];
    for (change, expected) in cases {
        let found = mistakes_with_van(&[("b/units/own.toml", &format!("extends = \"b:van\"\n{change}"))]);
        assert!(found.len() == 1 && found[0].starts_with("b/units/own.toml:2: ") && found[0].ends_with(&format!(": {expected}")), "{change}: {found:#?}");
    }
    let boat = mistakes_with_boat(&[("b/units/own.toml", "extends = \"b:boat\"\nsetup = { stages = { legs = \"9s\" }, needs = [\"gun\"] }")]);
    assert_eq!(boat, ["b/units/own.toml:2: setup: only a vehicle can set up as a whole; components of other units come out by a \"setup\" time of their own"]);
}

#[test]
fn only_vehicles_with_a_setup_stand_set_up() {
    let mission = |text: &str| mistakes_with_van(&[("b/missions/own.toml", &format!("extends = \"a:mission\"\n{text}"))]);
    let placed = |unit: &str, more: &str| mission(&format!("units.x = {{ unit = \"{unit}\", side = \"blue\", start = {{ at = [0, 0]{more} }}, set_up = true }}"));
    assert_eq!(placed("b:van", ""), Vec::<String>::new());
    assert_eq!(placed("a:post", ""), ["b/missions/own.toml:2: units.x.set_up: \"a:post\" has no \"setup\", so that it cannot stand set up"]);
    assert_eq!(placed("b:van", ", speed = \"5m/s\""), ["b/missions/own.toml:2: units.x.start.speed: a vehicle that is set up stands still; remove the speed or \"set_up\""]);
    let waits = |unit: &str| mission(&format!("units.x = {{ unit = \"b:van\", side = \"blue\", start = {{ at = [0, 0] }} }}\ntriggers.t = {{ when = {{ set_up = \"{unit}\" }}, do = [] }}"));
    assert_eq!(waits("x"), Vec::<String>::new());
    assert_eq!(waits("late"), ["b/missions/own.toml:3: triggers.t.when.set_up: the unit \"late\" has no \"setup\", so that this never becomes true"]);
    assert_eq!(waits("y").len(), 1);
}

#[test]
fn suppliers_give_something() {
    let own = |gives: &str, more: &str| mistakes_with_van(&[("b/units/own.toml", &format!("extends = \"a:post\"\n[components.store]\ntype = \"supply\"\ngives = {gives}\n{more}"))]);
    assert_eq!(own("[\"ammunition\", \"repair\"]", "stock = 3"), Vec::<String>::new());
    assert_eq!(own("[]", ""), ["b/units/own.toml:4: components.store.gives: a supplier has to give something, as in [\"ammunition\", \"repair\"]"]);
    assert_eq!(own("[\"fuel\", \"fuel\"]", ""), ["b/units/own.toml:4: components.store.gives[1]: this stands in the list already"]);
    assert_eq!(own("[\"repair\"]", "stock = 3"), ["b/units/own.toml:5: components.store.stock: repair takes nothing from the stock, so that this has no effect; remove it"]);
}

#[test]
fn carriers_carry_what_fits() {
    let truck = VAN.replace("name = \"Van\"", "name = \"Truck\"") + "[components.bay]\ntype = \"hold\"\nmounts = [\"low\"]\nlength = \"11m\"\nopening = [\"2.5m\", \"2.5m\"]\n";
    let crate_ = "extends = \"a:post\"\ncarried = [\"1m\", \"1m\", \"2m\"]";
    let with = |files: &[(&str, &str)]| mistakes_with_van(&[&[("b/units/truck.toml", truck.as_str()), ("b/units/crate.toml", crate_)], files].concat());
    let own = |change: &str| with(&[("b/units/own.toml", &format!("extends = \"b:truck\"\n{change}"))]);
    assert_eq!(own(""), Vec::<String>::new());
    assert_eq!(own("components.bay.mounts = []"), ["b/units/own.toml:2: components.bay.mounts: at least one exit is needed, as in [\"ramp\"]"]);
    assert_eq!(own("components.bay.mounts = [\"lwo\"]"), ["b/units/own.toml:2: components.bay.mounts[0]: the model has no mount \"lwo\"; did you mean \"low\"?"]);
    assert_eq!(with(&[("b/units/own.toml", "extends = \"b:boat\"\ncarried = [\"1m\", \"1m\", \"2m\"]")]), ["b/units/own.toml:2: carried: only vehicles and units that stand on the ground, with the motion \"fixed\", can be carried"]);

    // Each mission has a truck, and another unit that starts inside of it.
    let mission = |unit: &str, more: &str| {
        let text = format!("extends = \"a:mission\"\nunits.t = {{ unit = \"b:truck\", side = \"blue\", start = {{ at = [0, 0] }} }}\nunits.x = {{ unit = \"{unit}\", side = \"blue\", start = {{ aboard = \"t\" }} }}\n{more}");
        with(&[("b/missions/own.toml", &text)])
    };
    let message = |line: usize, text: &str| vec![format!("b/missions/own.toml:{line}: {text}")];
    assert_eq!(mission("b:crate", ""), Vec::<String>::new());
    assert_eq!(mission("b:van", "units.y = { unit = \"b:van\", side = \"blue\", start = { aboard = \"t\" } }"), Vec::<String>::new());
    assert_eq!(mission("a:post", ""), message(3, "units.x.start.aboard: \"a:post\" cannot be carried; only vehicles can, and units that stand on the ground with an entry \"carried\""));
    assert_eq!(mission("b:van", "units.x.start.aboard = \"nobody\"").len(), 1);
    let twice = "units.y = { unit = \"b:van\", side = \"blue\", start = { aboard = \"t\" } }\nunits.z = { unit = \"b:crate\", side = \"blue\", start = { aboard = \"t\" } }";
    assert_eq!(mission("b:van", twice), message(5, "units.z.start.aboard: \"t\" has no room for this unit beside the others that start inside of it"));
    assert_eq!(mission("b:truck", "units.y = { unit = \"b:crate\", side = \"blue\", start = { aboard = \"x\" } }"), message(4, "units.y.start.aboard: \"x\" starts inside of another unit itself, and a unit that is carried cannot carry others"));
    assert_eq!(mission("b:crate", "units.y = { unit = \"b:crate\", side = \"red\", start = { aboard = \"t\" } }"), message(4, "units.y.start.aboard: \"t\" belongs to the other side \"blue\""));
    assert_eq!(mission("b:crate", "units.y = { unit = \"b:crate\", side = \"blue\", start = { aboard = \"x\" } }"), message(4, "units.y.start.aboard: \"x\" has no component of the type \"hold\", so that it carries nothing"));
    assert_eq!(mission("b:crate", "units.y = { unit = \"b:van\", side = \"blue\", start = { aboard = \"t\" }, set_up = true }"), message(4, "units.y.set_up: a unit that is carried cannot stand set up"));

    // Orders meet the same rules.
    let ordered = |unit: &str, orders: &str| mission("b:crate", &format!("units.y = {{ unit = \"{unit}\", side = \"blue\", start = {{ at = [0, 90] }}, orders = {{ {orders} }} }}"));
    assert_eq!((ordered("b:van", "board = \"t\""), ordered("b:truck", "unload = true")), (vec![], vec![]));
    assert_eq!(ordered("b:van", "board = \"x\""), message(4, "units.y.orders.board: \"x\" has no component of the type \"hold\", so that it carries nothing"));
    assert_eq!(ordered("b:truck", "board = \"y\""), message(4, "units.y.orders.board: a unit cannot carry itself"));
    assert_eq!(ordered("b:van", "unload = true"), message(4, "units.y.orders.unload: \"y\" has no component of the type \"hold\", so that it has nothing to unload"));
    let held = |zone: &str, side: &str| mission("b:crate", &format!("zones.area = {{ at = [0, 0], radius = \"1km\" }}\ntriggers.t = {{ when = {{ held = {{ zone = \"{zone}\", side = \"{side}\" }} }}, do = [] }}"));
    assert_eq!(held("area", "blue"), Vec::<String>::new());
    assert_eq!(held("aera", "blue"), message(5, "triggers.t.when.held.zone: the mission has no zone \"aera\"; did you mean \"area\"?"));
    assert_eq!(held("area", "bleu"), message(5, "triggers.t.when.held.side: the mission has no side \"bleu\"; did you mean \"blue\"?"));
    let asks = |condition: &str| mission("b:crate", &format!("triggers.t = {{ when = {{ {condition} }}, do = [] }}"));
    assert_eq!((asks("carried = \"x\""), asks("manned = \"hero\"")), (vec![], vec![]));
    assert_eq!(asks("carried = \"hero\""), message(4, "triggers.t.when.carried: the unit \"hero\" cannot be carried, so that this never becomes true"));
    assert_eq!(asks("manned = \"t\""), message(4, "triggers.t.when.manned: the player cannot take over \"t\", so that this never becomes true; the unit needs \"playable = true\""));
}

#[test]
fn messages_tell_who_speaks() {
    let say = |message: &str| {
        let packs = Packs::full();
        packs.write("b/missions/own.toml", &format!("extends = \"a:mission\"\nunits.hero.name = {{ en = \"Argus (radar plane)\", ja = \"Arugasu\" }}\ntriggers.t = {{ when = \"start\", do = [{{ message = {{ text = \"Look out\", {message} }} }}] }}"));
        packs.mistakes()
    };
    let named = "b/missions/own.toml:3: triggers.t.do[0].message.from: this is the name of \"hero\", who would go on talking after the loss; tell who speaks with speaker = [\"hero\"]";
    for (message, mistake) in [
        ("from = \"Control\"", None),
        ("from = \"Argus\"", Some(named)),
        ("from = { en = \"The plane\", ja = \"Arugasu\" }", Some(named)),
        ("from = \"Argus\", speaker = [\"hero\"]", None),
        ("from = \"Argus\", speaker = [\"hero\"], instead = \"Control\"", None),
        ("from = \"Argus\", speaker = [\"heron\"]", Some("b/missions/own.toml:3: triggers.t.do[0].message.speaker[0]: the mission has no unit \"heron\"; did you mean \"hero\"?")),
        ("from = \"Control\", instead = \"Base\"", Some("b/missions/own.toml:3: triggers.t.do[0].message.instead: somebody only speaks instead of units; name them in \"speaker\"")),
    ] {
        assert_eq!(say(message), Vec::from_iter(mistake), "{message}");
    }
}

#[test]
fn landing_ships_fit_together_and_get_their_beach() {
    let lander = "extends = \"b:boat\"\nmotion.beaching = { foot = \"5m\", draft = \"1m\", ride = \"0.3m\" }";
    let own = |change: &str| mistakes_with_boat(&[("b/units/lander.toml", lander), ("b/units/own.toml", &format!("extends = \"b:lander\"\n{change}"))]);
    assert_eq!(own(""), Vec::<String>::new());
    let cases = [
        ("motion.beaching.draft = \"3m\"", "motion.beaching.draft: the keel lies 3.0m deep at its foot; that must be less than the draft of the ship of 3.0m"),
        ("motion.beaching.ride = \"1m\"", "motion.beaching.ride: the foot slides up by 1.0m; that must be less than its depth of 1.0m"),
        ("motion.beaching.foot = \"30m\"", "motion.beaching.foot: the foot lies 30.0m behind the bow; that must be less than half of the length of 60.0m"),
        ("motion.cushion = { climb = \"5deg\", step = \"1m\" }", "motion.cushion: a ship has either a table \"beaching\" or a table \"cushion\"; remove one of them"),
    ];
    for (change, expected) in cases {
        assert_eq!(own(change), [format!("b/units/own.toml:2: {expected}")], "{change}");
    }

    let mission = |orders: &str, more: &str| {
        let map = format!("{MAP}[places]\nsands = [\"2km\", 300]\n");
        let text = format!("extends = \"a:mission\"\nunits.x = {{ unit = \"b:lander\", side = \"blue\", start = {{ at = [0, 0] }}, orders = {{ {orders} }} }}\n{more}");
        mistakes_with_boat(&[("a/maps/map.toml", &map), ("b/units/lander.toml", lander), ("b/missions/own.toml", &text)])
    };
    let by_trigger = |at: &str| mission("", &format!("triggers.t = {{ when = \"start\", do = [{{ order = {{ unit = \"x\", orders = {{ beach = {{ at = \"{at}\", heading = \"90deg\" }} }} }} }}] }}"));
    assert_eq!((mission("beach = { at = \"sands\", heading = \"90deg\", stays = true }", ""), by_trigger("sands")), (vec![], vec![]));
    assert_eq!(mission("beach = { at = \"sand\", heading = \"90deg\" }", ""), ["b/missions/own.toml:2: units.x.orders.beach.at: the map has no place \"sand\"; did you mean \"sands\"?"]);
    assert_eq!(by_trigger("sand"), ["b/missions/own.toml:3: triggers.t.do[0].order.orders.beach.at: the map has no place \"sand\"; did you mean \"sands\"?"]);
    let boat = mission("", "units.y = { unit = \"b:boat\", side = \"blue\", start = { at = [0, 0] }, orders = { beach = { at = [0, 0], heading = \"0deg\" } } }");
    assert_eq!(boat, ["b/missions/own.toml:3: units.y.orders.beach: \"y\" is no ship with a table \"beaching\" or \"cushion\" in its motion, and only these go onto a beach"]);
}

#[test]
fn patches_are_blamed_for_contradictions() {
    let found = mistakes_with_boat(&[("a/units/tug.toml", &BOAT.replace("b:shell", "a:missile")), ("b/units/changes.toml", "patch = \"a:tug\"\ncomponents.cannon.against = [\"vehicle\"]")]);
    assert!(found.len() == 1 && found[0].starts_with("b/units/changes.toml:2: components.cannon.against: "), "{found:#?}");
}

#[test]
fn units_start_with_a_possible_speed() {
    let boat = |speed: &str| mistakes_with_boat(&[("b/missions/own.toml", &format!("extends = \"a:mission\"\nunits.x = {{ unit = \"b:boat\", side = \"blue\", start = {{ at = [0, 0], speed = \"{speed}\" }} }}"))]);
    assert_eq!(boat("40kt"), Vec::<String>::new());
    assert_eq!(boat("90kt"), ["b/missions/own.toml:2: units.x.start.speed: the ship starts with 90kt, faster than its highest speed of 40kt"]);
}

#[test]
fn objects_are_buildings_on_the_map() {
    let packs = Packs::full();
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nobjects.far = { unit = \"a:house\", at = [0, \"-6km\"] }\nobjects.jet = { unit = \"a:plane\", at = [0, 0] }\nobjects.shed = { unit = \"a:house\", airfield = \"home\", at = [4900, 0] }\nobjects.tower = { unit = \"a:house\", airfield = \"home\", at = [0, 5100] }");
    let found = packs.mistakes();
    assert_eq!(found.len(), 3, "{found:#?}");
    assert_eq!(found[0], "b/maps/own.toml:2: objects.far.at: the object lies outside of the map at [0, -6000]; both values must be between -5000 and 5000");
    assert_parts(&found[1], &["own.toml:3: objects.jet.unit: \"a:plane\" is not a building; objects of a map have the motion \"fixed\""]);
    assert_parts(&found[2], &["own.toml:5: objects.tower.at: ", "at [0, 5100]"]);
}

#[test]
fn everything_of_a_map_lies_on_it() {
    let packs = Packs::full();
    packs.write("b/compositions/wide.toml", "name = \"Wide\"\nprops.hut = { prop = \"a:hut\", at = [0, 900] }\nprops.other = { prop = \"a:hut\", at = [0, 950] }");
    packs.write(
        "b/maps/own.toml",
        "extends = \"a:map\"\nareas.far = { cover = \"a:street\", at = [0, 5100], radius = \"1km\" }\nareas.large = { cover = \"a:street\", at = [0, 0], radius = \"11km\" }\nareas.whole = { cover = \"a:street\", at = [0, 0], radius = \"8km\" }\nareas.long = { cover = \"a:street\", outline = [[0, 0], [9, 0], [0, \"900km\"]] }\ngroups.inside = { composition = \"b:wide\", at = [0, 4500], heading = \"90deg\" }\ngroups.edge = { composition = \"b:wide\", at = [0, 4500] }",
    );
    let found = packs.mistakes();
    assert_eq!(found.len(), 4, "{found:#?}");
    assert_eq!(found[0], "b/maps/own.toml:2: areas.far.at: the area lies outside of the map at [0, 5100]; both values must be between -5000 and 5000");
    assert_eq!(found[1], "b/maps/own.toml:3: areas.large.radius: the radius of 11000m is larger than the map, whose \"size\" is 10000m");
    assert_eq!(found[2], "b/maps/own.toml:5: areas.long.outline[2]: the corner lies outside of the map at [0, 900000]; both values must be between -5000 and 5000");
    assert_eq!(found[3], "b/maps/own.toml:7: groups.edge.at: the prop \"hut\" of the group lies outside of the map at [0, 5400]; both values must be between -5000 and 5000");
}

#[test]
fn hints_name_what_a_pack_can_use() {
    let packs = Packs::full();
    packs.write("b/compositions/own.toml", "extends = \"a:yard\"\nprops.tree = { prop = \"a:birch\", at = [0, 0] }");
    assert_eq!(packs.mistake(), "b/compositions/own.toml:2: props.tree.prop: there is no prop \"a:birch\", only a plant with this name");
    let packs = Packs::full();
    packs.write("b/compositions/own.toml", "extends = \"a:yard\"\nprops.post = { prop = \"a:post\", at = [0, 0] }");
    assert_eq!(packs.mistake(), "b/compositions/own.toml:2: props.post.prop: there is no prop \"a:post\", only a unit with this name");
    // The pack "c" has the closest name, but "b" does not require it.
    let packs = Packs::full();
    packs.write("c/pack.toml", "name = \"C\"\nversion = \"1\"\nrequires = [\"a\"]");
    packs.write("c/props/shack.toml", "extends = \"a:hut\"");
    packs.write("b/compositions/own.toml", "extends = \"a:yard\"\nprops.hut = { prop = \"b:shack\", at = [0, 0] }");
    let mistake = packs.mistake();
    assert!(mistake.contains("there is no prop \"b:shack\"; known: a:") && !mistake.contains("c:shack"), "{mistake}");
}

#[test]
fn numbers_of_entries_are_limited() {
    let packs = Packs::full();
    let units: String = (0..500).map(|i| format!("units.u{i} = {{ unit = \"a:house\", side = \"blue\", start = {{ at = [0, 0] }} }}\n")).collect();
    packs.write("b/missions/own.toml", &format!("extends = \"a:mission\"\n{units}"));
    assert_parts(&packs.mistake(), &[": units: expected at most 500 entries, found 50"]);
    let packs = Packs::full();
    packs.write("b/maps/own.toml", &format!("extends = \"a:map\"\nareas.a = {{ cover = \"a:street\", outline = [{}] }}", "[0, 0],".repeat(501)));
    assert_parts(&packs.mistake(), &["own.toml:2: areas.a.outline: expected between 3 and 500 values, found 501"]);
}

#[test]
fn inputs_of_models_exist() {
    let packs = Packs::full();
    let check = |input: &str| {
        let motion = format!("parts = [\"lid\"], input = \"{input}\"");
        packs.write("b/models/own.toml", &format!("extends = \"a:box\"\nanimations.a = {{ {motion}, to = [\"0deg\", \"1deg\"] }}\nslides.s = {{ {motion}, to = [\"0m\", \"1m\"] }}\ncycles.c = {{ {motion}, length = \"1m\" }}\nflames.f = {{ mount = \"nose\", input = \"{input}\", length = \"1m\", radius = \"1m\" }}\nshows.w = {{ {motion}, from = [1, 1] }}"));
        packs.mistakes()
    };
    // Which components a unit has is not known to its model.
    for input in ["helm", "travel_l", "gun.azimuth", "anything.scan", "gun.recoil", "gun.recoil_1", "gun.recoil_12", "gun.spin", "mast.out", "setup.legs"] {
        assert_eq!(check(input), Vec::<String>::new(), "{input}");
    }
    let found = check("helmm");
    let expected = |line: usize, entry: &str| format!("b/models/own.toml:{line}: {entry}.input: there is no input \"helmm\"; did you mean \"helm\"?");
    assert_eq!(found, [expected(2, "animations.a"), expected(3, "slides.s"), expected(4, "cycles.c"), expected(5, "flames.f"), expected(6, "shows.w")]);
    assert_parts(&check("foo")[0], &["there is no input \"foo\"; known: stick_x, ", "travel_r, ", "health, <component>.azimuth, "]);
    assert_parts(&check("gun.azimut")[0], &["components have no input \"azimut\"; did you mean \"azimuth\"?"]);
    // Barrels are counted from 1.
    assert_parts(&check("gun.recoil_0")[0], &["components have no input \"recoil_0\"; did you mean \"recoil_1\" or \"recoil\"?"]);
}

#[test]
fn mistakes_in_instruments_have_their_place() {
    let packs = Packs::full();
    let check = |lines: &str| {
        packs.write("b/models/own.toml", &format!("extends = \"a:box\"\nmounts.eye = {{ at = [0, 1, 3] }}\n{lines}"));
        packs.mistakes()
    };
    let gauge = "instruments.fuel = { type = \"gauge\", at = [0, 1, 2], size = \"0.1m\", input = \"fuel\", range = [0, 8], step = 2 }";
    assert_eq!(check(gauge), Vec::<String>::new());
    assert_eq!(check(&gauge.replace("\"fuel\",", "\"feul\",")), ["b/models/own.toml:3: instruments.fuel.input: there is no input \"feul\"; did you mean \"fuel\"?"]);
    assert_parts(&check(&gauge.replace("0.1m", "0m"))[0], &["own.toml:3: instruments.fuel.size: "]);
    assert_parts(&check(&gauge.replace("gauge", "gouge"))[0], &["own.toml:3: instruments.fuel.type: ", "gauge"]);
    assert_parts(&check(&gauge.replace("step = 2", "step = 2, part = \"lit\""))[0], &["own.toml:3: instruments.fuel.part: ", "lid"]);
}

#[test]
fn unknown_names_are_reported_beside_unknown_places() {
    let packs = Packs::full();
    packs.write("a/maps/map.toml", &format!("{MAP}[places]\nchannel = [\"2km\", 300]\n"));
    packs.write("b/missions/own.toml", "extends = \"a:mission\"\nplayer = \"nobody\"\nunits.hero.start.at = \"chanel\"\nunits.hero.orders.route = \"petrol\"\nzones.goal.at = \"chanel\"");
    let found = packs.mistakes();
    let places: Vec<&str> = found.iter().map(|m| m.split(": ").nth(1).unwrap()).collect();
    assert_eq!(places, ["player", "units.hero.start.at", "units.hero.orders.route", "zones.goal.at"], "{found:#?}");
}

#[test]
fn a_second_form_is_blamed_on_the_file_that_adds_it() {
    assert_parts(&mistake_in_heir("\nlogic.steer.law = { pursuit = 3, pro_nav = 3 }"), &["b/units/own.toml:3: logic.steer.law.", ": only one entry is allowed, found "]);
}

#[test]
fn pack_descriptions_are_checked() {
    let packs = Packs::full();
    packs.write("b/pack.toml", "name = \"b\"\nverion = \"1\"\nrequires = [\"a\"]");
    packs.write("b/units/own.toml", "extends = \"a:missile\"\nhealth = \"much\"");
    let all = packs.mistakes();
    assert_eq!(all, ["b/pack.toml:2: verion: unknown name \"verion\"; did you mean \"version\"?", "b/units/own.toml:2: health: expected a number, found the text \"much\""]);
}

#[test]
fn units_refer_to_existing_things() {
    assert_eq!(mistake_in_heir("model = \"a:bok\""), "b/units/own.toml:2: model: there is no model \"a:bok\"; did you mean \"a:box\"?");
    assert_eq!(mistake_in_heir("model = \"a:box\"\ncomponents.seeker.mount = \"nse\""), "b/units/own.toml:3: components.seeker.mount: the model has no mount \"nse\"; did you mean \"nose\"?");
    assert_parts(&mistake_in_heir("components.seeker.mount = \"nose\""), &["components.seeker.mount: the unit has no model, and therefore no mount \"nose\""]);
    assert_parts(&mistake_in_heir("components.rack = { type = \"launcher\", unit = \"a:balloon\", count = 1 }"), &["components.rack.unit: there is no unit \"a:balloon\"; known: "]);
    assert_parts(&mistake_in_heir("components.control = { type = \"fire_control\", weapons = [\"seeker\"], engages = [], reaction = \"1s\" }"), &["components.control.weapons[0]: the unit has no launcher or gun \"seeker\", only another component with this name; there are none"]);
    let control = |directors: &str| format!("components.control = {{ type = \"fire_control\", weapons = [], engages = [], reaction = \"1s\", directors = {directors} }}");
    assert_parts(&mistake_in_heir(&control("[\"seeker\", \"seekr\"]")), &["components.control.directors[1]: the unit has no radar \"seekr\"; did you mean \"seeker\"?"]);
    assert_parts(&mistake_in_heir(&control("[\"warhead\"]")), &["components.control.directors[0]: the unit has no radar \"warhead\", only another component with this name; known: seeker"]);
}

#[test]
fn abstract_units_cannot_be_used() {
    let packs = Packs::full();
    packs.write("b/units/base.toml", "extends = \"a:missile\"\nabstract = true");
    packs.write("b/units/own.toml", "extends = \"a:missile\"\ncomponents.rack = { type = \"launcher\", unit = \"b:base\", count = 1 }");
    assert_eq!(packs.mistake(), "b/units/own.toml:2: components.rack.unit: the unit \"b:base\" is abstract and can only be extended");
}

#[test]
fn definitions_with_mistakes_still_exist_for_others() {
    let packs = Packs::full();
    packs.write("b/units/broken.toml", "extends = \"a:missile\"\nhealth = true");
    packs.write("b/units/own.toml", "extends = \"a:missile\"\ncomponents.rack = { type = \"launcher\", unit = \"b:broken\", count = 1 }");
    assert_parts(&packs.mistake(), &["b/units/broken.toml:2: health"]);
}

#[test]
fn models_and_maps_refer_to_existing_things() {
    let packs = Packs::full();
    packs.write("b/models/own/model.toml", "file = \"box.glb\"");
    assert_parts(&packs.mistake(), &["b/models/own/model.toml:1: file: the file \"box.glb\" does not exist in ", "b/models/own"]);
    let packs = Packs::full();
    packs.write("b/models/own/model.toml", "extends = \"a:box\"\nflames.main = { mount = \"tail\", input = \"power\", length = \"1m\", radius = \"1m\" }");
    assert_parts(&packs.mistake(), &["flames.main.mount: the model has no mount \"tail\"; known: nose"]);
    let packs = Packs::full();
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nobjects.one = { unit = \"a:hose\", at = [0, 0] }\nobjects.two = { unit = \"a:house\", at = [0, 0], airfield = \"hom\" }");
    assert_eq!(packs.mistakes(), ["b/maps/own.toml:2: objects.one.unit: there is no unit \"a:hose\"; did you mean \"a:house\" or \"a:post\"?", "b/maps/own.toml:3: objects.two.airfield: the map has no airfield \"hom\"; did you mean \"home\"?"]);
    let packs = Packs::full();
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nlayers.scan = { type = \"heightmap\", file = \"scan.png\", at = [0, 0], size = [\"1km\", \"1km\"], height = [\"0m\", \"1m\"] }");
    assert_parts(&packs.mistake(), &["layers.scan.file: the file \"scan.png\" does not exist"]);
}

#[test]
fn models_name_existing_parts() {
    let animation = |part: &str| format!("animations.turn = {{ parts = [\"wheel_l\", \"{part}\"], input = \"helm\", to = [\"0deg\", \"1deg\"] }}");
    let mistakes = [
        ("hidden = [\"lid\", \"lit\"]".to_string(), "hidden[1]: \"box.glb\" has no part \"lit\"; did you mean \"lid\"?"),
        ("hidden_from_cockpit = [\"pilot\"]".to_string(), "hidden_from_cockpit[0]: \"box.glb\" has no part \"pilot\"; known: lid, wheel_l, wheel_r"),
        (animation("weel_r"), "animations.turn.parts[1]: \"box.glb\" has no part \"weel_r\"; did you mean \"wheel_r\""),
        ("slides.recoil = { parts = [\"lit\"], input = \"gun.recoil\", to = [\"0m\", \"1m\"] }".to_string(), "slides.recoil.parts[0]: \"box.glb\" has no part \"lit\"; did you mean \"lid\"?"),
        ("slides.recoil = { parts = [\"lid\"], input = \"gun.recoil\", to = [\"0m\", \"1m\"], direction = [0, 0, 0] }".to_string(), "slides.recoil.direction: a direction needs a length above 0"),
        ("shows.cover = { parts = [\"lid\", \"lit\"], input = \"rack.count\", from = [1, 4] }".to_string(), "shows.cover.parts[1]: \"box.glb\" has no part \"lit\"; did you mean \"lid\"?"),
        ("shows.cover = { parts = [\"lid\"], input = \"rack.count\", from = [4, 1] }".to_string(), "shows.cover.from: no value lies from 4 to 1, so that the parts would never be shown; write the lower one first"),
        ("mounts.nose.part = \"turret\"".to_string(), "mounts.nose.part: \"box.glb\" has no part \"turret\"; known: "),
    ];
    for (change, expected) in mistakes {
        let packs = Packs::full();
        packs.write("a/models/box/model.toml", &format!("file = \"box.glb\"\nmounts.nose.at = [0, 0, -1]\n{change}"));
        let mistake = packs.mistake();
        assert!(mistake.starts_with(&format!("a/models/box/model.toml:3: {expected}")), "{change}: {mistake}");
    }
    let packs = Packs::full();
    packs.write("a/models/box/model.toml", &format!("file = \"box.glb\"\nmounts.nose = {{ at = [0, 0, -1], part = \"lid\" }}\n{}", animation("wheel_r")));
    assert_eq!(packs.mistakes(), Vec::<String>::new());
    for content in ["", "version https://git-lfs.github.com/spec/v1"] {
        packs.write("a/models/box/box.glb", content);
        assert_eq!(packs.mistake(), "a/models/box/model.toml:1: file: the file \"box.glb\" has no usable parts: it is not a GLB file");
    }
}

#[test]
fn pictures_of_models_exist() {
    let packs = Packs::full();
    packs.write("a/models/box/blue paint.png", "");
    packs.write_glb_with("a/models/box/box.glb", &["lid"], &["blue%20paint.png", "data:image/png;base64,AAAA"]);
    assert_eq!(packs.mistakes(), Vec::<String>::new());
    packs.write_glb_with("a/models/box/box.glb", &["lid"], &["blue%20paint.png", "skin.png"]);
    assert_parts(&packs.mistake(), &["a/models/box/model.toml:1: file: \"box.glb\" needs the file \"skin.png\", which does not exist in "]);
}

#[test]
fn missions_refer_to_existing_things() {
    let mistakes = [
        ("map = \"a:mapp\"", "map: there is no map \"a:mapp\"; did you mean \"a:map\"?"),
        ("player = \"herro\"", "player: the mission has no unit \"herro\"; did you mean \"hero\"?"),
        ("player = \"late\"\nunits.late = { unit = \"a:plane\", start.speed = \"90m/s\" }", "player: the unit \"late\" waits to be spawned"),
        ("sides.red.enemies = [\"blu\"]", "sides.red.enemies[0]: the mission has no side \"blu\"; did you mean \"blue\"?"),
        ("sides.red.airfields = [\"hom\"]", "sides.red.airfields[0]: the map has no airfield \"hom\"; did you mean \"home\"?"),
        ("units.hero.unit = \"a:missle\"", "units.hero.unit: there is no unit \"a:missle\"; did you mean \"a:missile\"?"),
        ("units.hero.side = \"green\"", "units.hero.side: the mission has no side \"green\"; known: blue, red"),
        ("units.late.start = { runway = \"home\" }", "units.late.start: only aircraft can start on a runway"),
        ("routes.none = { points = [], speed = \"1m/s\" }", "routes.none.points: a route needs at least one point"),
        ("environment.cloud_top = \"900m\"", "environment: cloud_top must be above cloud_base, which is 1300m"),
        ("units.hero.orders.route = \"patrl\"", "units.hero.orders.route: the mission has no route \"patrl\"; did you mean \"patrol\"?"),
        ("units.hero.orders.attack = [\"late\", \"x\"]", "units.hero.orders.attack[1]: the mission has no unit \"x\""),
        ("units.hero.orders.hunt = { classes = [\"aircraft\"], zone = \"gaol\" }", "units.hero.orders.hunt.zone: the mission has no zone \"gaol\"; did you mean \"goal\"?"),
        ("units.hero.orders.escort = \"x\"", "units.hero.orders.escort: the mission has no unit \"x\""),
        ("units.late.orders.switches.seker = true", "units.late.orders.switches.seker: the unit has no component \"seker\"; did you mean \"seeker\"?"),
        ("units.late.loads.seeker = 3", "units.late.loads.seeker: the unit has no launcher \"seeker\", only another component with this name; there are none"),
        ("units.late.loads.rack = 3", "units.late.loads.rack: the unit has no launcher \"rack\"; there are none"),
        ("triggers.x = { when = { spent = { unit = \"her\", launcher = \"rack\" } }, do = [] }", "triggers.x.when.spent.unit: the mission has no unit \"her\""),
        ("triggers.x = { when = { spent = { unit = \"late\", launcher = \"rack\" } }, do = [] }", "triggers.x.when.spent.launcher: the unit has no launcher \"rack\""),
        ("units.hero.orders.land = \"hme\"", "units.hero.orders.land: the map has no airfield \"hme\""),
        ("units.hero.orders.orbit = \"gaol\"", "units.hero.orders.orbit: the mission has no zone \"gaol\"; did you mean \"goal\"?"),
        ("units.hero.orders.bombard = \"gaol\"", "units.hero.orders.bombard: the mission has no zone \"gaol\"; did you mean \"goal\"?"),
        ("objectives.win.mark = { zone = \"gaol\" }", "objectives.win.mark.zone: the mission has no zone \"gaol\"; did you mean \"goal\"?"),
        ("triggers.x = { when = { inside = { unit = \"her\", zone = \"goal\" } }, do = [] }", "triggers.x.when.inside.unit: the mission has no unit \"her\""),
        ("triggers.x = { when = { inside = { unit = \"hero\", zone = \"gol\" } }, do = [] }", "triggers.x.when.inside.zone: the mission has no zone \"gol\""),
        ("triggers.x = { when = { any = [\"start\", { side_destroyed = \"rd\" }] }, do = [] }", "triggers.x.when.any[1].side_destroyed: the mission has no side \"rd\""),
        ("triggers.x = { when = { not = { done = \"bgin\" } }, do = [] }", "triggers.x.when.not.done: the mission has no trigger \"bgin\"; did you mean \"begin\"?"),
        ("triggers.x = { when = { landed = { unit = \"hero\", airfield = \"hme\" } }, do = [] }", "triggers.x.when.landed.airfield: the map has no airfield \"hme\""),
        ("triggers.x = { when = { complete = \"wn\" }, do = [] }", "triggers.x.when.complete: the mission has no objective \"wn\""),
        ("triggers.x = { when = \"start\", do = [{ fail = \"win\" }, { reveal = \"wn\" }] }", "triggers.x.do[1].reveal: the mission has no objective \"wn\""),
        ("triggers.x = { when = \"start\", do = [{ spawn = [\"hero\"] }] }", "triggers.x.do[0].spawn[0]: the unit \"hero\" is there from the start"),
        ("triggers.x = { when = \"start\", do = [{ order = { unit = \"late\", orders = { route = \"r\" } } }] }", "triggers.x.do[0].order.orders.route: the mission has no route \"r\""),
    ];
    for (change, expected) in mistakes {
        let mistake = mistake_in_mission(change);
        assert!(mistake.starts_with(&format!("b/missions/own.toml:2: {expected}")), "{change}: {mistake}");
    }
}

#[test]
fn targets_can_be_detected_by_somebody() {
    let packs = Packs::full();
    let radar = |detects: &str, role: &str| format!("components.eye = {{ type = \"radar\", band = \"x\", range = \"9km\", detects = {detects}, role = \"{role}\" }}\n");
    let link = |net: &str| format!("components.link = {{ type = \"datalink\", net = \"{net}\", range = \"9km\" }}\n");
    let check = |hunter: &str, helper: &str, side: &str| {
        packs.write("b/units/hunter.toml", &format!("extends = \"a:house\"\n{hunter}"));
        packs.write("b/units/helper.toml", &format!("extends = \"a:house\"\n{helper}"));
        let unit = |kind: &str, side: &str| format!("{{ unit = \"{kind}\", side = \"{side}\", start = {{ at = [0, 0] }} }}");
        let order = "triggers.x = { when = \"start\", do = [{ order = { unit = \"hunter\", orders = { attack = [\"house\"] } } }] }";
        packs.write("b/missions/own.toml", &format!("extends = \"a:mission\"\nunits.hunter = {}\nunits.helper = {}\nunits.house = {}\n{order}", unit("b:hunter", "blue"), unit("b:helper", side), unit("a:house", "red")));
        packs.mistakes()
    };
    let blind = ["b/missions/own.toml:5: triggers.x.do[0].order.orders.attack[0]: no radar or optic of \"hunter\", or of a unit of its side on the same net, detects the class \"structure\", so that the order has no effect"];
    let none: [&str; 0] = [];
    let ships = radar("[\"ship\"]", "search") + &link("one");
    assert_eq!(check(&ships, "", "blue"), blind);
    assert_eq!(check(&radar("[\"structure\"]", "seeker"), "", "blue"), blind, "seekers tell nothing");
    assert_eq!(check(&radar("[]", "search"), "", "blue"), none, "no classes mean all of them");
    let helper = |net: &str| radar("[\"ship\", \"structure\"]", "search") + &link(net);
    assert_eq!(check(&ships, &helper("one"), "blue"), none);
    assert_eq!(check(&ships, &helper("two"), "blue"), blind, "another net");
    assert_eq!(check(&ships, &helper("one"), "red"), blind, "another side");
    let ears = |locates: &str| format!("components.ears = {{ type = \"warning\", bands = [\"x\"]{locates} }}\n");
    assert_eq!(check(&ears(", locates = \"1deg\""), "", "blue"), blind, "the target has no radar");
    // The target is the helper itself, which transmits.
    let hunts = |ears: String| {
        packs.write("b/units/hunter.toml", &format!("extends = \"a:house\"\n{ears}"));
        packs.write("b/units/helper.toml", &format!("extends = \"a:house\"\n{ships}"));
        packs.write("b/missions/own.toml", "extends = \"a:mission\"\nunits.hunter = { unit = \"b:hunter\", side = \"blue\", start = { at = [0, 0] }, orders = { attack = [\"helper\"] } }\nunits.helper = { unit = \"b:helper\", side = \"red\", start = { at = [0, 0] } }");
        packs.mistakes().iter().filter(|m| m.contains("no radar or optic")).count()
    };
    assert_eq!([hunts(ears(", locates = \"1deg\"")), hunts(ears(""))], [0, 1], "only some receivers find places");
}

#[test]
fn a_hunt_needs_eyes_and_weapons() {
    let packs = Packs::full();
    let check = |components: &str| {
        packs.write("b/units/hunter.toml", &format!("extends = \"a:plane\"\ncomponents.radar.detects = [\"aircraft\"]\n{components}"));
        packs.write("b/missions/own.toml", "extends = \"a:mission\"\nunits.hero.unit = \"b:hunter\"\nunits.hero.orders.hunt = { classes = [\"vehicle\"], zone = \"goal\" }");
        packs.mistakes()
    };
    let eyes = "components.eye = { type = \"optic\", range = \"2km\", detects = [\"vehicle\"] }\n";
    let armed = |class: &str| format!("components.rail = {{ type = \"launcher\", unit = \"a:missile\", count = 2, against = [\"{class}\"] }}\n");
    let none: [&str; 0] = [];
    let at = "b/missions/own.toml:3: units.hero.orders.hunt.classes[0]: ";
    assert_eq!(check(&(eyes.to_string() + &armed("vehicle"))), none);
    assert_eq!(check(&(eyes.to_string() + "components.rack = { remove = true }\n" + &armed("ship"))), [format!("{at}\"hero\" has no weapon against the class \"vehicle\"")]);
    assert_eq!(check(&armed("vehicle")), [format!("{at}no radar or optic of \"hero\", or of a unit of its side on the same net, detects the class \"vehicle\"")]);
}

#[test]
fn a_hunt_at_sea_needs_ears_and_weapons() {
    let packs = Packs::full();
    let hull = "motion = { type = \"ship\", length = \"90m\", beam = \"12m\", draft = \"4m\", center = [0, 0, 0], max_speed = \"30kt\", response = \"40s\", turning_radius = \"300m\" }";
    let sinker = "extends = \"a:missile\"\nmotion.sinks = \"7m/s\"";
    let check = |components: &str| {
        packs.write("b/units/sinker.toml", sinker);
        packs.write("b/units/hunter.toml", &format!("name = \"Hunter\"\nclass = \"ship\"\nsignature = {{ front = \"1m2\", side = \"1m2\", rear = \"1m2\" }}\n{hull}\n{components}"));
        packs.write("b/missions/own.toml", "extends = \"a:mission\"\nunits.hunter = { unit = \"b:hunter\", side = \"blue\", start = { at = [0, 0] }, orders = { hunt = { classes = [\"submarine\"], zone = \"goal\" } } }");
        packs.mistakes()
    };
    let ears = "components.sonar = { type = \"sonar\", range = \"2km\" }\n";
    let rack = |unit: &str| format!("components.rack = {{ type = \"launcher\", unit = \"{unit}\", count = 2, needs_target = false, against = [\"submarine\"] }}\n");
    let none: [&str; 0] = [];
    let at = "b/missions/own.toml:2: units.hunter.orders.hunt.classes[0]: ";
    assert_eq!(check(&(ears.to_string() + &rack("b:sinker"))), none, "charges that roll into the water are weapons");
    assert_eq!(check(&(ears.to_string() + &rack("a:missile"))), [format!("{at}\"hunter\" has no weapon against the class \"submarine\"")]);
    assert_eq!(check(&rack("b:sinker")), [format!("{at}no radar, optic or sonar of \"hunter\", or of a unit of its side on the same net, detects the class \"submarine\"")]);
}

#[test]
fn what_senses_heat_needs_something_warm() {
    let packs = Packs::full();
    let check = |eye: &str| {
        packs.write("b/units/post.toml", &format!("extends = \"a:house\"\ncomponents.eye = {{ type = \"optic\", range = \"2km\", {eye} }}"));
        packs.mistakes()
    };
    let none: [&str; 0] = [];
    let cold = ["b/units/post.toml:2: components.eye.detects: no unit of these classes has a \"heat\", so that the optic never finds anything"];
    assert_eq!(check("detects = [\"vehicle\"]"), none, "it looks for shapes");
    assert_eq!(check("senses = \"heat\", detects = [\"vehicle\"]"), cold);
    packs.write("b/units/patch.toml", "patch = \"a:plane\"\nheat = { front = 0.2, side = 0.5, rear = 1 }");
    assert_eq!(check("senses = \"heat\", detects = [\"vehicle\"]"), cold, "only an aircraft is warm");
    assert_eq!(check("senses = \"heat\", detects = [\"vehicle\", \"aircraft\"]"), none);
}

#[test]
fn loads_and_runways_fit_the_unit() {
    let packs = Packs::full();
    let check = |change: &str| {
        packs.write("b/missions/own.toml", &format!("extends = \"a:mission\"\n\n{change}"));
        packs.mistakes()
    };
    let none: [&str; 0] = [];
    assert_eq!(check("units.hero.start = { runway = \"home\" }\nunits.hero.loads.rack = 4\ntriggers.x = { when = { spent = { unit = \"hero\", launcher = \"rack\" } }, do = [] }"), none);
    assert_eq!(check("units.hero.start = { runway = \"away\" }"), ["b/missions/own.toml:3: units.hero.start.runway: the map has no airfield \"away\"; known: home"]);
    assert_eq!(check("units.hero.loads.rack = 5"), ["b/missions/own.toml:3: units.hero.loads.rack: the launcher \"rack\" holds only 4"]);
    assert_eq!(check("units.hero.loads.gun = 5"), ["b/missions/own.toml:3: units.hero.loads.gun: the unit has no launcher \"gun\", only another component with this name; known: rack"]);
}

#[test]
fn missions_name_places_of_their_map() {
    let packs = Packs::full();
    packs.write("a/maps/map.toml", &format!("{MAP}[places]\nchannel = [\"2km\", 300]\n"));
    let places = "units.hero.start.at = \"channel\"\nroutes.patrol.points = [[1, 2], \"channel\"]\nzones.goal.at = \"channel\"\nobjectives.win.mark = { at = \"channel\" }";
    packs.write("b/missions/own.toml", &format!("extends = \"a:mission\"\n{places}"));
    // A map that changes the place moves everything that a mission puts there.
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nplaces.channel = [0, \"-1km\"]");
    packs.write("b/missions/moved.toml", "extends = \"b:own\"\nmap = \"b:own\"");
    assert_eq!(packs.mistakes(), Vec::<String>::new());
    let library = packs.load();
    let all = |id: &str| {
        let m = &library.missions[&id.into()].value;
        let (Start::At(start), Some(Mark::At(mark))) = (&m.units["hero"].start, &m.objectives["win"].mark) else { panic!() };
        [start.at, m.routes["patrol"].points[1], m.zones["goal"].at, *mark].map(|p| (p.east, p.north))
    };
    assert_eq!((all("b:own"), all("b:moved")), ([(2000.0, 300.0); 4], [(0.0, -1000.0); 4]));
    assert_eq!(library.missions[&"b:own".into()].value.routes["patrol"].points[0].north, 2.0);

    packs.write("b/missions/moved.toml", "extends = \"b:own\"\nzones.goal.at = \"chanel\"\nroutes.patrol.points = [\"east\"]");
    let expected = ["b/missions/moved.toml:2: zones.goal.at: the map has no place \"chanel\"; did you mean \"channel\"?", "b/missions/moved.toml:3: routes.patrol.points[0]: the map has no place \"east\"; known: channel"];
    assert_eq!(packs.mistakes(), expected);
    // An unknown or unreadable map is the only mistake, although its places are unknown as well.
    packs.write("b/missions/moved.toml", "extends = \"b:own\"\nmap = \"b:onw\"");
    assert_eq!(packs.mistake(), "b/missions/moved.toml:2: map: there is no map \"b:onw\"; did you mean \"b:own\"?");
    packs.write("b/missions/moved.toml", "extends = \"b:own\"\nmap = \"b:own\"");
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nsize = 3");
    assert_parts(&packs.mistake(), &["b/maps/own.toml:2: size: "]);
    // The terrain itself is made of coordinates.
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nlayers.first.at = \"channel\"");
    assert_parts(&packs.mistake(), &["b/maps/own.toml:2: layers.first.at: expected a list, found the text \"channel\""]);
}

#[test]
fn maps_name_their_own_places() {
    let packs = Packs::full();
    let entries = "places.farm = { at = [\"1km\", 200], name = \"Farm\" }\nroads.r = { surface = \"a:street\", through = [[0, 0], \"farm\"] }\ntowns.t = { name = \"T\", at = \"farm\", radius = \"99m\", houses = 3, style = \"a:hamlet\" }\nareas.a = { cover = \"a:street\", at = \"farm\", radius = \"9m\" }\nlines.l = { prop = \"a:fence\", points = [\"farm\", [0, 0]] }\ngroups.g = { composition = \"a:yard\", at = \"farm\" }\nobjects.o = { prop = \"a:hut\", at = \"farm\" }";
    packs.write("b/maps/own.toml", &format!("extends = \"a:map\"\n{entries}"));
    packs.write("b/missions/own.toml", "extends = \"a:mission\"\nmap = \"b:own\"\nzones.goal.at = \"farm\"");
    assert_eq!(packs.mistakes(), Vec::<String>::new());
    let library = packs.load();
    let map = &library.maps[&"b:own".into()].value;
    let found = [map.roads["r"].through[1], map.towns["t"].at, map.areas["a"].at.unwrap(), map.lines["l"].points[0], map.groups["g"].at, map.objects["o"].at, library.missions[&"b:own".into()].value.zones["goal"].at];
    assert!(found.iter().all(|p| (p.east, p.north) == (1000.0, 200.0)));

    packs.write("b/maps/own.toml", &format!("extends = \"a:map\"\n{entries}\nobjects.p = {{ prop = \"a:hut\", at = \"fram\" }}\nobjects.q = {{ prop = \"a:hut\", airfield = \"home\", at = \"farm\" }}"));
    let found = packs.mistakes();
    assert_eq!(found.len(), 2, "{found:#?}");
    assert_eq!(found[0], "b/maps/own.toml:9: objects.p.at: the map has no place \"fram\"; did you mean \"farm\"?");
    assert_parts(&found[1], &["b/maps/own.toml:10: objects.q.at: the place \"farm\" cannot be used together with \"airfield\""]);
}

#[test]
fn definitions_of_the_ground_fit_together() {
    // A definition of the pack "b", and the only mistake in it.
    let mistake = |file: &str, text: &str| {
        let packs = Packs::full();
        packs.write(&format!("b/{file}.toml"), text);
        let mistake = packs.mistake();
        mistake.strip_prefix(&format!("b/{file}.toml:")).unwrap_or_else(|| panic!("{mistake}")).to_string()
    };
    let map = |entry: &str| mistake("maps/own", &format!("extends = \"a:map\"\n{entry}"));
    for (found, wanted) in [
        (mistake("props/own", "extends = \"a:hut\"\nruin = \"b:own\""), "2: ruin: \"b:own\" would become itself again after its destruction"),
        (mistake("props/own", "extends = \"a:hut\"\nsolids.far = { at = [9000000, 0, 0], size = [\"1m\", \"1m\", \"1m\"] }"), "2: solids.far.at[0]: 9000000 is out of range; the value must be between -1000 and 1000"),
        (mistake("props/own", "extends = \"a:hut\"\nsolids.vast = { size = [\"9000km\", \"1m\", \"1m\"] }"), "2: solids.vast.size[0]: \"9000km\" is out of range; the value must be above 0m and at most 500m"),
        (mistake("props/own", "extends = \"a:fence\"\njoint = \"0.01mm\""), "2: joint: \"0.01mm\" is out of range; the value must be between 0.5m and 100m"),
        (mistake("compositions/own", "extends = \"a:yard\"\npad = { radius = \"99km\", blend = \"9m\" }"), "2: pad.radius: \"99km\" is out of range; the value must be above 0m and at most 2km"),
        (mistake("compositions/own", "extends = \"a:yard\"\npad = { radius = \"20m\", blend = \"10m\" }\nprops.far = { prop = \"a:hut\", at = [0, 46] }"), "3: props.far.at: the prop stands 46m from the center, but the \"pad\" ends at 30m with its \"blend\""),
        (mistake("compositions/own", "extends = \"a:yard\"\nprops.far = { prop = \"a:hut\", at = [3000000, 0] }"), "2: props.far.at[0]: 3000000 is out of range; the value must be between -5000 and 5000"),
        (mistake("compositions/own", "extends = \"a:yard\"\nprops.far = { prop = \"a:hut\", at = [0, \"-6km\"] }"), "2: props.far.at[1]: \"-6km\" is out of range; the value must be between -5km and 5km"),
        (mistake("styles/own", "extends = \"a:hamlet\"\nblock = [\"30m\", \"99km\"]"), "2: block[1]: \"99km\" is out of range; the value must be between 30m and 1km"),
        (map("size = \"501km\""), "2: size: \"501km\" is out of range; the value must be above 0m and at most 500km"),
        (map("towns.t = { name = \"T\", at = [0, 0], radius = \"6km\", houses = 3, style = \"a:hamlet\" }"), "2: towns.t.radius: \"6km\" is out of range; the value must be above 0m and at most 5km"),
        (map("layers.first.blend = \"1mm\""), "2: layers.first.blend"),
        (mistake("props/own", "extends = \"a:hut\"\nmodel = \"a:bax\""), "2: model: there is no model \"a:bax\"; did you mean \"a:box\"?"),
        (mistake("props/own", "extends = \"a:fence\"\nsolids.boards.size = [\"0m\", \"1m\", \"1m\"]"), "2: solids.boards.size[0]: "),
        (mistake("surfaces/own", "extends = \"a:street\"\nroad.steepest = \"31deg\""), "2: road.steepest: "),
        (mistake("models/own", "extends = \"a:box\"\nlevels = [\"box_1.glb\"]"), "2: levels[0]: the file \"box_1.glb\" does not exist"),
        (mistake("surfaces/own", "extends = \"a:street\"\ngrowth.a = { plant = \"a:birch\" }"), "2: growth.a"),
        (mistake("surfaces/own", "extends = \"a:street\"\nplots = { size = [\"50m\", \"60m\"], fields.a = { surface = \"a:street\" }, borders.b = { prop = \"a:hut\", share = 1 } }"), "2: plots.borders.b.spacing: \"a:hut\" has no \"joint\" with which it could be set end to end; "),
        (mistake("surfaces/own", "extends = \"a:street\"\nplots = { size = [\"50m\", \"60m\"], fields.a = { surface = \"a:street\" }, borders.b = { plant = \"a:birch\", share = 1 } }"), "2: plots.borders.b.spacing: the distance between the plants is missing"),
        (mistake("surfaces/own", "extends = \"a:street\"\nplots = { size = [\"50m\", \"60m\"], fields.a = { surface = \"a:street\" }, terraces = { prop = \"a:hut\", from = \"9deg\", rise = \"3m\" } }"), "2: plots.terraces.prop: \"a:hut\" has no \"joint\""),
        (mistake("surfaces/own", "extends = \"a:street\"\nplots = { size = [\"50m\", \"60m\"], fields.a = { surface = \"a:street\", slope = [\"9deg\", \"9deg\"] } }"), "2: plots.fields.a.slope: the second value must be above the first"),
        (mistake("surfaces/own", "extends = \"a:street\"\nscatter.a = { prop = \"a:hut\", density = 9, scale = [2, 1] }"), "2: scatter.a.scale: the second value must not be below the first"),
        (mistake("surfaces/own", "extends = \"a:street\"\nroad.rail = \"a:hut\""), "2: road.rail: \"a:hut\" has no \"joint\""),
        (mistake("styles/own", "extends = \"a:hamlet\"\nhouses.hut.count = 1"), "2: houses: at least one house without \"count\" is needed"),
        (mistake("styles/own", "extends = \"a:hamlet\"\nhouses.b = { prop = \"a:hut\", within = [0.5, 0.5] }"), "2: houses.b.within: the second value must be above the first"),
        (mistake("styles/own", "extends = \"a:hamlet\"\nfurniture.a = { spacing = \"9m\" }"), "2: furniture.a: either a \"prop\" or a \"plant\" is needed"),
        (mistake("styles/own", "extends = \"a:hamlet\"\ngarden.a = { plant = \"a:birch\", spacing = [\"3m\", \"3m\"] }"), "2: garden.a.spacing: plants grow by chance in gardens; use \"density\""),
        (mistake("surfaces/own", "extends = \"a:street\"\nplots = { size = [\"50m\", \"60m\"], fields.a = { surface = \"b:own\" } }"), "2: plots.fields.a.surface: \"b:own\" is divided into fields itself"),
        (mistake("styles/own", "extends = \"a:hamlet\"\nstreet = \"b:mud\""), "2: street: there is no surface \"b:mud\"; "),
        (mistake("compositions/own", "extends = \"a:yard\"\nlines.fence.spacing = \"3m\""), "2: lines.fence.spacing: the pieces of \"a:fence\" are set end to end"),
        (mistake("compositions/own", "extends = \"a:yard\"\nfloors.ground.outline = [[0, 0], [9, 0], [2, 2], [0, 9]]"), "2: floors.ground.outline: "),
        (map("lines.l = { prop = \"a:hut\", points = [[0, 0], [9, 9]] }"), "2: lines.l.spacing: \"a:hut\" has no \"joint\" with which it could be set end to end; add the distance between the props"),
        (map("areas.a = { cover = \"a:street\", at = [0, 0] }"), "2: areas.a"),
        (map("areas.a = { cover = \"a:street\", at = [0, 0], radius = \"9m\", outline = [[0, 0], [9, 0], [0, 9]] }"), "2: areas.a"),
        (map("objects.o = { at = [0, 0] }"), "2: objects.o"),
        (map("objects.o = { prop = \"a:hut\", unit = \"a:house\", at = [0, 0] }"), "2: objects.o"),
        (map("groups.g = { composition = \"a:yrad\", at = [0, 0] }"), "2: groups.g.composition: there is no composition \"a:yrad\"; did you mean \"a:yard\"?"),
    ] {
        assert!(found.starts_with(wanted), "{found}\ninstead of {wanted}");
    }
    // A house without a size.
    let packs = Packs::full();
    packs.write("a/props/tent.toml", "name = \"Tent\"\nmodel = \"a:box\"");
    packs.write("b/styles/own.toml", "extends = \"a:hamlet\"\nhouses.b = { prop = \"a:tent\" }");
    assert_eq!(packs.mistake(), "b/styles/own.toml:2: houses.b.prop: \"a:tent\" has no \"solids\", which tell the size of a house");
    // A surface without the shape of a road.
    let packs = Packs::full();
    packs.write("a/surfaces/mud.toml", "name = \"Mud\"\ncolors = [\"#444444\"]");
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nroads.r = { surface = \"a:mud\", through = [[0, 0], [99, 99]] }");
    assert_eq!(packs.mistake(), "b/maps/own.toml:2: roads.r.surface: the surface \"a:mud\" has no \"road\" entry; known: a:street");
}

#[test]
fn mistakes_in_the_environment_of_a_map_are_not_those_of_its_missions() {
    let packs = Packs::full();
    packs.write("a/maps/map.toml", &format!("{MAP}[environment]\nclouds = 2\n"));
    assert_eq!(packs.mistake(), "a/maps/map.toml:25: environment.clouds: 2 is out of range; the value must be between 0 and 1");
    packs.write("a/maps/map.toml", &format!("{MAP}[environment]\ncloud_top = \"1km\"\n"));
    assert_eq!(packs.mistake(), "a/maps/map.toml:24: environment: cloud_top must be above cloud_base, which is 1300m");
}

#[test]
fn single_missions_can_be_checked() {
    let packs = Packs::full();
    let library = packs.load();
    let mut mission = (*library.missions[&"a:mission".into()].value).clone();
    assert_eq!(library.check_mission(&mission), Vec::<String>::new());
    mission.player = "nobody".into();
    mission.map = "a:nowhere".into();
    assert_eq!(library.check_mission(&mission), ["player: the mission has no unit \"nobody\"; known: hero, late", "map: there is no map \"a:nowhere\"; known: a:map"]);
}

#[test]
fn a_missing_directory_is_an_error() {
    let packs = Packs::new(&[]);
    let error = Library::load(&packs.0.path().join("none")).unwrap_err().to_string();
    assert!(error.contains("none: "), "{error}");
}
