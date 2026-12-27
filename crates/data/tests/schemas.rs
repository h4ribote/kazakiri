//! The JSON schemas for editors: up to date, in use, and in agreement with the loader.

use jsonschema::Validator;
use kazakiri_data::schema;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn validator(kind: &str) -> Validator {
    let (_, schema) = schema::files().into_iter().find(|(k, _)| *k == kind).unwrap();
    jsonschema::validator_for(&schema).unwrap()
}

fn mistakes(validator: &Validator, text: &str) -> Vec<String> {
    let content: Value = serde_json::to_value(text.parse::<toml::Table>().unwrap()).unwrap();
    validator.iter_errors(&content).map(|e| format!("{}: {e}", e.instance_path())).collect()
}

/// All TOML files below a folder.
fn definitions(folder: &Path) -> Vec<PathBuf> {
    let mut found = vec![];
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(definitions(&path));
        } else if path.extension().is_some_and(|e| e == "toml") {
            found.push(path);
        }
    }
    found.sort();
    found
}

#[test]
fn stored_schemas_are_up_to_date() {
    for (kind, schema) in schema::files() {
        let path = root().join(format!("schemas/{kind}.json"));
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_default();
        assert!(stored == schema, "schemas/{kind}.json is out of date; run: cargo run -p kazakiri-check -- --schemas schemas");
    }
}

#[test]
fn schemas_accept_all_definitions() {
    let packs = root().join("packs");
    let files = definitions(&packs);
    assert!(files.len() > 5);
    for path in files {
        let place = path.strip_prefix(&packs).unwrap().components().nth(1).unwrap().as_os_str().to_str().unwrap().to_string();
        let kind = if place == "pack.toml" { "pack" } else { place.trim_end_matches('s') };
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(mistakes(&validator(kind), &text), Vec::<String>::new(), "{}", path.display());
        // The first line tells editors where the schema is.
        if let Some(schema) = text.lines().next().and_then(|l| l.strip_prefix("#:schema ")) {
            let schema = path.parent().unwrap().join(schema).canonicalize().unwrap_or_else(|e| panic!("{}: {schema}: {e}", path.display()));
            assert_eq!(schema.file_name().unwrap(), format!("{kind}.json").as_str(), "{}", path.display());
        }
    }
}

const HOUSE: &str = "name = \"House\"\nclass = \"structure\"\nsignature = { front = \"9m2\", side = \"9m2\", rear = \"9m2\" }\nmotion = { type = \"fixed\" }\n";

#[test]
fn whole_definitions_must_be_complete() {
    let unit = validator("unit");
    assert_eq!(mistakes(&unit, HOUSE), Vec::<String>::new());
    assert!(!mistakes(&unit, &HOUSE.replace("class = \"structure\"", "")).is_empty());
    assert!(!mistakes(&unit, &format!("{HOUSE}components.a = {{ type = \"radar\", band = \"x\" }}")).is_empty());
    assert!(!mistakes(&unit, &format!("{HOUSE}components.a = {{ remove = true }}")).is_empty());
    assert_eq!(mistakes(&unit, &format!("abstract = false\n{HOUSE}")), Vec::<String>::new());
}

#[test]
fn changes_may_leave_things_out() {
    let changes = "health = 3\nlogic.steer = { law = { pro_nav = 3 } }\nsignature.front = \"1m2\"\n[motion]\nmax_load = 20\n[components]\nseeker = { range = \"3km\" }\nwarhead = { remove = true }\nnose = { type = \"radar\", minimum_speed = { remove = true } }";
    let unit = validator("unit");
    for start in ["extends = \"std:gannet\"", "patch = \"std:gannet\"", "abstract = true"] {
        assert_eq!(mistakes(&unit, &format!("{start}\n{changes}")), Vec::<String>::new(), "{start}");
    }
    let mission = "extends = \"std:strike\"\n[units.hero]\nstart = { heading = \"3deg\" }\n[triggers.end]\nwhen = { inside = { zone = \"x\" } }";
    assert_eq!(mistakes(&validator("mission"), mission), Vec::<String>::new());
}

