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

const MISSION: &str = r##"
name = "Mission"
map = "a:map"
player = "hero"
sides = { blue = { name = "Blue", color = "#0000ff" }, red = { name = "Red", color = "#ff0000", enemies = ["blue"] } }
[units.hero]
unit = "a:missile"
side = "blue"
start = { at = [0, 0] }
[units.late]
unit = "a:missile"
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
do = [{ spawn = ["late"] }]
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
        packs.write("a/maps/map.toml", MAP);
        packs.write("a/missions/mission.toml", MISSION);
        packs.write("a/models/box/model.toml", "file = \"box.glb\"\nmounts = { nose = { at = [0, 0, -1] } }");
        packs.write_glb("a/models/box/box.glb", &["lid", "wheel_l", "wheel_r"]);
        packs
    }

    /// A GLB file without geometry.
    fn write_glb(&self, path: &str, nodes: &[&str]) {
        let nodes: Vec<String> = nodes.iter().map(|n| format!("{{\"name\":\"{n}\"}}")).collect();
        let mut json = format!("{{\"asset\":{{\"version\":\"2.0\"}},\"nodes\":[{}]}}", nodes.join(","));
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
        "extends = \"a:map\"\n[layers.fourth]\ntype = \"island\"\nat = [0, 0]\nradius = \"1km\"\npeak = \"9m\"\n[layers.first]\ntype = \"plateau\"\nat = [0, 0]\nradius = \"1m\"\nheight = \"1m\"\nblend = \"1m\"\n[layers.second]\nremove = true",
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
    assert_eq!(mistake_in_heir("[motion]\nmax_load = 2\nmax_lod = 3"), "b/units/own.toml:4: motion.max_lod: unknown name \"max_lod\"; known: center, corner_speed, drag, lifetime, max_load, response, stages, stall_speed, type");
    let packs = Packs::full();
    packs.write("a/units/missile.toml", &MISSILE.replace("max_load", "max_lod"));
    assert_eq!(packs.mistake(), "a/units/missile.toml:8: motion.max_lod: unknown name \"max_lod\"; did you mean \"max_load\"?");
}

#[test]
fn mistakes_inside_of_components_and_blocks_have_their_place() {
    assert_eq!(mistake_in_heir("[components.seeker]\nrange = \"9\""), "b/units/own.toml:3: components.seeker.range: expected a number with one of the units m, km, ft, nm, in quotes, found the text \"9\"");
    assert_eq!(mistake_in_heir("[logic]\nsteer = { law = { pro_naw = 3 } }"), "b/units/own.toml:3: logic.steer.law.pro_naw: unknown name \"pro_naw\"; did you mean \"pro_nav\"?");
    assert_parts(&mistake_in_heir("[logic]\nsteer.law = { pro_nav = 3, pursuit = 3 }"), &["logic.steer.law: only one entry is allowed, found \"pro_nav\" and \"pursuit\""]);
    assert_parts(&mistake_in_heir("[logic]\n\"seeker.on\" = { above = true }"), &["own.toml:3: logic.\"seeker.on\".above: expected a number or", "found true"]);
    assert_parts(&mistake_in_heir("[components.nose]\ntype = \"rader\""), &["own.toml:3: components.nose.type: unknown name \"rader\"; did you mean \"radar\"?"]);
    assert_parts(&mistake_in_heir("[components.nose]\ntpye = \"radar\""), &["own.toml:3: components.nose.tpye: unknown name \"tpye\"; did you mean \"type\"?"]);
    assert_parts(&mistake_in_heir("[components.nose]\nband = \"x\""), &["own.toml:2: components.nose: \"type\" is missing; known: radar, jammer, "]);
    assert_parts(&mistake_in_heir("[logic]\nsteer = { block = \"fly\" }"), &["logic.steer.block: unknown name \"fly\"; known: select, range, compare, "]);
    assert_parts(&mistake_in_heir("components.seeker.detects = [\"ship\", \"plane\"]"), &["components.seeker.detects[1]: unknown name \"plane\"; known: aircraft, ship"]);
    assert_parts(&mistake_in_heir("components.seeker.elevation = [\"1deg\"]"), &["components.seeker.elevation: expected 2 values, found 1"]);
}

