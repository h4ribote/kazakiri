//! Reads definitions and turns variants into complete models.

use crate::spec::{Model, Palette, Part, Shared};
use anyhow::{Context, Result, bail};
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn parse<T: DeserializeOwned>(text: &str) -> Result<T> {
    use ron::extensions::Extensions;
    let options = ron::Options::default().with_default_extension(Extensions::IMPLICIT_SOME | Extensions::UNWRAP_VARIANT_NEWTYPES);
    Ok(options.from_str(text)?)
}

/// Reads a definition with everything that it extends.
///
/// An extended definition lies in the same folder or, as in `art/`, in a folder of its own next to it; a shared file lies in the same folder or in the one above.
pub fn load(path: &Path) -> Result<Model> {
    let mut model = load_after(path, &[])?;
    let mut wanted = vec![];
    model.prefabs.values().chain([&model.parts]).for_each(|parts| list_placed(parts, &mut wanted));
    for (name, palette) in wanted {
        let mut placed = load(&find(path, [&format!("{name}.ron"), &format!("../{name}/{name}.ron")])?)?;
        placed.palette.extend(palette.clone());
        model.models.insert(crate::spec::placed(&name, &palette), placed);
    }
    Ok(model)
}

/// Collects the definitions that parts place, with their colors.
fn list_placed(parts: &[Part], out: &mut Vec<(String, Palette)>) {
    for part in parts {
        match part {
            Part::Group { parts, .. } => list_placed(parts, out),
            Part::Model { model, palette, .. } => out.push((model.clone(), palette.clone())),
            _ => {}
        }
    }
}

/// Reads a definition that is extended by the given files.
fn load_after(path: &Path, users: &[&Path]) -> Result<Model> {
    let model: Model = read(path)?;
    let include = model.include.clone();
    let mut out = complete(path, model, users)?;
    for name in &include {
        let file = format!("{name}.ron");
        add(&mut out, read(&find(path, [&file, &format!("../{file}")])?)?);
    }
    Ok(out)
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let read = || -> Result<T> { parse(&std::fs::read_to_string(path)?) };
    read().with_context(|| path.display().to_string())
}

/// First of two places relative to the folder of a definition that holds a file.
fn find(path: &Path, places: [&str; 2]) -> Result<PathBuf> {
    let places = places.map(|p| path.parent().unwrap_or(Path::new("")).join(p));
    let found = places.iter().find(|p| p.is_file()).with_context(|| format!("{}: found neither {} nor {}", path.display(), places[0].display(), places[1].display()))?;
    Ok(found.clone())
}

/// Gives a definition all shared entries whose names it does not use itself.
fn add(model: &mut Model, shared: Shared) {
    fn fill<T>(own: &mut BTreeMap<String, T>, shared: BTreeMap<String, T>) {
        shared.into_iter().for_each(|(name, value)| {
            own.entry(name).or_insert(value);
        });
    }
    fill(&mut model.palette, shared.palette);
    fill(&mut model.alpha, shared.alpha);
    fill(&mut model.prefabs, shared.prefabs);
    fill(&mut model.buildings, shared.buildings);
    fill(&mut model.openings, shared.openings);
}

/// Joins a definition with the one that it extends.
fn complete(path: &Path, model: Model, users: &[&Path]) -> Result<Model> {
    let Some(name) = &model.extends else {
        if !model.without.is_empty() {
            bail!("{}: `without` needs a definition that is extended", path.display());
        }
        if model.parts.is_empty() {
            bail!("{}: a definition that extends no other one needs parts", path.display());
        }
        return Ok(model);
    };
    let base = find(path, [&format!("{name}.ron"), &format!("../{name}/{name}.ron")])?;
    let users = [users, &[path]].concat();
    if users.iter().any(|u| u.file_name() == base.file_name()) {
        bail!("{}: extends itself", path.display());
    }
    let base = load_after(&base, &users)?;
    vary(base, model).with_context(|| path.display().to_string())
}

/// Applies a variant to the definition that it extends.
fn vary(base: Model, variant: Model) -> Result<Model> {
    let mut out = Model { name: variant.name, ..base };
    for name in &variant.without {
        let lists = out.prefabs.values_mut().chain([&mut out.parts]).chain(&mut out.far);
        if lists.map(|parts| leave_out(parts, name)).sum::<usize>() == 0 {
            bail!("`without` names \"{name}\", which the extended definition does not contain");
        }
    }
    out.palette.extend(variant.palette);
    out.alpha.extend(variant.alpha);
    out.prefabs.extend(variant.prefabs);
    out.buildings.extend(variant.buildings);
    out.openings.extend(variant.openings);
    out.parts.extend(variant.parts);
    if !variant.far.is_empty() {
        out.far = variant.far;
    }
    if !variant.open.is_empty() {
        out.open = variant.open;
    }
    out.grounded |= variant.grounded;
    out.paints = variant.paints.or(out.paints);
    out.views.retain(|v| variant.views.iter().all(|w| w.name != v.name));
    out.views.extend(variant.views);
    Ok(out)
}

