//! Colors that a prop replaces in its model.

use crate::glb::{self, SAME, difference};
use crate::problem::{Item, list};
use crate::{Library, Prop};

/// Finds colors that the model of a prop does not contain. A model that cannot be read is a mistake of its own.
pub(crate) fn check(library: &Library, prop: &Prop) -> Vec<(Item, String)> {
    let Some(entry) = library.models.get(&prop.model).filter(|_| !prop.tints.is_empty()) else { return vec![] };
    let path = entry.folder.join(&entry.value.file);
    let Ok(faces) = glb::outline(&path).and_then(|outline| glb::faces(&path, &outline)) else { return vec![] };
    let mut found = vec![];
    for (name, tint) in &prop.tints {
        let wanted = tint.color.linear();
        if faces.iter().any(|f| difference(f.color, wanted) < SAME) {
            continue;
        }
        let mut known = glb::colors(&faces);
        known.sort_by(|a, b| difference(a.0.linear(), wanted).total_cmp(&difference(b.0.linear(), wanted)));
        let known: Vec<String> = known.iter().map(|(color, _)| color.to_string()).collect();
        let known: Vec<&str> = known.iter().map(String::as_str).collect();
        let item = Item::default().key("tints").key(name).key("color");
        found.push((item, format!("the model \"{}\" has no part with the color \"{}\"; the closest come first, {}", prop.model, tint.color, list(&known))));
    }
    found
}