#[test]
fn mistakes_inside_of_conditions_have_their_place() {
    assert_parts(&mistake_in_mission("triggers.begin.when = { all = [{ time = \"3s\" }, { airborn = \"hero\" }] }"), &["triggers.begin.when.all[1].airborn: unknown name \"airborn\"; did you mean \"airborne\"?"]);
    assert_parts(&mistake_in_mission("triggers.begin.when = \"airborne\""), &["triggers.begin.when: \"airborne\" needs a value and is written as { airborne = ... }"]);
    assert_parts(&mistake_in_mission("triggers.begin.when = \"begin\""), &["triggers.begin.when: unknown name \"begin\"; known: start, "]);
    assert_parts(&mistake_in_mission("triggers.begin.do = [{ message = { txt = \"x\" } }]"), &["triggers.begin.do[0].message.txt: unknown name \"txt\"; did you mean \"text\"?"]);
    assert_parts(&mistake_in_mission("triggers.begin.do = [{}]"), &["triggers.begin.do[0]: one entry is missing; known: message, spawn, "]);
    assert_parts(&mistake_in_mission("units.hero.start = { at = [\"x\", 1] }"), &["units.hero.start.at[0]: expected a number or a number with one of the units m, km, ft, nm, in quotes, found the text \"x\""]);
    assert_parts(&mistake_in_mission("units.hero.start = { runwya = \"home\" }"), &["units.hero.start.runwya: unknown name \"runwya\"; did you mean \"runway\"?"]);
    assert_parts(&mistake_in_mission("environment = { visibilty = \"1km\" }"), &["environment.visibilty: unknown name \"visibilty\"; did you mean \"visibility\"?"]);
}

