//! Content for tests: the standard pack together with definitions that belong to the tests alone, whose names begin with `test:`.
//!
//! `test:archipelago` is terrain with fixed coordinates that no change of the standard maps moves. `test:grounds` is a small map with one of everything that a layout contains.

use kazakiri_data::pack::Entry;
use kazakiri_data::{Id, Library, Mission};
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Folder of the packs in the repository.
pub fn packs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs")
}

/// Definition from the text of a file, in which positions are coordinates and not names of places.
pub fn entry<T: DeserializeOwned>(text: &str) -> Entry<T> {
    Entry { value: Arc::new(toml::from_str(text).unwrap_or_else(|e| panic!("{e}\n{text}"))), folder: PathBuf::new() }
}

fn add<T: DeserializeOwned>(all: &mut BTreeMap<Id, Entry<T>>, name: &str, text: &str) {
    all.insert(Id(format!("test:{name}")), entry(text));
}

/// All packs of the repository with the definitions for tests.
pub fn library() -> Library {
    let mut library = Library::load(&packs()).unwrap();
    furnish(&mut library);
    library
}

/// Adds a copy of a mission that takes place on `test:archipelago`, and returns its name.
pub fn on_archipelago(library: &mut Library, mission: &str) -> Id {
    let entry = library.missions[&mission.into()].clone();
    let id = Id(format!("test:{}", mission.rsplit(':').next().unwrap_or(mission)));
    let copy = Mission { map: "test:archipelago".into(), ..(*entry.value).clone() };
    library.missions.insert(id.clone(), Entry { value: Arc::new(copy), ..entry });
    id
}

/// Adds the definitions for tests.
pub fn furnish(library: &mut Library) {
    add(&mut library.props, "wall", include_str!("../definitions/wall.toml"));
    add(&mut library.props, "pole", include_str!("../definitions/pole.toml"));
    add(&mut library.props, "hedge", include_str!("../definitions/hedge.toml"));
    add(&mut library.plants, "bush", include_str!("../definitions/bush.toml"));
    add(&mut library.plants, "tree", include_str!("../definitions/tree.toml"));
    add(&mut library.surfaces, "wood", include_str!("../definitions/wood.toml"));
    add(&mut library.surfaces, "track", include_str!("../definitions/track.toml"));
    add(&mut library.surfaces, "orchard", include_str!("../definitions/orchard.toml"));
    add(&mut library.surfaces, "scrub", include_str!("../definitions/scrub.toml"));
    add(&mut library.compositions, "post", include_str!("../definitions/post.toml"));
    add(&mut library.maps, "archipelago", include_str!("../definitions/archipelago.toml"));
    add(&mut library.maps, "grounds", include_str!("../definitions/grounds.toml"));
}
