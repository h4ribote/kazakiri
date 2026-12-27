//! Checks everything about content packs that can be known without playing: files, references, units, maps and the start of every mission. The game starts with what this leaves over.

mod aim;
pub mod anatomy;
pub mod chart;
mod font;

use anyhow::{Context, Result};
use kazakiri_data::problem::{Item, Step};
use kazakiri_data::{Id, Library, Mission, Problem, schema};
use kazakiri_sim::{Kinds, World, places, reach};
use kazakiri_terrain::Terrain;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Outcome for a directory with packs.
pub struct Report {
    pub problems: Vec<Problem>,
    /// Counts of what was found.
    pub summary: String,
}

/// The usable part of the packs in a directory with everything that is wrong in the rest.
pub struct Content {
    pub library: Library,
    pub kinds: Kinds,
    /// Missions that can be started.
    pub playable: BTreeSet<Id>,
    pub problems: Vec<Problem>,
    /// Number of missions that have not been tried out because of other problems.
    untried: usize,
}

/// Loads all packs and tries out all of their definitions.
pub fn load(packs: &Path) -> Content {
    let (library, mut problems) = Library::read(packs);
    problems.extend(library.check());
    let known: BTreeSet<(&str, Id)> = problems.iter().filter_map(|p| p.definition.clone()).collect();
    let is_known = |kind: &'static str, id: &Id| known.contains(&(kind, id.clone()));
    let entries: BTreeSet<(&str, Id, String)> = problems.iter().filter_map(|p| p.definition.clone().map(|(kind, id)| (kind, id, p.item.to_string()))).collect();

    let (kinds, failed) = Kinds::prepare(&library);
    for (id, mistakes) in failed {
        // The simulation stumbles over wrong references as well, which are reported already.
        problems.extend(mistakes.0.into_iter().filter(|(item, _)| !refers(item)).map(|(item, message)| library.problem("unit", &id, item, message)));
    }
    for kind in kinds.iter() {
        problems.extend(reach::check(&library, kind).into_iter().map(|(item, message)| library.problem("unit", &kind.id, item, message)));
    }
    problems.extend(aim::check(&library, &kinds));
    let mut maps = BTreeMap::new();
    for (id, map) in &library.maps {
        match Terrain::new(map, &library) {
            Ok(terrain) => {
                problems.extend(terrain.layout().remarks.iter().map(|r| library.problem("map", id, r.item.clone(), r.message.clone())));
                maps.insert(id, terrain);
            }
            Err(e) if !is_known("map", id) => problems.push(library.problem("map", id, Item::default(), format!("{e:#}"))),
            Err(_) => {}
        }
    }
    let (mut untried, mut playable) = (0, BTreeSet::new());
    for (id, entry) in &library.missions {
        let terrain = maps.get(&entry.value.map);
        let has_mistake = |item: &Item| entries.contains(&("mission", id.clone(), item.to_string()));
        let places = terrain.map_or(vec![], |t| places::check(&library, &kinds, &entry.value, t, &has_mistake));
        let sound = places.is_empty() && !is_known("mission", id);
        problems.extend(places.into_iter().map(|(item, message)| library.problem("mission", id, item, message)));
        if !sound || terrain.is_none() || !has_units(&library, &kinds, &entry.value) {
            untried += 1;
            continue;
        }
        match World::new(&library, &kinds, id, 0) {
            Ok(_) => _ = playable.insert(id.clone()),
            Err(e) => problems.push(library.problem("mission", id, Item::default(), format!("{e:#}"))),
        }
    }
    Problem::tidy(&mut problems);
    Content { library, kinds, playable, problems, untried }
}

/// Describes all packs in a directory with their mistakes.
pub fn check(packs: &Path) -> Report {
    let Content { library, problems, untried, .. } = load(packs);
    let counts = [
        (library.packs.len(), "packs"),
        (library.units.len(), "units"),
        (library.models.len(), "models"),
        (library.props.len(), "props"),
        (library.plants.len(), "plants"),
        (library.surfaces.len(), "surfaces"),
        (library.styles.len(), "styles"),
        (library.compositions.len(), "compositions"),
        (library.maps.len(), "maps"),
        (library.missions.len(), "missions"),
    ];
    // Packs without a landscape of their own do not mention its parts.
    let landscape = ["props", "plants", "surfaces", "styles", "compositions"];
    let counts: Vec<String> = counts.into_iter().filter(|(n, what)| *n > 0 || !landscape.contains(what)).map(|(n, what)| format!("{n} {}", plural(n, what))).collect();
    let mut summary = format!("{}: ", counts.join(", "));
    summary += &if problems.is_empty() { "no problems".into() } else { format!("{} {}", problems.len(), plural(problems.len(), "problems")) };
    if untried > 0 {
        summary += &format!("; {untried} {} not started because of them", plural(untried, "missions"));
    }
    Report { problems, summary }
}

fn plural(count: usize, what: &str) -> &str {
    if count == 1 { what.trim_end_matches('s') } else { what }
}

/// Whether an entry of a unit names something else: the model, or the unit, the mounts and the other components that a component uses.
fn refers(item: &Item) -> bool {
    let keys: Vec<&str> = item.0.iter().filter_map(|s| if let Step::Key(key) = s { Some(key.as_str()) } else { None }).collect();
    matches!(keys.as_slice(), ["model"] | ["components", _, "unit" | "mount" | "mounts" | "weapons" | "directors"])
}

/// Whether all units of a mission and its map can take part.
fn has_units(library: &Library, kinds: &Kinds, mission: &Mission) -> bool {
    let objects = library.maps[&mission.map].value.objects.values().filter_map(|o| o.unit.as_ref());
    mission.units.values().map(|p| &p.unit).chain(objects).all(|unit| kinds.get(unit).is_ok())
}

/// Writes one JSON schema per kind of file.
pub fn write_schemas(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    for (kind, schema) in schema::files() {
        let path = folder.join(format!("{kind}.json"));
        std::fs::write(&path, serde_json::to_string_pretty(&schema)? + "\n").with_context(|| path.display().to_string())?;
    }
    Ok(())
}
