//! Keeps `docs/modding.md` true: its examples load, and its tables name exactly the entries that exist.
//!
//! Every TOML block says what it is behind the language: `file=<path in packs>` for a whole file, or `in=<kind of unit, map, or voyage for a mission>` for a part of a definition.
//! A comment `<!-- fields: Type -->` or `<!-- variants: Type -->` stands before the table that describes a type; `Type.tag` is one form of a type.

use kazakiri_data::instrument::{COMPONENT_CONDITIONS, CONDITIONS, DisplayUnit, INSTRUMENT_INPUTS, LETTERS};
use kazakiri_data::model::{COMPONENT_INPUTS, INPUTS, NUMBERED_INPUTS, SETUP_INPUT};
use kazakiri_data::pack::PackInfo;
use kazakiri_data::unit::logic::SignalType;
use kazakiri_data::unit::{Component, Motion};
use kazakiri_data::{Composition, Library, Map, Mission, Model, Plant, Prop, Style, Surface, Unit, schema};
use kazakiri_sim::logic;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn document() -> String {
    std::fs::read_to_string(root().join("docs/modding.md")).unwrap()
}

fn write(path: &Path, content: impl AsRef<[u8]>) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn copy(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() { copy(&path, &target) } else { write(&target, std::fs::read(&path).unwrap()) }
    }
}

/// A TOML block of the document.
struct Example {
    line: usize,
    place: String,
    text: String,
}

fn examples() -> Vec<Example> {
    let mut found: Vec<Example> = vec![];
    let mut open = false;
    for (i, line) in document().lines().enumerate() {
        if open && line.starts_with("```") {
            open = false;
        } else if open {
            let text = &mut found.last_mut().unwrap().text;
            *text += line;
            *text += "\n";
        } else if let Some(marks) = line.strip_prefix("```toml") {
            let place = marks.trim().to_string();
            assert!(!place.is_empty(), "line {}: the example does not say what it is", i + 1);
            found.push(Example { line: i + 1, place, text: String::new() });
            open = true;
        }
    }
    found
}

/// Definitions that parts of definitions in the document complete.
const BASES: [(&str, &str, &str); 9] = [
    ("aircraft", "units", "extends = \"std:interceptor\""),
    ("helicopter", "units", "extends = \"std:helicopter\""),
    ("vehicle", "units", "extends = \"std:truck\""),
    (
        "missile",
        "units",
        r#"
name = "Missile"
class = "missile"
signature = { front = "0.1m2", side = "0.2m2", rear = "0.1m2" }
motion = { type = "missile", stages = [], drag = 0.001, max_load = 10, lifetime = "60s" }
components.seeker = { type = "radar", band = "x", range = "9km" }
components.warhead = { type = "warhead", damage = 100, penetration = 150, radius = "20m", fuse = "8m" }
logic."seeker.on" = { block = "compare", input = "self.time", above = "2s" }
"#,
    ),
    (
        "ship",
        "units",
        r#"
name = "Ship"
class = "ship"
signature = { front = "1000m2", side = "3000m2", rear = "1000m2" }
motion = { type = "ship", length = "90m", beam = "12m", draft = "4m", center = [0, 0, 45], max_speed = "20kt", response = "40s", turning_radius = "400m" }
"#,
    ),
    (
        "torpedo",
        "units",
        r#"
name = "Torpedo"
class = "torpedo"
signature = { front = "0.1m2", side = "0.2m2", rear = "0.1m2" }
motion = { type = "torpedo", speed = "50kt", turning_radius = "90m", run = "9km" }
components.sonar = { type = "sonar", range = "300m", ping = "1km" }
components.warhead = { type = "warhead", damage = 100, penetration = 450, radius = "20m", fuse = "3m" }
"#,
    ),
    (
        "mine",
        "units",
        r#"
name = "Mine"
class = "mine"
signature = { front = "0.1m2", side = "0.1m2", rear = "0.1m2" }
motion = { type = "buoy", depth = "5m" }
components.warhead = { type = "warhead", damage = 100, penetration = 450, radius = "20m", fuse = "3m" }
"#,
    ),
    (
        "voyage",
        "missions",
        r##"
name = "Voyage"
map = "doc:map"
player = "boat"
[sides.blue]
name = "Blue"
color = "#4f9dff"
enemies = ["red"]
[sides.red]
name = "Red"
color = "#ff5a4f"
[units.boat]
unit = "std:patrol_boat"
side = "blue"
start = { at = [-8000, -8000] }
"##,
    ),
    ("map", "maps", "name = \"Map\"\nsize = \"20km\""),
];