/// Removes all parts with a name, also from groups, and returns their number.
fn leave_out(parts: &mut Vec<Part>, name: &str) -> usize {
    let before = parts.len();
    parts.retain(|p| !p.is_called(name));
    let mut count = before - parts.len();
    for part in parts {
        if let Part::Group { parts, .. } = part {
            count += leave_out(parts, name);
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"(
        name: "base", palette: {"a": (1, 2, 3), "b": (4, 5, 6)},
        prefabs: {"extra": [], "lamp": [Block(name: "glass", color: "a", at: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0)), Block(name: "foot", color: "a", at: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0))]},
        parts: [
            Group(name: "arm", parts: [Group(use: "lamp"), Block(name: "bolt", color: "a", at: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0))]),
            Block(name: "bolt", color: "a", at: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0)),
            Group(use: "extra"),
        ],
        paints: [(color: "a", axis: X, disc: (0.0, 0.0, 1.0, 8)), (color: "b", axis: X, disc: (0.0, 0.0, 1.0, 8))],
        views: [(name: "near", eye: (1.0, 0.0, 0.0), at: (0.0, 0.0, 0.0)), (name: "far", eye: (9.0, 0.0, 0.0), at: (0.0, 0.0, 0.0))],
    )"#;

    fn varied(changes: &str) -> Result<Model> {
        vary(parse(BASE)?, parse(&format!("(name: \"variant\", extends: \"base\", {changes})"))?)
    }

    /// Names of all parts, with the contents of groups in brackets.
    fn names(parts: &[Part]) -> String {
        let name = |p: &Part| match p {
            Part::Group { name, prefab, parts, .. } => format!("{name}{}[{}]", prefab.clone().unwrap_or_default(), names(parts)),
            Part::Block { name, .. } => name.clone(),
            _ => unreachable!(),
        };
        parts.iter().map(name).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_variant_keeps_what_it_does_not_change() {
        let m = varied("").unwrap();
        assert_eq!((m.name.as_str(), names(&m.parts).as_str()), ("variant", "arm[lamp[] bolt] bolt extra[]"));
        assert_eq!((m.palette["a"], m.paints.unwrap().len(), m.views.len()), ((1, 2, 3), 2, 2));
    }

    #[test]
    fn a_variant_replaces_and_adds_entries() {
        let m = varied(
            r#"palette: {"b": (7, 8, 9), "c": (0, 0, 0)}, prefabs: {"extra": [Block(name: "box", color: "c", at: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0))]},
            parts: [Block(name: "new", color: "c", at: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0))], paints: [], views: [(name: "near", eye: (2.0, 0.0, 0.0), at: (0.0, 0.0, 0.0))]"#,
        )
        .unwrap();
        assert_eq!((m.palette["a"], m.palette["b"], m.palette["c"]), ((1, 2, 3), (7, 8, 9), (0, 0, 0)));
        assert_eq!((names(&m.prefabs["extra"]).as_str(), names(&m.parts).as_str()), ("box", "arm[lamp[] bolt] bolt extra[] new"));
        assert_eq!(m.paints.unwrap().len(), 0);
        assert_eq!(m.views.iter().map(|v| (v.name.as_str(), v.eye.0)).collect::<Vec<_>>(), [("far", 9.0), ("near", 2.0)]);
    }

    #[test]
    fn a_variant_leaves_parts_out_everywhere() {
        let m = varied("without: [\"bolt\", \"glass\"]").unwrap();
        assert_eq!((names(&m.parts).as_str(), names(&m.prefabs["lamp"]).as_str()), ("arm[lamp[]] extra[]", "foot"));
        assert_eq!(names(&varied("without: [\"lamp\"]").unwrap().parts), "arm[bolt] bolt extra[]");
        assert!(varied("without: [\"wheel\"]").err().unwrap().to_string().contains("\"wheel\""));
    }

    #[test]
    fn a_variant_replaces_the_far_parts_only_when_it_has_some() {
        let block = |name: &str| format!("[Block(name: \"{name}\", color: \"near\", at: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0))]");
        let base = || parse::<Model>(&BASE.replace("paints:", &format!("grounded: true, far: [{}, {}], paints:", block("one"), block("two")))).unwrap();
        let far = |changes: &str| vary(base(), parse(&format!("(name: \"variant\", extends: \"base\", {changes})")).unwrap()).map(|m| (m.grounded, m.far.iter().map(|l| names(l)).collect::<Vec<_>>())).unwrap();
        assert_eq!(far(""), (true, vec!["one".into(), "two".into()]));
        assert_eq!(far(&format!("far: [{}, []]", block("new"))), (true, vec!["new".into(), "".into()]));
        assert_eq!(far("without: [\"two\"]"), (true, vec!["one".into(), "".into()]));
    }

    #[test]
    fn shared_entries_fill_gaps() {
        let root = std::env::temp_dir().join(format!("modelgen-share-{}", std::process::id()));
        std::fs::create_dir_all(root.join("house")).unwrap();
        let write = |path: &str, text: &str| std::fs::write(root.join(path), text).unwrap();
        write("common.ron", "(palette: {\"a\": (9, 9, 9), \"z\": (8, 8, 8)}, prefabs: {\"extra\": [Group(name: \"shared\")], \"door\": [Group(name: \"shared\")]})");
        write("house/house.ron", &BASE.replace("palette:", "include: [\"common\"], palette:"));
        write("house/variant.ron", "(name: \"variant\", extends: \"house\", include: [\"common\"], palette: {\"z\": (1, 1, 1)})");
        write("house/wrong.ron", &BASE.replace("palette:", "include: [\"missing\"], palette:"));
        let (house, variant, wrong) = (load(&root.join("house/house.ron")), load(&root.join("house/variant.ron")), load(&root.join("house/wrong.ron")));
        std::fs::remove_dir_all(&root).unwrap();
        for (model, z) in [(house.unwrap(), 8), (variant.unwrap(), 1)] {
            assert_eq!((model.palette["a"].0, model.palette["z"].0), (1, z));
            assert_eq!((names(&model.prefabs["extra"]), names(&model.prefabs["door"])), (String::new(), "shared[]".into()));
        }
        assert!(wrong.err().unwrap().to_string().contains("missing.ron"));
    }

    #[test]
    fn placed_models_are_loaded_with_their_colors() {
        let root = std::env::temp_dir().join(format!("modelgen-place-{}", std::process::id()));
        std::fs::create_dir_all(root.join("base")).unwrap();
        std::fs::create_dir_all(root.join("scene")).unwrap();
        std::fs::write(root.join("base/base.ron"), BASE).unwrap();
        let part = |more: &str| format!("Model(model: \"base\", at: (10.0, 0.0, 0.0){more})");
        let text = format!("(name: \"scene\", parts: [{}, Group(parts: [{}])])", part(""), part(", palette: {\"a\": (7, 7, 7)}"));
        std::fs::write(root.join("scene/scene.ron"), text).unwrap();
        let scene = load(&root.join("scene/scene.ron"));
        std::fs::remove_dir_all(&root).unwrap();
        let mut reds: Vec<u8> = scene.unwrap().models.values().map(|m| m.palette["a"].0).collect();
        reds.sort();
        assert_eq!(reds, [1, 7]);
    }

    #[test]
    fn definitions_are_found_in_both_places() {
        let root = std::env::temp_dir().join(format!("modelgen-load-{}", std::process::id()));
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        write("base/base.ron", BASE);
        write("mid/mid.ron", "(name: \"mid\", extends: \"base\", without: [\"arm\"])");
        let beside = load(&write("top/top.ron", "(name: \"top\", extends: \"mid\", palette: {\"a\": (0, 0, 0)})")).map(|m| (m.name.clone(), names(&m.parts), m.palette["a"]));
        write("flat/base.ron", BASE);
        let same = load(&write("flat/low.ron", "(name: \"low\", extends: \"base\")")).map(|m| m.parts.len());
        let lost = load(&write("flat/lost.ron", "(name: \"lost\", extends: \"nothing\")")).err().map(|e| e.to_string());
        write("flat/a.ron", "(name: \"a\", extends: \"b\")");
        let circle = load(&write("flat/b.ron", "(name: \"b\", extends: \"a\")")).err().map(|e| format!("{e:#}"));
        let empty = load(&write("flat/empty.ron", "(name: \"empty\")")).err().map(|e| e.to_string());
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(beside.unwrap(), ("top".into(), "bolt extra[]".into(), (0, 0, 0)));
        assert_eq!(same.unwrap(), 3);
        assert!(lost.unwrap().contains("nothing.ron"));
        assert!(circle.unwrap().contains("extends itself"));
        assert!(empty.unwrap().contains("needs parts"));
    }
}
