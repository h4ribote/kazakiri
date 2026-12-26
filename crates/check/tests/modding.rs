//! Keeps `docs/modding.md` true: its examples load, and its tables name exactly the entries that exist.
//!
//! Every TOML block says what it is behind the language: `file=<path in packs>` for a whole file, or `in=<kind of unit, or map>` for a part of a definition, optionally with `only=load` if it cannot be tried out without further files.
//! A comment `<!-- fields: Type -->` or `<!-- variants: Type -->` stands before the table that describes a type; `Type.tag` is one form of a type.

use kazakiri_data::pack::PackInfo;
use kazakiri_data::{Library, Map, Mission, Model, Unit, schema};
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
    only_load: bool,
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
            let marks: Vec<&str> = marks.split_whitespace().collect();
            let place = marks.first().unwrap_or_else(|| panic!("line {}: the example does not say what it is", i + 1)).to_string();
            found.push(Example { line: i + 1, place, only_load: marks.contains(&"only=load"), text: String::new() });
            open = true;
        }
    }
    found
}

/// Definitions that parts of definitions in the document complete.
const BASES: [(&str, &str, &str); 4] = [
    ("aircraft", "units", "extends = \"std:interceptor\""),
    (
        "missile",
        "units",
        r#"
name = "Missile"
class = "missile"
signature = { front = "0.1m2", side = "0.2m2", rear = "0.1m2" }
motion = { type = "missile", stages = [], drag = 0.001, max_load = 10, lifetime = "60s" }
components.seeker = { type = "radar", band = "x", range = "9km" }
components.warhead = { type = "warhead", damage = 100, radius = "20m", fuse = "8m" }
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
    // The boat of the document with the parts that its definition names, and an empty picture.
    let json = br#"{"nodes":[{"name":"crew"},{"name":"turret"},{"name":"rudder"}]} "#;
    let mut boat = b"glTF".to_vec();
    for number in [2, json.len() as u32 + 20, json.len() as u32] {
        boat.extend(number.to_le_bytes());
    }
    boat.extend(b"JSON");
    boat.extend(json);
    write(&packs.join("my_mod/models/boat/boat.glb"), boat);
    write(&packs.join("doc/maps/island.png"), "");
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
    let (library, mut problems) = Library::read(packs.path());
    problems.extend(library.check());
    assert!(problems.is_empty(), "{}", list(&problems));

    let playable: Vec<Example> = all.into_iter().filter(|e| !e.only_load).collect();
    let packs = tempfile::tempdir().unwrap();
    unpack(packs.path(), &playable);
    let report = kazakiri_check::check(packs.path());
    assert!(report.problems.is_empty(), "{}", list(&report.problems));
}

#[test]
fn quick_start_has_the_described_effect() {
    let packs = tempfile::tempdir().unwrap();
    unpack(packs.path(), &examples());
    let library = Library::load(packs.path()).unwrap();
    let mission = &library.missions[&"my_mod:long_shot".into()].value;
    let aircraft = &library.units[&mission.units[&mission.player].unit].value;
    let kazakiri_data::unit::Component::Launcher(launcher) = &aircraft.components["gannet"] else { panic!("not a launcher") };
    let kazakiri_data::unit::Motion::Missile(missile) = &library.units[&launcher.unit].value.motion else { panic!("not a missile") };
    assert_eq!((launcher.count, *missile.lifetime), (2, 400.0));
}

#[test]
fn shown_messages_are_real() {
    let mistakes = [("gannet_long", "lifetime = ", "lifetme = "), ("interceptor", "my_mod:gannet_long", "my_mod:ganet_long"), ("patch_gannet", "description = ", "health = \"much\"\ndescription = ")];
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
    let kinds = [("PackInfo", schema::complete::<PackInfo>()), ("Unit", schema::complete::<Unit>()), ("Model", schema::complete::<Model>()), ("Map", schema::complete::<Map>()), ("Mission", schema::complete::<Mission>())];
    for (name, root) in &kinds {
        types.insert(name.to_string(), (root.clone(), root.clone()));
        for (name, schema) in root["definitions"].as_object().into_iter().flatten() {
            types.insert(name.clone(), (root.clone(), schema.clone()));
        }
    }
    let mut units = 0;
    for (name, (root, schema)) in &types {
        // Texts are part of the common rules, and positions, plain numbers and names have no entries.
        if ["Text", "Id", "Point", "Number"].contains(&name.as_str()) {
            continue;
        }
        if let Some(text) = schema["description"].as_str().filter(|_| schema.get("pattern").is_some()) {
            let list = text.split_once("units ").unwrap().1.trim_end_matches(", in quotes");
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