/// Writes the standard pack and the examples into a directory for packs.
fn unpack(packs: &Path, examples: &[Example]) {
    copy(&root().join("packs/std"), &packs.join("std"));
    write(&packs.join("doc/pack.toml"), "name = \"Parts\"\nversion = \"1\"\nrequires = [\"std\", \"my_mod\"]");
    for (name, folder, text) in BASES {
        write(&packs.join(format!("doc/{folder}/{name}.toml")), text);
    }
    for example in examples {
        if let Some(path) = example.place.strip_prefix("file=") {
            write(&packs.join(path), &example.text);
        } else {
            let base = example.place.strip_prefix("in=").unwrap_or_else(|| panic!("line {}: unknown mark", example.line));
            let (_, folder, _) = BASES.iter().find(|(name, ..)| *name == base).unwrap_or_else(|| panic!("line {}: unknown base {base}", example.line));
            // The line number leads from a mistake to the place in the document.
            write(&packs.join(format!("doc/{folder}/line-{}.toml", example.line)), format!("extends = \"doc:{base}\"\n{}", example.text));
        }
    }
    // The boat of the document with the parts that its definition names, and a picture of a cone.
    write(&packs.join("my_mod/models/boat/boat.glb"), kazakiri_testing::glb::boat());
    const SIDE: i32 = 64;
    let mut encoder = png::Encoder::new(std::fs::File::create(packs.join("doc/maps/island.png")).unwrap(), SIDE as u32, SIDE as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let away = |i: i32| f64::from((i % SIDE * 2 - SIDE).pow(2) + (i / SIDE * 2 - SIDE).pow(2)).sqrt() / f64::from(SIDE);
    let pixels: Vec<u8> = (0..SIDE * SIDE).map(|i| ((1.0 - away(i)).max(0.0) * 255.0) as u8).collect();
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
}

fn list(problems: &[kazakiri_data::Problem]) -> String {
    problems.iter().map(|p| format!("{p}\n")).collect()
}

#[test]
fn examples_have_no_mistakes() {
    let all = examples();
    assert!(all.len() > 20, "only {} examples were found", all.len());
    let packs = tempfile::tempdir().unwrap();
    unpack(packs.path(), &all);
    let report = kazakiri_check::check(packs.path());
    assert!(report.problems.is_empty(), "{}", list(&report.problems));
}

/// Problems of the packs of the document with a boat that aims the turret of its model, whose definition has been changed.
fn problems_of_boat(change: impl Fn(&str) -> String) -> Vec<String> {
    let packs = tempfile::tempdir().unwrap();
    unpack(packs.path(), &examples());
    let gun = "{ type = \"gun\", mounts = [\"gun\"], range = \"1km\", rate = 9, rounds = 90, speed = \"900m/s\", damage = 1, penetration = 25, spread = \"1deg\", turret = { azimuth = [\"-150deg\", \"150deg\"] } }";
    write(&packs.path().join("doc/units/boat.toml"), format!("extends = \"doc:ship\"\nmodel = \"my_mod:boat\"\ncomponents.gun = {gun}"));
    let path = packs.path().join("my_mod/models/boat/model.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    write(&path, change(&text));
    let root = format!("{}/", packs.path().display());
    kazakiri_check::check(packs.path()).problems.iter().map(|p| p.to_string().replace('\\', "/").replace(&root, "")).collect()
}

#[test]
fn the_turret_of_the_example_points_where_it_shoots() {
    assert_eq!(problems_of_boat(str::to_string), Vec::<String>::new());
    let right = "to = [\"0rad\", \"-1rad\"]";
    let with = |wrong: &str| {
        let found = problems_of_boat(|text| {
            assert_eq!(text.matches(right).count(), 1);
            text.replace(right, wrong)
        });
        let [one] = &found[..] else { panic!("{found:#?}") };
        let (place, message) = one.split_once("animations.turret.to: ").unwrap_or_else(|| panic!("{one}"));
        assert!(place.starts_with("my_mod/models/boat/model.toml:"), "{one}");
        message.to_string()
    };
    assert_eq!(with("to = [\"0rad\", \"1rad\"]"), "when \"gun\" aims 29deg to the right, the part \"turret\" points 29deg to the left; change the signs of both angles in \"to\"");
    assert_eq!(with("from = [-3.14159, 3.14159], to = [\"-180deg\", \"180deg\"]").split("; ").last(), Some("change the signs of both angles in \"to\""));
    assert_eq!(with("to = [\"0deg\", \"-20deg\"]"), "when \"gun\" aims 29deg to the right, the part \"turret\" points 10deg to the right; the angles in \"to\" have to change as much as the radians in \"from\"");
}

#[test]
fn quick_start_has_the_described_effect() {
    let packs = tempfile::tempdir().unwrap();
    unpack(packs.path(), &examples());
    let library = Library::load(packs.path()).unwrap();
    let mission = &library.missions[&"my_mod:long_shot".into()].value;
    let aircraft = &library.units[&mission.units[&mission.player].unit].value;
    let Component::Launcher(launcher) = &aircraft.components["gannet"] else { panic!("not a launcher") };
    let powered = |unit: &kazakiri_data::Id| {
        let Motion::Missile(m) = &library.units[unit].value.motion else { panic!("not a missile") };
        (*m.lifetime, m.stages.iter().map(|s| *s.time).sum::<f64>())
    };
    let (own, standard) = (powered(&launcher.unit), powered(&"std:gannet".into()));
    assert!(own.0 > standard.0 + 30.0 && own.1 > standard.1 + 30.0 && *launcher.range[1] == 60_000.0, "{own:?} instead of {standard:?}");
}

#[test]
fn shown_messages_are_real() {
    let mistakes = [("gannet_long", "lifetime = ", "lifetme = "), ("interceptor", "my_mod:gannet_long", "my_mod:ganet_long"), ("interceptor", "\"5km\", \"60km\"", "\"60km\", \"5km\""), ("patch_gannet", "description = ", "health = \"much\"\ndescription = ")];
    for (name, right, wrong) in mistakes {
        let packs = tempfile::tempdir().unwrap();
        unpack(packs.path(), &examples());
        let path = packs.path().join(format!("my_mod/units/{name}.toml"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(right));
        write(&path, text.replace(right, wrong));
        let report = kazakiri_check::check(packs.path());
        let root = packs.path().display().to_string();
        let shown = report.problems.iter().map(|p| p.to_string().replace(&root, "packs").replace('\\', "/")).find(|p| p.starts_with(&format!("packs/my_mod/units/{name}.toml:")));
        let shown = shown.unwrap_or_else(|| panic!("{name}: {}", list(&report.problems)));
        assert!(document().lines().any(|l| l == shown), "docs/modding.md does not show: {shown}");
    }
}

/// Rows of the table after a mark, without the headings.
fn table(document: &str, mark: &str) -> Option<Vec<Vec<String>>> {
    let (_, rest) = document.split_once(&format!("<!-- {mark} -->\n"))?;
    let rows = rest.lines().take_while(|l| l.starts_with('|')).skip(2);
    Some(rows.map(|l| l.trim_matches('|').split(" | ").map(|c| c.trim().to_string()).collect()).collect())
}

#[test]
fn values_of_the_standard_pack_are_real() {
    let library = Library::load(&root().join("packs")).unwrap();
    let rows = |mark: &str| table(&document(), mark).unwrap_or_else(|| panic!("there is no table \"{mark}\""));
    let unit = |row: &[String]| library.units[&row[0].trim_matches('`').into()].value.clone();
    let numbers = |row: &[String]| row.iter().filter_map(|c| c.parse().ok()).collect::<Vec<f64>>();
    let health = rows("examples of health and armor");
    for row in &health {
        let unit = unit(row);
        assert_eq!(numbers(row), [unit.health, unit.armor.front, unit.armor.side], "{row:?}");
    }
    let weapons = rows("examples of damage and penetration");
    for row in &weapons {
        let real = match &unit(row).components[row[1].trim_matches('`')] {
            Component::Gun(g) => [g.damage, g.penetration],
            Component::Warhead(w) => [w.damage, w.penetration],
            _ => panic!("{row:?} is not a weapon"),
        };
        assert_eq!(numbers(row), real, "{row:?}");
    }
    assert!(health.len() > 5 && weapons.len() > 5);
}

#[test]
fn inputs_of_models_are_those_of_the_program() {
    let document = document();
    let (_, rest) = document.split_once("使える入力:\n").unwrap();
    let described: BTreeSet<&str> = rest.lines().skip(3).take_while(|l| l.starts_with('|')).flat_map(|l| l.split('|').nth(1).unwrap().split(", ")).map(|w| w.trim().trim_matches('`')).collect();
    let components: Vec<String> = COMPONENT_INPUTS.iter().chain(&NUMBERED_INPUTS).map(|part| format!("<部品>.{part}")).collect();
    let stage = format!("{SETUP_INPUT}<段階>");
    assert_eq!(described, INPUTS.into_iter().chain(components.iter().map(String::as_str)).chain([stage.as_str()]).collect());
}

#[test]
fn names_for_instruments_are_those_of_the_program() {
    let rows = table(&document(), "conditions of lamps").unwrap();
    let described: BTreeSet<&str> = rows.iter().map(|r| r[0].trim_matches('`')).collect();
    let components: Vec<String> = COMPONENT_CONDITIONS.iter().map(|part| format!("<部品>.{part}")).collect();
    assert_eq!(described, CONDITIONS.into_iter().chain(components.iter().map(String::as_str)).collect());
    let rows = table(&document(), "inputs of instruments").unwrap();
    assert_eq!(rows.iter().map(|r| r[0].trim_matches('`').to_string()).collect::<Vec<_>>(), INSTRUMENT_INPUTS);
    let rows = table(&document(), "units of instruments").unwrap();
    assert_eq!(rows.iter().map(|r| r[0].trim_matches('`').to_string()).collect::<Vec<_>>(), DisplayUnit::names().collect::<Vec<_>>());
    let letters = LETTERS.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
    assert!(document().matches(&format!("`{letters}`")).count() >= 2, "the characters of the instruments are not described");
}

/// Words of a table cell.
fn words(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect()
}

fn properties(form: &Value) -> Vec<&str> {
    form["properties"].as_object().into_iter().flatten().map(|(k, _)| k.as_str()).collect()
}

/// Names of all entries that a form contains directly, also inside of nested tables.
fn all_entries(form: &Value) -> Vec<String> {
    let nested = form["properties"].as_object().into_iter().flatten().flat_map(|(_, v)| all_entries(v));
    properties(form).into_iter().map(str::to_string).chain(nested).collect()
}

/// Numbers that limit a value or the numbers in a list, without zero and one, which the text puts into words.
fn limits(entry: &Value) -> Vec<String> {
    let number = |v: &Value| match v {
        Value::String(text) => Some(text.trim_end_matches(|c: char| !c.is_ascii_digit()).split(|c: char| c.is_ascii_alphabetic()).next()?.to_string()),
        Value::Number(n) => n.as_f64().map(|n| n.to_string()),
        _ => None,
    };
    let keys = ["least", "most", "minimum", "maximum", "exclusiveMinimum", "minItems", "maxItems", "maxProperties"];
    // Points and pairs have a fixed length, and the limits of coordinates in a model are part of the common rules.
    let of = |v: &Value| {
        let fixed = v["minItems"] == v["maxItems"];
        keys.iter().filter(|key| !(fixed && key.ends_with("Items"))).filter_map(|key| number(&v[*key])).collect::<Vec<_>>()
    };
    let inner = if entry["items"]["maximum"] == 1000 { vec![] } else { of(&entry["items"]) };
    of(entry).into_iter().chain(inner).filter(|n| n.trim_start_matches('-').parse::<f64>().is_ok_and(|n| n > 1.0 || (n > 0.0 && n < 1.0))).collect()
}

/// Compares the table of a type with its entries.
fn compare_fields(document: &str, name: &str, form: &Value, tag: Option<&str>, mistakes: &mut Vec<String>) {
    let Some(rows) = table(document, &format!("fields: {name}")) else {
        mistakes.push(format!("there is no table \"fields: {name}\""));
        return;
    };
    let required: Vec<&str> = form["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let described: BTreeMap<&str, bool> = rows.iter().map(|r| (r[0].trim_matches('`'), r[2] == "必須")).collect();
    let existing: BTreeMap<&str, bool> = properties(form).into_iter().filter(|p| Some(*p) != tag).map(|p| (p, required.contains(&p))).collect();
    for (field, needed) in &existing {
        match described.get(field) {
            None => mistakes.push(format!("{name}.{field} is not described")),
            Some(d) if d != needed => mistakes.push(format!("{name}.{field} is {}", if *needed { "required" } else { "optional" })),
            Some(_) => {}
        }
    }
    for row in &rows {
        let field = row[0].trim_matches('`');
        let digits = |c: char| c.is_ascii_digit() || c == '.' || c == '-';
        let told: Vec<&str> = row[3].split(|c: char| !digits(c)).collect();
        mistakes.extend(limits(&form["properties"][field]).into_iter().filter(|limit| !told.contains(&limit.as_str())).map(|limit| format!("{name}.{field} does not tell the limit {limit}")));
    }
    mistakes.extend(described.keys().filter(|f| !existing.contains_key(*f)).map(|f| format!("{name}.{f} does not exist")));
}

/// Compares the table of the forms of a type with those that exist.
fn compare_variants(name: &str, rows: &[Vec<String>], forms: &[&Value], mistakes: &mut Vec<String>) {
    let mut variants: Vec<(String, Vec<String>)> = vec![];
    for form in forms {
        let names = form["enum"].as_array().into_iter().flatten().chain(form.get("const")).filter_map(Value::as_str);
        variants.extend(names.map(|n| (n.to_string(), vec![])));
        let tag = form["properties"].as_object().into_iter().flatten().find_map(|(_, v)| v["const"].as_str());
        if form["type"] == "object" {
            let variant = tag.unwrap_or_else(|| properties(form)[0]);
            // The key of a tag stands in the heading of the table.
            let entries = all_entries(form).into_iter().filter(|e| tag.is_none() || form["properties"][e].get("const").is_none());
            variants.push((variant.to_string(), entries.collect()));
        }
    }
    // The first word of a row, as in `{ time = "30s" }`, names the form.
    let named = |row: &[String]| row[0].split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).find(|w| !w.is_empty()).unwrap_or_default().to_string();
    for (variant, entries) in &variants {
        match rows.iter().find(|r| named(r) == *variant) {
            None => mistakes.push(format!("{name}: {variant} is not described")),
            Some(row) => {
                let text = row.join(" ");
                mistakes.extend(entries.iter().filter(|e| !words(&text).contains(e.as_str())).map(|e| format!("{name}: {variant} does not mention {e}")));
            }
        }
    }
    let unknown = rows.iter().filter(|r| !variants.iter().any(|(v, _)| *v == named(r)));
    mistakes.extend(unknown.map(|r| format!("{name}: {} does not exist", r[0])));
}

#[test]
fn tables_describe_all_types() {
    let document = document();
    let mut mistakes = vec![];
    let mut types: BTreeMap<String, (Value, Value)> = BTreeMap::new();
    let kinds = [
        ("PackInfo", schema::complete::<PackInfo>()),
        ("Unit", schema::complete::<Unit>()),
        ("Model", schema::complete::<Model>()),
        ("Prop", schema::complete::<Prop>()),
        ("Plant", schema::complete::<Plant>()),
        ("Surface", schema::complete::<Surface>()),
        ("Style", schema::complete::<Style>()),
        ("Composition", schema::complete::<Composition>()),
        ("Map", schema::complete::<Map>()),
        ("Mission", schema::complete::<Mission>()),
    ];
    for (name, root) in &kinds {
        types.insert(name.to_string(), (root.clone(), root.clone()));
        for (name, schema) in root["definitions"].as_object().into_iter().flatten() {
            types.insert(name.clone(), (root.clone(), schema.clone()));
        }
    }
    let mut units = 0;
    for (name, (root, schema)) in &types {
        // Texts are part of the common rules, and positions, plain numbers, names and colors have no entries.
        if ["Text", "Id", "Point", "Place", "Number", "Color"].contains(&name.as_str()) {
            continue;
        }
        // A mission replaces entries of the environment of its map under the same names.
        if name == "EnvironmentChange" {
            assert_eq!(properties(schema), properties(&types["Environment"].1));
            continue;
        }
        if let Some(text) = schema["description"].as_str().filter(|_| schema.get("pattern").is_some()) {
            let list = text.split_once("units ").unwrap_or_else(|| panic!("{name} is neither a quantity nor known here")).1.trim_end_matches(", in quotes");
            for unit in list.split(", ") {
                units += 1;
                if !document.contains(&format!("`{unit}`")) {
                    mistakes.push(format!("the unit {unit} is not described"));
                }
            }
            continue;
        }
        let forms = schema::forms(root, schema);
        if let Some(rows) = table(&document, &format!("variants: {name}")) {
            compare_variants(name, &rows, &forms, &mut mistakes);
        } else if forms.len() == 1 && forms[0]["type"] == "object" {
            compare_fields(&document, name, forms[0], None, &mut mistakes);
        } else {
            for form in forms {
                let tag = form["properties"].as_object().into_iter().flatten().find_map(|(k, v)| Some((k.as_str(), v["const"].as_str()?)));
                match tag {
                    Some((key, tag)) => compare_fields(&document, &format!("{name}.{tag}"), form, Some(key), &mut mistakes),
                    // A type of its own has its own table, and short forms are shown in the text.
                    None if root["definitions"].as_object().unwrap().values().any(|d| d == form) => {}
                    None if properties(form).iter().all(|p| document.contains(&format!("`{{ {p} = "))) => {}
                    None => mistakes.push(format!("there is no table \"variants: {name}\"")),
                }
            }
        }
    }
    assert!(types.len() > 30 && units > 15);
    assert!(mistakes.is_empty(), "docs/modding.md:\n{}", mistakes.join("\n"));
}

#[test]
fn signals_and_switches_are_those_of_the_simulation() {
    // A torpedo with one component of every type, named like its type.
    let unit: Unit = toml::from_str(
        r#"
name = "All"
class = "torpedo"
signature = { front = "1m2", side = "1m2", rear = "1m2" }
motion = { type = "torpedo", speed = "9m/s", turning_radius = "9m", run = "1km" }
[components]
radar = { type = "radar", band = "X", range = "1km" }
optic = { type = "optic", role = "seeker", range = "1km" }
sonar = { type = "sonar", range = "1km", ping = "1km" }
wire = { type = "wire", length = "1km", breaks_above = "9m/s" }
jammer = { type = "jammer", band = "X", range = "1km" }
warning = { type = "warning", bands = ["X"] }
datalink = { type = "datalink", net = "n", range = "1km" }
launcher = { type = "launcher", unit = "a:b", count = 1 }
gun = { type = "gun", range = "1km", rate = 1, rounds = 1, speed = "1m/s", damage = 1, spread = "1deg" }
fire_control = { type = "fire_control", weapons = [], engages = [], reaction = "1s" }
warhead = { type = "warhead", damage = 1, radius = "1m", fuse = "1m" }
"#,
    )
    .unwrap();
    let word = |kind: SignalType| match kind {
        SignalType::Target => "目標",
        SignalType::Number => "数",
        SignalType::Flag => "真偽",
        SignalType::Vector => "加速度",
    };
    let document = document();
    for (mark, real) in [("signals", logic::signals(&unit)), ("switches", logic::switches(&unit))] {
        let real: BTreeSet<(String, &str)> = real.into_iter().map(|(name, kind)| (name, word(kind))).collect();
        let rows = table(&document, mark).unwrap();
        let described: BTreeSet<(String, &str)> = rows.iter().map(|r| (r[0].replace(['`', '<', '>'], ""), r[1].as_str())).collect();
        assert_eq!(described, real, "{mark}");
    }
}

/// A small definition for every table with defaults, in which `@` stands for entries of the described type.
const HOSTS: &[(&str, &str, &str)] = &[
    ("PackInfo", "pack", "name = 'x'\nversion = '1'\n@"),
    ("Unit", "unit", "@\nmotion = { type = 'fixed' }"),
    ("Armor", "unit", "armor = { @ }\nmotion = { type = 'fixed' }"),
    ("Motion.vehicle", "unit", "motion = { type = 'vehicle', length = '9m', width = '9m', height = '9m', center = [0, 0, 0], contacts = [], max_speed = '9m/s', reverse_speed = '9m/s', response = '9s', steering = { radius = '9m' }, climb = '9deg', @ }"),
    ("Setup", "unit", "motion = { type = 'fixed' }\nsetup = { stages = {}, needs = [], @ }"),
    ("Component.optic", "component", "type = 'optic', range = '1km', @"),
    ("Component.sonar", "component", "type = 'sonar', range = '1km', @"),
    ("Towed", "component", "type = 'sonar', range = '1km', towed = { speed = ['1kt', '2kt'], @ }"),
    ("Motion.aircraft", "aircraft", "legs = [], @"),
    ("Leg", "aircraft", "legs = [{ at = [0, 0, 0], @ }]"),
    ("Motion.ship", "unit", "motion = { type = 'ship', length = '9m', beam = '9m', draft = '9m', center = [0, 0, 0], max_speed = '9m/s', response = '9s', turning_radius = '9m', @ }"),
    ("Beaching", "unit", "motion = { type = 'ship', length = '9m', beam = '9m', draft = '9m', center = [0, 0, 0], max_speed = '9m/s', response = '9s', turning_radius = '9m', beaching = { foot = '1m', draft = '1m', @ } }"),
    ("Cushion", "unit", "motion = { type = 'ship', length = '9m', beam = '9m', draft = '9m', center = [0, 0, 0], max_speed = '9m/s', response = '9s', turning_radius = '9m', cushion = { climb = '1deg', step = '1m', @ } }"),
    ("Motion.missile", "unit", "motion = { type = 'missile', drag = 1, max_load = 1, lifetime = '9s', @ }"),
    ("Motion.torpedo", "unit", "motion = { type = 'torpedo', speed = '9m/s', turning_radius = '9m', run = '1km', @ }"),
    ("Motion.buoy", "unit", "motion = { type = 'buoy', depth = '9m', @ }"),
    ("Motion.cloud", "unit", "motion = { type = 'cloud', sink = '1m/s', bloom = '1s', lifetime = '1s', @ }"),
    ("Motion.fixed", "unit", "motion = { type = 'fixed', @ }"),
    ("Component.radar", "component","type = 'radar', band = 'X', range = '1km', @"),
    ("Component.jammer", "component", "type = 'jammer', band = 'X', range = '1km', @"),
    ("Component.warning", "component", "type = 'warning', bands = [], @"),
    ("Component.datalink", "component", "type = 'datalink', net = 'n', range = '1km', @"),
    ("Component.launcher", "component", "type = 'launcher', unit = 'a:b', count = 1, @"),
    ("Lob", "component", "type = 'launcher', unit = 'a:b', count = 1, lob = { elevation = '50deg', least = 1, @ }"),
    ("Component.gun", "component", "type = 'gun', range = '1km', rate = 1, rounds = 1, speed = '1m/s', damage = 1, spread = '1deg', @"),
    ("Turret", "component", "type = 'gun', range = '1km', rate = 1, rounds = 1, speed = '1m/s', damage = 1, spread = '1deg', turret = { @ }"),
    ("Component.fire_control", "component", "type = 'fire_control', weapons = [], engages = [], reaction = '1s', @"),
    ("Component.hold", "component", "type = 'hold', mounts = [], length = '1m', opening = ['1m', '1m'], @"),
    ("Component.supply", "component", "type = 'supply', gives = [], @"),
    ("Component.deck", "component", "type = 'deck', mounts = [], height = '1m', outline = [], @"),
    ("DeckLanding", "component", "type = 'deck', mounts = [], height = '1m', outline = [], landing = { from = 'a', length = '9m', width = '9m', aim = '9m', wires = [], wire_length = '9m', @ }"),
    ("Component.warhead", "component", "type = 'warhead', damage = 1, radius = '1m', fuse = '1m', @"),
    ("Model", "model", "file = 'x.glb'\n@"),
    ("Mount", "model", "file = 'x.glb'\nmounts.a = { at = [0, 0, 0], @ }"),
    ("Animation", "model", "file = 'x.glb'\nanimations.a = { parts = [], input = 'gear', to = ['0deg', '1deg'], @ }"),
    ("Instrument.head_up", "model", "file = 'x.glb'\ninstruments.a = { type = 'head_up', at = [0, 0, 0], size = ['1m', '1m'], @ }"),
    ("Instrument.attitude", "model", "file = 'x.glb'\ninstruments.a = { type = 'attitude', at = [0, 0, 0], size = '1m', @ }"),
    ("Instrument.situation", "model", "file = 'x.glb'\ninstruments.a = { type = 'situation', at = [0, 0, 0], size = '1m', @ }"),
    ("Instrument.threats", "model", "file = 'x.glb'\ninstruments.a = { type = 'threats', at = [0, 0, 0], size = '1m', @ }"),
    ("Instrument.gauge", "model", "file = 'x.glb'\ninstruments.a = { type = 'gauge', at = [0, 0, 0], size = '1m', input = 'fuel', range = [0, 1], step = 1, @ }"),
    ("Instrument.digits", "model", "file = 'x.glb'\ninstruments.a = { type = 'digits', at = [0, 0, 0], size = ['1m', '1m'], input = 'fuel', @ }"),
    ("Instrument.lamps", "model", "file = 'x.glb'\ninstruments.a = { type = 'lamps', at = [0, 0, 0], size = ['1m', '1m'], columns = 1, lamps = {}, @ }"),
    ("Lamp", "model", "file = 'x.glb'\ninstruments.a = { type = 'lamps', at = [0, 0, 0], size = ['1m', '1m'], columns = 1, lamps.b = { when = 'gear', text = 'X', @ } }"),
    ("Instrument.screen", "model", "file = 'x.glb'\ninstruments.a = { type = 'screen', at = [0, 0, 0], size = ['1m', '1m'], pages = ['map'], @ }"),
    ("Slide", "model", "file = 'x.glb'\nslides.a = { parts = [], input = 'gear', to = ['0m', '1m'], @ }"),
    ("Prop", "prop", "@"),
    ("Solid", "prop", "solids.a = { size = ['1m', '1m', '1m'], @ }"),
    ("Plant", "plant", "@"),
    ("Surface", "surface", "@"),
    ("Rows", "surface", "rows = { width = '9m', @ }"),
    ("Profile", "surface", "road = { width = '9m', @ }"),
    ("Stripe", "surface", "road = { width = '9m', marks.a = { width = '1m', color = '#000000', @ } }"),
    ("Scatter", "surface", "scatter.a = { prop = 'a:b', density = 1, @ }"),
    ("Plots", "surface", "plots = { size = ['99m', '99m'], fields.a = { surface = 'a:b' }, @ }"),
    ("Field", "surface", "plots = { size = ['99m', '99m'], fields.a = { surface = 'a:b', @ } }"),
    ("Style", "style", "houses.a = { prop = 'a:b' }\n@"),
    ("House", "style", "houses.a = { prop = 'a:b', @ }"),
    ("Furniture", "style", "houses.a = { prop = 'a:b' }\nfurniture.a = { spacing = '9m', @ }"),
    ("Piece", "composition", "props.a = { prop = 'a:b', at = [0, 0], @ }"),
    ("Road", "map", "roads.a = { surface = 'a:b', through = [[0, 0], [9, 9]], @ }"),
    ("Beside", "map", "roads.a = { surface = 'a:b', through = [[0, 0], [9, 9]], beside.b = { spacing = '9m', @ } }"),
    ("Area", "map", "areas.a = { cover = 'a:b', at = [0, 0], radius = '9m', @ }"),
    ("Group", "map", "groups.a = { composition = 'a:b', at = [0, 0], @ }"),
    ("Map", "map", "@"),
    ("Layer.island", "map", "layers.a = { type = 'island', at = [0, 0], radius = '1km', peak = '1m', @ }"),
    ("Ground", "map", "ground = { @ }"),
    ("Airfield", "map", "airfields.a = { name = 'x', at = [0, 0], heading = '0deg', elevation = '1m', @ }"),
    ("Object", "map", "objects.a = { unit = 'a:b', at = [0, 0], @ }"),
    ("Environment", "map", "environment = { @ }"),
    ("Mission", "mission", "@"),
    ("Side", "mission", "sides.a = { name = 'x', color = '#000000', @ }"),
    ("Placement", "mission", "units.a = { unit = 'a:b', side = 'a', start = { runway = 'r' }, @ }"),
    ("StartPoint", "mission", "units.a = { unit = 'a:b', side = 'a', start = { at = [0, 0], @ } }"),
    ("Orders", "mission", "units.a = { unit = 'a:b', side = 'a', start = { runway = 'r' }, orders = { @ } }"),
    ("Beach", "mission", "units.a = { unit = 'a:b', side = 'a', start = { runway = 'r' }, orders = { beach = { at = [0, 0], heading = '0deg', @ } } }"),
    ("Route", "mission", "routes.a = { points = [], speed = '1m/s', @ }"),
    ("Minefield", "mission", "fields.a = { unit = 'a:b', side = 'a', at = [0, 0], radius = '1km', count = 1, @ }"),
    ("Objective", "mission", "objectives.a = { text = 'x', @ }"),
    ("Trigger", "mission", "triggers.a = { when = 'start', do = [], @ }"),
];

/// Everything in a small definition of a kind after loading, as text.
fn loaded(kind: &str, text: &str) -> String {
    fn read<T: serde::de::DeserializeOwned + std::fmt::Debug>(text: &str) -> String {
        format!("{:?}", toml::from_str::<T>(text).unwrap_or_else(|e| panic!("{e}\n{text}")))
    }
    let text = text.replace(", @", "").replace('@', "");
    let unit = "name = 'x'\nclass = 'ship'\nsignature = { front = '1m2', side = '1m2', rear = '1m2' }";
    match kind {
        "pack" => read::<PackInfo>(&text),
        "unit" => read::<Unit>(&format!("{unit}\n{text}")),
        "aircraft" => {
            let motion = "type = 'aircraft', center = [0, 0, 0], length = '9m', mass = { empty = '1t', fuel = '1t' }, wing = { area = '9m2', span = '9m', stall = '9deg' }, engine = { dry = '1N', reheat = '1N', dry_flow = '1kg/s', reheat_flow = '1kg/s', spool = '1s' }, performance = { dry_speed = '1mach', sea_speed = '1mach', high_speed = '1mach', altitude = '1km', landing_speed = '1mach', roll_rate = '1deg/s', max_load = 1, min_load = 0 }, hull = []";
            read::<Unit>(&format!("{unit}\nmotion = {{ {motion}, {text} }}"))
        }
        "component" => read::<Unit>(&format!("{unit}\nmotion = {{ type = 'fixed' }}\ncomponents.a = {{ {text} }}")),
        "model" => read::<Model>(&text),
        "prop" => read::<Prop>(&format!("name = 'x'\nmodel = 'a:b'\n{text}")),
        "plant" => read::<Plant>(&format!("name = 'x'\nform = 'ball'\nheight = ['1m', '2m']\nwidth = 1\nleaves = ['#000000', '#000000']\n{text}")),
        "surface" => read::<Surface>(&format!("name = 'x'\ncolors = ['#000000']\n{text}")),
        "style" => read::<Style>(&format!("name = 'x'\nstreet = 'a:b'\nground = 'a:b'\ngap = ['9m', '9m']\nsetback = ['1m', '2m']\nback = ['9m', '9m']\n{text}")),
        "composition" => read::<Composition>(&format!("name = 'x'\n{text}")),
        "map" => read::<Map>(&format!("name = 'x'\nsize = '1km'\n{text}")),
        "mission" => {
            let sides = if text.contains("sides.") { "" } else { "sides = {}" };
            let units = if text.contains("units.") { "" } else { "units = {}" };
            read::<Mission>(&format!("name = 'x'\nmap = 'a:b'\nplayer = 'a'\n{sides}\n{units}\n{text}"))
        }
        _ => panic!("unknown kind {kind}"),
    }
}

/// Whether two texts agree, except for rounding in their numbers.
fn agree(a: &str, b: &str) -> bool {
    let parts = |text: &str| text.split([' ', ',', '(', ')', '[', ']', '{', '}']).map(str::to_string).collect::<Vec<_>>();
    let (a, b) = (parts(a), parts(b));
    let equal = |(x, y): (&String, &String)| x == y || matches!((x.parse::<f64>(), y.parse::<f64>()), (Ok(x), Ok(y)) if (x - y).abs() <= 1e-9 * x.abs().max(1.0));
    a.len() == b.len() && a.iter().zip(&b).all(equal)
}

#[test]
fn defaults_are_those_of_the_program() {
    let document = document();
    let (mut checked, mut mistakes) = (0, vec![]);
    let types = document.lines().filter_map(|l| l.strip_prefix("<!-- fields: ")?.strip_suffix(" -->"));
    for name in types {
        for row in table(&document, &format!("fields: {name}")).unwrap() {
            // Words such as "none" or "see below" stand for defaults that are not a value.
            let Some(default) = row[2].strip_prefix('`').and_then(|d| d.strip_suffix('`')) else { continue };
            let Some((_, kind, host)) = HOSTS.iter().find(|h| h.0 == name) else {
                mistakes.push(format!("{name} has defaults, but no small definition in this test"));
                continue;
            };
            let field = row[0].trim_matches('`');
            let written = loaded(kind, &host.replace('@', &format!("{field} = {default}")));
            if !agree(&loaded(kind, host), &written) {
                mistakes.push(format!("{name}.{field}: the default is not {default}"));
            }
            checked += 1;
        }
    }
    assert!(checked > 50, "only {checked} defaults were found");
    assert!(mistakes.is_empty(), "docs/modding.md:\n{}", mistakes.join("\n"));
}
