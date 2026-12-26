//! Reads definitions and turns variants into complete models.

use crate::spec::{Model, Part};
use anyhow::{Context, Result, bail};
use std::path::Path;

pub fn parse(text: &str) -> Result<Model> {
    let options = ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
    Ok(options.from_str(text)?)
}

/// Reads a definition with everything that it extends.
///
/// An extended definition lies in the same folder or, as in `art/`, in a folder of its own next to it.
pub fn load(path: &Path) -> Result<Model> {
    load_after(path, &[])
}

/// Reads a definition that is extended by the given files.
fn load_after(path: &Path, users: &[&Path]) -> Result<Model> {
    let read = || -> Result<Model> { parse(&std::fs::read_to_string(path)?) };
    let model = read().with_context(|| path.display().to_string())?;
    let Some(name) = &model.extends else {
        if !model.without.is_empty() {
            bail!("{}: `without` needs a definition that is extended", path.display());
        }
        if model.parts.is_empty() {
            bail!("{}: a definition that extends no other one needs parts", path.display());
        }
        return Ok(model);
    };
    let folder = path.parent().unwrap_or(Path::new(""));
    let file = format!("{name}.ron");
    let places = [folder.join(&file), folder.join("..").join(name).join(&file)];
    let base = places.iter().find(|p| p.is_file()).with_context(|| format!("{}: found neither {} nor {}", path.display(), places[0].display(), places[1].display()))?;
    let users = [users, &[path]].concat();
    if users.iter().any(|u| u.file_name() == base.file_name()) {
        bail!("{}: extends itself", path.display());
    }
    let base = load_after(base, &users)?;
    vary(base, model).with_context(|| path.display().to_string())
}

/// Applies a variant to the definition that it extends.
fn vary(base: Model, variant: Model) -> Result<Model> {
    let mut out = Model { name: variant.name, ..base };
    for name in &variant.without {
        let lists = out.prefabs.values_mut().chain([&mut out.parts]);
        if lists.map(|parts| leave_out(parts, name)).sum::<usize>() == 0 {
            bail!("`without` names \"{name}\", which the extended definition does not contain");
        }
    }
    out.palette.extend(variant.palette);
    out.alpha.extend(variant.alpha);
    out.prefabs.extend(variant.prefabs);
    out.parts.extend(variant.parts);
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