#[test]
fn mistakes_in_changes_are_found() {
    let unit = validator("unit");
    for wrong in ["healt = 3", "health = \"3\"", "motion.max_lod = 3", "components.seeker.range = \"3\"", "components.seeker.type = \"rader\"", "logic.steer.block = \"fly\"", "class = { remove = false }", "components.\"My Radar\" = { on = true }"] {
        assert!(!mistakes(&unit, &format!("extends = \"std:gannet\"\n{wrong}")).is_empty(), "{wrong}");
    }
    assert!(!mistakes(&unit, "extends = \"gannet\"").is_empty());
}

#[test]
fn ranges_of_numbers_and_signs_are_part_of_the_schemas() {
    let cases = [
        ("unit", "health", ["0", "-5"], "0.5"),
        ("unit", "components.warhead.damage", ["-1", "-0.1"], "0"),
        ("unit", "components.rack.count", ["-1", "5001"], "5000"),
        ("unit", "logic.steer.law.pro_nav", ["0", "-3"], "3"),
        ("unit", "motion.drag", ["-0.1", "2"], "0"),
        ("unit", "motion.lifetime", ["\"-3s\"", "3"], "\"+3s\""),
        ("unit", "signature.front", ["\"-3m2\"", "\"3m\""], "\"0m2\""),
        ("unit", "motion.engine.dry", ["\"-3kN\"", "\"3t\""], "\"3kN\""),
        ("unit", "motion.hull", ["[]", "[[1]]"], "[[1, 2, 3]]"),
        ("map", "environment.clouds", ["-0.1", "1.1"], "1"),
        ("map", "areas.wood.density", ["-1", "11"], "10"),
        ("map", "wild.open.oaks.density", ["-1", "20001"], "20000"),
        ("map", "roads.main.through", ["[[0, 0]]", "[1, 2]"], "[[0, 0], \"farm\"]"),
        ("map", "places.farm", ["\"farm\"", "{ at = [0] }"], "{ at = [0, 0], name = \"Farm\" }"),
        ("prop", "solids.wall.size", ["[1, 1, 1]", "[\"1m\", \"1m\"]"], "[\"1m\", \"2m\", \"3m\"]"),
        ("prop", "vehicles", ["\"flies\"", "3"], "\"falls\""),
        ("plant", "opacity", ["-0.1", "1.1"], "1"),
        ("surface", "road.steepest", ["\"3m\"", "3"], "\"30deg\""),
        ("surface", "colors", ["[]", "[\"red\"]"], "[\"#ff0000\"]"),
        ("style", "houses.farm.within", ["[0, 1.1]", "[0]"], "[0, 1]"),
        ("composition", "props.house.scale", ["0.05", "11"], "0.1"),
        ("map", "layers.isle.height", ["3", "\"3s\""], "\"-3m\""),
        ("unit", "components.gun.rate", ["0", "501"], "500"),
        ("unit", "components.gun.rounds", ["-1", "100001"], "100000"),
        ("unit", "motion.center", ["[0, 1001, 0]", "[0, 0]"], "[0, 1000, -1000]"),
        ("composition", "props.house.at", ["[5001, 0]", "[0, -5001]"], "[5000, \"-5km\"]"),
        ("mission", "units.hero.start.speed", ["\"-3kt\"", "\"3m\""], "\"3kt\""),
        ("mission", "environment.clouds", ["-0.1", "1.1"], "0"),
    ];
    for (kind, item, wrong, right) in cases {
        let found = |value: &str| mistakes(&validator(kind), &format!("extends = \"a:b\"\n{item} = {value}"));
        assert_eq!(found(right), Vec::<String>::new(), "{item} = {right}");
        for wrong in wrong {
            assert!(!found(wrong).is_empty(), "{item} = {wrong}");
        }
    }
}

#[test]
fn ranges_of_quantities_are_described() {
    let schemas = schema::files().into_iter().map(|(_, s)| s.to_string()).collect::<String>();
    for text in ["Flight time after which the missile destroys itself. Must be above 0s and at most 60min.", "Must be between -90deg and 90deg. The second value must be above the first.", "Must be between 100m and 100km."] {
        assert!(schemas.contains(text), "{text}");
    }
    // Editors do not know the words of the loader.
    assert!(!["\"above\":\"", "\"least\":\"", "\"most\":\"", "\"rising\":\""].iter().any(|word| schemas.contains(word)));
}