#[test]
fn values_have_to_be_sensible() {
    assert_parts(&mistake_in_heir("health = nan"), &["own.toml:2: health: expected a finite number, found nan"]);
    assert_parts(&mistake_in_heir("components.rack = { type = \"launcher\", unit = \"a:missile\", count = -1 }"), &["components.rack.count: -1 is too small; the lowest value is 0"]);
    assert_parts(&mistake_in_heir("components.rack = { type = \"launcher\", unit = \"a:missile\", count = 1.5 }"), &["components.rack.count: expected a whole number, found 1.5"]);
    assert_parts(&mistake_in_heir("components.rack = { type = \"launcher\", unit = \"missile\", count = 1 }"), &["components.rack.unit: expected name of a definition as \"pack:name\""]);
    assert_parts(&mistake_in_mission("sides.blue.color = \"blue\""), &["sides.blue.color: expected a color as \"#rrggbb\", found the text \"blue\""]);
    assert_parts(&mistake_in_mission("zones.\"Goal 2\" = { at = [0, 0], radius = \"1m\" }"), &["zones.\"Goal 2\": \"Goal 2\" is not a valid name; expected lowercase letters"]);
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
    packs.write("a/units/battery.toml", &format!("{HOUSE}[components.gun]\ntype = \"gun\"\nrange = \"1km\"\nrate = 9\nrounds = 9\ndamage = 9\nspread = \"1deg\"\n[components.control]\ntype = \"fire_control\"\nweapons = [\"gun\"]\nengages = []\nreaction = \"1s\""));
    packs.write("b/units/own.toml", "extends = \"a:battery\"\ncomponents.gun.remove = true");
    assert_eq!(packs.mistake(), "a/units/battery.toml:14: components.control.weapons[0]: the unit has no launcher or gun \"gun\"; there are none (in unit \"b:own\" of b/units/own.toml)");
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
    assert_eq!(packs.mistake(), "b/units/own.toml:1: patch: there is no unit \"a:tower\"; known: a:house, a:missile");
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
    assert_parts(&mistake_in_heir("components.rack = { type = \"launcher\", unit = \"a:flare\", count = 1 }"), &["components.rack.unit: there is no unit \"a:flare\"; known: "]);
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
    assert_eq!(packs.mistakes(), ["b/maps/own.toml:2: objects.one.unit: there is no unit \"a:hose\"; did you mean \"a:house\"?", "b/maps/own.toml:3: objects.two.airfield: the map has no airfield \"hom\"; did you mean \"home\"?"]);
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
fn missions_refer_to_existing_things() {
    let mistakes = [
        ("map = \"a:mapp\"", "map: there is no map \"a:mapp\"; did you mean \"a:map\"?"),
        ("player = \"herro\"", "player: the mission has no unit \"herro\"; did you mean \"hero\"?"),
        ("player = \"late\"", "player: the unit \"late\" waits to be spawned"),
        ("sides.red.enemies = [\"blu\"]", "sides.red.enemies[0]: the mission has no side \"blu\"; did you mean \"blue\"?"),
        ("units.hero.unit = \"a:missle\"", "units.hero.unit: there is no unit \"a:missle\"; did you mean \"a:missile\"?"),
        ("units.hero.side = \"green\"", "units.hero.side: the mission has no side \"green\"; known: blue, red"),
        ("units.hero.start = { runway = \"home\" }", "units.hero.start: only aircraft can start on a runway"),
        ("routes.none = { points = [], speed = \"1m/s\" }", "routes.none.points: a route needs at least one point"),
        ("environment.cloud_top = \"900m\"", "environment: cloud_top must be above cloud_base, which is 1300m"),
        ("units.hero.orders.route = \"patrl\"", "units.hero.orders.route: the mission has no route \"patrl\"; did you mean \"patrol\"?"),
        ("units.hero.orders.attack = [\"late\", \"x\"]", "units.hero.orders.attack[1]: the mission has no unit \"x\""),
        ("units.hero.orders.switches.seker = true", "units.hero.orders.switches.seker: the unit has no component \"seker\"; did you mean \"seeker\"?"),
        ("units.hero.loads.seeker = 3", "units.hero.loads.seeker: the unit has no launcher \"seeker\", only another component with this name; there are none"),
        ("units.hero.loads.rack = 3", "units.hero.loads.rack: the unit has no launcher \"rack\"; there are none"),
        ("triggers.x = { when = { spent = { unit = \"her\", launcher = \"rack\" } }, do = [] }", "triggers.x.when.spent.unit: the mission has no unit \"her\""),
        ("triggers.x = { when = { spent = { unit = \"hero\", launcher = \"rack\" } }, do = [] }", "triggers.x.when.spent.launcher: the unit has no launcher \"rack\""),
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
fn loads_and_runways_fit_the_unit() {
    let packs = Packs::full();
    let motion = r#"
type = "aircraft"
center = [0, 2, 11]
length = "19m"
mass = { empty = "17t", fuel = "7t" }
wing = { area = "48m2", span = "12m", stall = "21deg" }
engine = { dry = "128kN", reheat = "216kN", dry_flow = "3kg/s", reheat_flow = "11kg/s", spool = "2s" }
performance = { dry_speed = "0.9mach", sea_speed = "1.1mach", high_speed = "2mach", altitude = "11km", landing_speed = "138kt", roll_rate = "210deg/s", max_load = 8, min_load = -3 }
legs = []
hull = []
"#;
    let rack = "[components.rack]\ntype = \"launcher\"\nunit = \"a:missile\"\ncount = 4\n[components.gun]\ntype = \"gun\"\nrange = \"1km\"\nrate = 9\nrounds = 90\ndamage = 9\nspread = \"1deg\"\n";
    packs.write("a/units/plane.toml", &format!("{}[motion]{motion}{rack}", HOUSE.replace("motion = { type = \"fixed\" }", "")));
    let check = |change: &str| {
        packs.write("b/missions/own.toml", &format!("extends = \"a:mission\"\nunits.hero.unit = \"a:plane\"\n{change}"));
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
    // Maps themselves are made of coordinates.
    packs.write("b/maps/own.toml", "extends = \"a:map\"\nlayers.first.at = \"channel\"");
    assert_parts(&packs.mistake(), &["b/maps/own.toml:2: layers.first.at: expected a list, found the text \"channel\""]);
}

#[test]
fn mistakes_in_the_environment_of_a_map_are_not_those_of_its_missions() {
    let packs = Packs::full();
    packs.write("a/maps/map.toml", &format!("{MAP}[environment]\nclouds = 2\n"));
    assert_eq!(packs.mistake(), "a/maps/map.toml:24: environment: clouds must lie between 0 and 1");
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
