//! Terrain that the tests of this program share. Every map is built once, by the first test that needs it.

use kazakiri_check::{Content, Definitions};
use kazakiri_data::{Id, Library};
use kazakiri_terrain::Terrain;
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

/// Terrain of a map, or nothing if the map has flaws.
type Building = Arc<OnceLock<Option<Arc<Terrain>>>>;

/// Everything that has been built, by the description of the map.
static BUILT: LazyLock<Mutex<HashMap<String, Building>>> = LazyLock::new(Mutex::default);

/// Values of all definitions of one kind, without the folders of their files.
macro_rules! values {
    ($all:expr) => {
        $all.iter().map(|(id, entry)| (id, &entry.value)).collect::<Vec<_>>()
    };
}

/// What maps may contain, in words that differ as soon as anything in it differs.
fn landscape(library: &Library) -> String {
    format!("{:?}", (values!(library.props), values!(library.plants), values!(library.surfaces), values!(library.styles), values!(library.compositions)))
}

/// A map in such words, with the units that stand on it and a digest of the pictures beside its file.
fn description(library: &Library, map: &Id, landscape: &str) -> String {
    let entry = &library.maps[map];
    let units: Vec<_> = entry.value.objects.values().filter_map(|o| Some(&library.units.get(o.unit.as_ref()?)?.value)).collect();
    let mut digest = DefaultHasher::new();
    let mut files: Vec<_> = std::fs::read_dir(&entry.folder).into_iter().flatten().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e != "toml")).collect();
    files.sort();
    for file in files {
        (file.file_name(), std::fs::read(&file).unwrap()).hash(&mut digest);
    }
    format!("{:?} {units:?} {:x} {landscape}", entry.value, digest.finish())
}

fn build(library: &Library, map: &Id, landscape: &str) -> Option<Arc<Terrain>> {
    let building = BUILT.lock().unwrap().entry(description(library, map, landscape)).or_default().clone();
    building.get_or_init(|| Terrain::new(&library.maps[map], library).ok().map(Arc::new)).clone()
}

/// Terrain of a map without flaws.
pub fn terrain(library: &Library, map: &str) -> Arc<Terrain> {
    build(library, &map.into(), &landscape(library)).unwrap_or_else(|| panic!("the map {map} has flaws"))
}

/// Terrain of all maps without flaws.
pub fn terrains(library: &Library) -> BTreeMap<Id, Arc<Terrain>> {
    let landscape = landscape(library);
    library.maps.keys().filter_map(|map| Some((map.clone(), build(library, map, &landscape)?))).collect()
}

/// Reads all packs in a folder like the game, with the terrain of their maps.
pub fn definitions(packs: &Path) -> Definitions {
    let mut definitions = kazakiri_check::read(packs);
    // The check finds out on its own what is wrong with definitions that have mistakes.
    if definitions.problems.is_empty() {
        definitions.built = terrains(&definitions.library);
    }
    definitions
}

/// Loads all packs in a folder and tries out their maps and missions.
pub fn content(packs: &Path) -> Content {
    definitions(packs).finish()
}

#[test]
fn only_equal_maps_share_their_terrain() {
    let mut library = kazakiri_testing::library();
    let hills = terrain(&library, "test:grounds");
    assert!(Arc::ptr_eq(&hills, &terrain(&kazakiri_testing::library(), "test:grounds")));
    let fresh = Terrain::new(&library.maps[&"test:grounds".into()], &library).unwrap();
    assert_eq!((fresh.half_size, fresh.ground(120.0, -340.0), fresh.layout().roads.len()), (hills.half_size, hills.ground(120.0, -340.0), hills.layout().roads.len()));
    // A change of the map or of anything that may stand on it leads to another terrain.
    let prop = library.props.values_mut().next().unwrap();
    Arc::make_mut(&mut prop.value).name = kazakiri_data::Text::Plain("Other".into());
    let changed = terrain(&library, "test:grounds");
    assert!(!Arc::ptr_eq(&hills, &changed));
    let map = library.maps.get_mut(&"test:grounds".into()).unwrap();
    Arc::make_mut(&mut map.value).size.0 *= 1.5;
    assert_ne!(terrain(&library, "test:grounds").half_size, changed.half_size);
}
